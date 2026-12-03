#![recursion_limit = "512"]

use std::{env, fs, path::PathBuf, process::ExitCode};

#[path = "amec/agent_cli.rs"]
mod agent_cli;
// REQ-508: pure build-profile resolver. It lives beside the library sources but
// is compiled into the binary so its only consumer (the `build` command) can
// stay in this file; no library module wiring is required.
#[path = "../build_profile.rs"]
mod build_profile;
#[path = "amec/bundle.rs"]
mod bundle;
#[path = "amec/verify_dump.rs"]
mod verify_dump;
#[path = "amec/measure.rs"]
mod measure;
#[path = "amec/record.rs"]
mod record;
#[path = "amec/measure_ime_assertions.rs"]
mod measure_ime_assertions;
#[path = "amec/measure_ime_flags.rs"]
mod measure_ime_flags;
#[path = "amec/svg.rs"]
mod svg;
#[path = "amec/trace.rs"]
mod trace;
// REQ-575/REQ-551: make the pure snapshot policy modules reachable from the
// CLI. `visual` decodes two PNGs and gates CI on the real pixel diff;
// `snapshot` digests caller-supplied scene JSON and emits a perf report.
#[path = "amec/visual.rs"]
mod visual;
#[path = "amec/snapshot.rs"]
mod snapshot;
#[cfg(test)]
#[path = "amec/visual_tests.rs"]
mod visual_tests;

use ame_ui::{event::HOST_PROTOCOL_VERSION, lang::AmeRuntime, lang::compile_file, view::ViewTree};

/// Compile an `.ame` source for headless tooling. Lazy virtual lists need a
/// host-supplied window; seed an empty one so CLI commands can build a tree.
pub(crate) fn compile_headless(path: &str) -> Result<AmeRuntime, String> {
    let mut runtime = compile_file(path).map_err(|error| error.to_string())?;
    runtime.initialize_lazy_windows_for_headless();
    Ok(runtime)
}

fn main() -> ExitCode {
    // Run the language pipeline on a generously sized stack: Kagari-scale
    // `.ame` sources walk recursively through lowering, validation, tree
    // construction, and JSON emission, and the default 8 MiB main stack
    // overflows on deeply expanded trees (REQ-367).
    // kagari_studio.ame-scale sources expand through the import graph, the
    // parser's validator, and the tree builder in a single nested-call chain;
    // 64 MiB already overflew for some layouts. 256 MiB reserves virtual
    // address space only (threads commit lazily), so this is headroom, not a
    // permanent allocation.
    // REQ-641: winit requires EventLoop construction on the main thread.
    // Native run commands must bypass the big-stack worker entirely.
    if runs_native_window(env::args().nth(1).as_deref()) {
        return match run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                if !message.is_empty() {
                    eprintln!("{message}");
                }
                ExitCode::FAILURE
            }
        };
    }
    const WORKER_STACK_SIZE: usize = 256 * 1024 * 1024;
    let worker = match std::thread::Builder::new()
        .stack_size(WORKER_STACK_SIZE)
        .spawn(run)
    {
        Ok(worker) => worker,
        Err(error) => {
            eprintln!("failed to spawn the amec worker thread: {error}");
            return ExitCode::FAILURE;
        }
    };
    match worker.join() {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(message)) => {
            // REQ-494: a structured JSON error already lives on stdout; an
            // empty message keeps stderr clean while preserving the exit code.
            if !message.is_empty() {
                eprintln!("{message}");
            }
            ExitCode::FAILURE
        }
        Err(_) => {
            eprintln!("amec worker thread panicked; see the stack trace for details");
            ExitCode::FAILURE
        }
    }
}

/// True for CLI commands that construct a winit `EventLoop`.
fn runs_native_window(command: Option<&str>) -> bool {
    matches!(command, Some("run") | Some("preview"))
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let command = args.next().ok_or_else(usage)?;
    if matches!(command.as_str(), "--help" | "-h") && args.next().is_none() {
        println!("{}", usage());
        return Ok(());
    }
    if matches!(command.as_str(), "--version" | "-V") && args.next().is_none() {
        println!(
            "amec {} (Ame edition {}; ViewTree v{}; host protocol v{})",
            env!("CARGO_PKG_VERSION"),
            ame_ui::lang::AmeEdition::CURRENT.label(),
            ViewTree::CURRENT_VERSION,
            HOST_PROTOCOL_VERSION,
        );
        return Ok(());
    }
    if command == "bundle" {
        // `amec bundle <app.ame> --out <dir>`: minimal distribution slice
        // (REQ-223). Place next to `build`: both validate via compile_file and
        // write artifacts to disk.
        let mut source_path: Option<String> = None;
        let mut out_dir: Option<String> = None;
        let remaining: Vec<String> = args.collect();
        let mut iter = remaining.into_iter();
        while let Some(item) = iter.next() {
            match item.as_str() {
                "--out" => out_dir = iter.next(),
                other if other.ends_with(".ame") && source_path.is_none() => {
                    source_path = Some(other.to_owned())
                }
                other => return Err(format!("unexpected bundle argument `{other}`")),
            }
        }
        let Some(source_path) = source_path else {
            return Err(usage());
        };
        let Some(out_dir) = out_dir else {
            return Err("bundle requires --out DIR".to_owned());
        };
        return bundle::run(&source_path, &out_dir);
    }
    if command == "build" {
        // `amec build --target rust`: static-only AOT slice (REQ-204).
        // REQ-508 adds `--minimal`, `--platform` and `--manifest`: the resolved
        // profile is recorded in a JSON manifest instead of driving a real
        // cargo/wasm-opt invocation from this pure CLI slice.
        let mut target: Option<String> = None;
        let mut source_path: Option<String> = None;
        let mut output_path: Option<String> = None;
        let mut emit_app_dir: Option<String> = None;
        let mut minimal = false;
        let mut platform = build_profile::Platform::Native;
        let mut manifest_path: Option<String> = None;
        let remaining: Vec<String> = args.collect();
        let mut iter = remaining.into_iter();
        while let Some(item) = iter.next() {
            match item.as_str() {
                "--target" => {}
                "rust" | "bytecode" if target.is_none() => target = Some(item),
                "--output" | "-o" => output_path = iter.next(),
                "--emit-app" => emit_app_dir = iter.next(),
                "--minimal" if !minimal => minimal = true,
                "--platform" => {
                    let value = iter
                        .next()
                        .ok_or_else(|| "--platform requires native|wasm32".to_owned())?;
                    platform = build_profile::parse_platform(&value)?;
                }
                "--manifest" => {
                    manifest_path = Some(
                        iter.next()
                            .ok_or_else(|| "--manifest requires a file path".to_owned())?,
                    )
                }
                other if other.ends_with(".ame") && source_path.is_none() => {
                    source_path = Some(other.to_owned())
                }
                other => return Err(format!("unexpected build argument `{other}`")),
            }
        }
        let Some(source_path) = source_path else {
            return Err(usage());
        };
        let Some(target) = target else {
            return Err("build requires --target rust|bytecode".to_owned());
        };
        let target = Some(target);
        let bytecode = target.as_deref() == Some("bytecode");
        let runtime = compile_headless(&source_path)?;
        // Emit the resolved profile before the target-specific early returns so
        // every build mode gets the same manifest treatment.
        if let Some(path) = manifest_path {
            let profile = build_profile::resolve(minimal, platform);
            let manifest = profile.manifest(&runtime.app_name, target.as_deref().unwrap_or(""));
            let text =
                serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
            fs::write(&path, format!("{text}\n")).map_err(|error| format!("{path}: {error}"))?;
            eprintln!("wrote build manifest to {path}");
        }
        if bytecode {
            let blob =
                ame_ui::lang::emit_bytecode_amec(&runtime).map_err(|error| error.to_string())?;
            match output_path {
                Some(path) => {
                    fs::write(&path, &blob).map_err(|error| format!("{}: {error}", path))?;
                    eprintln!("wrote {} bytes to {path}", blob.len());
                }
                None => {
                    return Err(
                        "--target bytecode requires -o OUT.amec (the blob is binary)".to_owned(),
                    );
                }
            }
            return Ok(());
        }
        if let Some(dir) = emit_app_dir {
            let dir = std::path::Path::new(&dir);
            std::fs::create_dir_all(dir).map_err(|error| {
                format!(
                    "`{}: could not create emit-app dir: {error}`",
                    dir.display()
                )
            })?;
            ame_ui::lang::emit_rust_app_skeleton(&runtime, dir)
                .map_err(|error| error.to_string())?;
            eprintln!("wrote emit-app skeleton to {}", dir.display());
            return Ok(());
        }
        let code =
            ame_ui::lang::emit_static_view_rust(&runtime).map_err(|error| error.to_string())?;
        match output_path {
            Some(path) => {
                fs::write(&path, code).map_err(|error| format!("{}: {error}", path))?;
                eprintln!("wrote {path}");
            }
            None => println!("{code}"),
        }
        return Ok(());
    }
    if command == "new" {
        return new_project(args.collect());
    }
    if command == "schema" {
        // REQ-494(2): self-describing JSON catalog; no source file needed.
        return agent_cli::schema_command(&args.collect::<Vec<_>>());
    }
    if command == "check" {
        // REQ-494(1)/(4): `check FILE [--format json] [--dry-run --scenario F]`.
        // Flags may precede or follow the source path.
        let mut rest: Vec<String> = Vec::new();
        if let Some(first) = args.next() {
            rest.push(first);
        }
        rest.extend(args);
        return agent_cli::check_command(&rest);
    }
    if command == "visual" {
        // `amec visual BASELINE.png ACTUAL.png [options]`: no `.ame` source,
        // so dispatch before the commands that consume a source path.
        return visual::run(args.collect());
    }
    if command == "snapshot" {
        // `amec snapshot --scene SCENE.json [--baseline SCENE.json] [options]`.
        return snapshot::run(args.collect());
    }
    let path = args.next().ok_or_else(usage)?;
    if command == "fmt" {
        return match args.collect::<Vec<_>>().as_slice() {
            [] => format_file(&path, false),
            [flag] if flag == "--check" => format_file(&path, true),
            _ => Err(usage()),
        };
    }
    if command == "codegen" {
        // `codegen` takes flags and the source file in either order.
        let mut target: Option<String> = None;
        let mut source_path: Option<String> = None;
        let mut remaining: Vec<_> = args.collect();
        remaining.push(path);
        for item in remaining {
            match item.as_str() {
                "--target" => {}
                "typescript" | "python" if target.is_none() => target = Some(item),
                other if other.ends_with(".ame") && source_path.is_none() => {
                    source_path = Some(other.to_owned())
                }
                other => return Err(format!("unexpected codegen argument `{other}`")),
            }
        }
        let Some(source_path) = source_path else {
            return Err(usage());
        };
        let Some(target) = target else {
            return Err("codegen requires --target typescript or --target python".to_owned());
        };
        let runtime = compile_headless(&source_path)?;
        let declarations = match target.as_str() {
            "typescript" => runtime.typescript_declarations(),
            "python" => runtime.python_declarations(),
            other => {
                return Err(format!(
                    "unknown codegen target `{other}`; use typescript or python"
                ));
            }
        };
        println!("{declarations}");
        return Ok(());
    }
    if command == "svg" {
        // `amec svg` renders a painted vector snapshot through the same
        // headless harness as the window/accessibility paths.
        if matches!(path.as_str(), "--help" | "-h") {
            println!("{}", svg::usage());
            return Ok(());
        }
        let arguments: Vec<String> = args.collect();
        let runtime = compile_headless(&path)?;
        return svg::run(path, runtime, arguments);
    }
    if command == "trace" {
        // REQ-512: headless frame profiler emitting Chrome Trace / Perfetto
        // JSON with `layout` and `paint` complete events.
        if matches!(path.as_str(), "--help" | "-h") {
            println!("{}", trace::usage());
            return Ok(());
        }
        let arguments: Vec<String> = args.collect();
        return trace::run(path, arguments);
    }
    if command == "record" {
        if matches!(path.as_str(), "--help" | "-h") {
            println!("{}", record::usage());
            return Ok(());
        }
        let arguments: Vec<String> = args.collect();
        return record::run(&path, &arguments);
    }
    if command == "measure" {
        // `measure` renders the app offscreen through the headless harness and
        // reports scale/layout/pixel diagnostics. The harness is compiled only
        // into the binary; the library itself never depends on it.
        let mut all: Vec<String> = Vec::new();
        all.push(path.clone());
        all.extend(args);
        if all.iter().any(|item| item == "--list-targets") {
            // REQ-494(3): list interactive elements without running the full
            // render harness (fast enough for an agent to call repeatedly).
            return agent_cli::list_targets_command(&all);
        }
        let path = all[0].clone();
        let arguments: Vec<String> = all[1..].to_vec();
        if matches!(path.as_str(), "--help" | "-h") {
            println!("{}", measure_usage());
            return Ok(());
        }
        let source = fs::read_to_string(&path).map_err(|error| error.to_string())?;
        let compile_started = std::time::Instant::now();
        let runtime = compile_headless(&path)?;
        let compile_ms = compile_started.elapsed().as_secs_f64() * 1000.0;
        return measure::run(path, source, runtime, compile_ms, arguments);
    }
    if command == "verify-dump" {
        return verify_dump::run(&path);
    }
    if command == "export-assets" {
        let mut output_dir = PathBuf::from("assets");
        let mut source_path: Option<String> = None;
        let mut remaining: Vec<_> = args.collect();
        remaining.push(path);
        let mut iter = remaining.into_iter();
        while let Some(item) = iter.next() {
            match item.as_str() {
                "--output" | "-o" => {
                    let dir = iter
                        .next()
                        .ok_or_else(|| "--output requires a directory path".to_owned())?;
                    output_dir = PathBuf::from(dir);
                }
                other if other.ends_with(".ame") && source_path.is_none() => {
                    source_path = Some(other.to_owned())
                }
                other => return Err(format!("unexpected export-assets argument `{other}`")),
            }
        }
        let Some(source_path) = source_path else {
            return Err(usage());
        };
        let runtime = compile_headless(&source_path)?;
        let tree = runtime.view_tree().map_err(|error| error.to_string())?;
        let assets = tree.extract_assets();
        if assets.is_empty() {
            println!("No SVG or image assets found in {source_path}");
            return Ok(());
        }
        fs::create_dir_all(&output_dir)
            .map_err(|error| format!("{}: {error}", output_dir.display()))?;
        for (filename, bytes) in &assets {
            let dest = output_dir.join(filename);
            fs::write(&dest, bytes).map_err(|error| format!("{}: {error}", dest.display()))?;
            println!("Exported {} ({} bytes)", dest.display(), bytes.len());
        }
        println!(
            "Successfully exported {} asset(s) to {}",
            assets.len(),
            output_dir.display()
        );
        return Ok(());
    }
    if command == "pack" {
        let mut out_path: Option<String> = None;
        let mut remaining: Vec<_> = args.collect();
        remaining.push(path);
        let mut source_path: Option<String> = None;
        let mut iter = remaining.into_iter();
        while let Some(item) = iter.next() {
            match item.as_str() {
                "-o" | "--output" => out_path = iter.next(),
                other if source_path.is_none() => source_path = Some(other.to_owned()),
                other => return Err(format!("unexpected pack argument `{other}`")),
            }
        }
        let Some(source_path) = source_path else {
            return Err(usage());
        };
        let dest = out_path.unwrap_or_else(|| {
            let p = PathBuf::from(&source_path);
            p.with_extension("amec").to_string_lossy().into_owned()
        });
        let blob = ame_ui::lang::emit_packed_amec(std::path::Path::new(&source_path))?;
        fs::write(&dest, &blob).map_err(|e| format!("{dest}: {e}"))?;
        println!("packed {} bytes -> {dest}", blob.len());
        return Ok(());
    }
    if command == "run" && path.ends_with(".amec") {
        if args.next().is_some() {
            return Err(usage());
        }
        let blob = fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        return ame_ui::lang::run_amec_blob(&blob);
    }
    let source = fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?;
    let mut runtime = compile_headless(&path)?;
    match command.as_str() {
        "tree" => {
            let remaining: Vec<_> = args.collect();
            let (pairs, remainder) = remaining.as_chunks::<2>();
            if !remainder.is_empty() || pairs.iter().any(|pair| pair[0] != "--action") {
                return Err(usage());
            }
            for action in remaining.iter().skip(1).step_by(2) {
                runtime
                    .invoke_action(action)
                    .map_err(|error| error.to_string())?;
            }
            let mut tree = runtime.view_tree().map_err(|error| error.to_string())?;
            // REQ-497: diagnostics must not leak plaintext password values.
            ame_ui::semantic_export::redact_sensitive_values(&mut tree);
            println!(
                "{}",
                serde_json::to_string_pretty(&tree).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        "semantic-tree" => {
            // REQ-468: machine-readable accessible nodes (role/label/enabled/
            // physical bounds) for AI agents and screen readers.
            let mut scale = 1.0f32;
            let mut rest = Vec::new();
            let mut iter = args;
            while let Some(flag) = iter.next() {
                if flag == "--scale" {
                    let raw = iter.next().ok_or("--scale needs a value")?;
                    scale = raw
                        .parse::<f32>()
                        .map_err(|e| format!("bad --scale: {e}"))?;
                } else {
                    rest.push(flag.to_owned());
                }
            }
            if !rest.is_empty() {
                return Err(usage());
            }
            use ame_ui::app::App as _;
            let cfg = runtime.window_config();
            let viewport = ame_ui::app::Viewport {
                width: (cfg.width.round() as u32).max(1),
                height: (cfg.height.round() as u32).max(1),
            };
            let harness = ame_ui::testing::UiTestHarness::new_with_scale_factor(
                runtime, viewport, scale,
            )
            .map_err(|error| error.to_string())?;
            let exported = ame_ui::semantic_export::semantic_tree_with_bounds(
                harness.tree(),
                scale,
                &|id| harness.layout_metrics(id).map(|m| m.bounds),
            );
            println!(
                "{}",
                serde_json::to_string_pretty(&exported).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        "preview" => {
            let flags: Vec<_> = args.collect();
            if flags.iter().any(|flag| {
                flag != "--watch"
                    && flag != "--metrics"
                    && flag != "--inspect"
                    && flag != "--layout-motion"
            }) || flags.iter().collect::<std::collections::HashSet<_>>().len() != flags.len()
            {
                return Err(usage());
            }
            runtime.set_frame_metrics_output(flags.iter().any(|flag| flag == "--metrics"));
            runtime.set_layout_inspector_output(flags.iter().any(|flag| flag == "--inspect"));
            if flags.iter().any(|flag| flag == "--layout-motion") {
                runtime.set_layout_motion_interpolation(true);
            }
            if flags.iter().any(|flag| flag == "--watch") {
                runtime
                    .run_with_reload(path, source)
                    .map_err(|error| format!("failed to run native Ame preview: {error}"))
            } else {
                runtime
                    .run()
                    .map_err(|error| format!("failed to run native Ame preview: {error}"))
            }
        }
        "run" if args.next().is_none() => runtime
            .run()
            .map_err(|error| format!("failed to run native Ame app: {error}")),
        _ => Err(usage()),
    }
}

fn new_project(arguments: Vec<String>) -> Result<(), String> {
    let Some(name) = arguments.first() else {
        return Err(usage());
    };
    if !valid_project_name(name) {
        return Err(format!(
            "invalid project name `{name}`; use ASCII letters, digits, `_` or `-`, starting with a letter"
        ));
    }

    let mut output = std::path::PathBuf::from(name);
    let mut android = false;
    let mut index = 1;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--android" if !android => android = true,
            "--output" if index + 1 < arguments.len() => {
                output = arguments[index + 1].clone().into();
                index += 1;
            }
            _ => return Err(usage()),
        }
        index += 1;
    }
    if !android {
        return Err("choose a target with `--android`".to_owned());
    }

    let current_dir = env::current_dir().map_err(|error| error.to_string())?;
    if output.is_relative() {
        output = current_dir.join(output);
    }
    if output.exists() {
        return Err(format!("{} already exists", output.display()));
    }
    let parent = output.parent().ok_or_else(usage)?;
    fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let temp = output.with_file_name(format!(
        ".{}.amec-{}-tmp",
        output
            .file_name()
            .and_then(|part| part.to_str())
            .unwrap_or("app"),
        std::process::id()
    ));
    if temp.exists() {
        return Err(format!("{} already exists", temp.display()));
    }

    let slug = name.to_ascii_lowercase().replace('-', "_");
    let package = format!("dev.ameui.{slug}");
    let library = format!("ame_{slug}");
    let ame_ui_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .canonicalize()
        .map_err(|error| format!("could not locate Ame UI source: {error}"))?;
    let ame_ui_path = serde_json::to_string(&ame_ui_path.to_string_lossy().replace('\\', "/"))
        .map_err(|error| error.to_string())?;

    let files = [
        (
            "ame.toml",
            include_str!("../../examples/android_native_activity/ame.toml"),
        ),
        (
            "README.md",
            include_str!("../../examples/android_native_activity/README.md"),
        ),
        (
            "settings.gradle.kts",
            include_str!("../../examples/android_native_activity/settings.gradle.kts"),
        ),
        (
            "build.gradle.kts",
            include_str!("../../examples/android_native_activity/build.gradle.kts"),
        ),
        (
            "gradle.properties",
            include_str!("../../examples/android_native_activity/gradle.properties"),
        ),
        (
            "gradle/wrapper/gradle-wrapper.properties",
            include_str!(
                "../../examples/android_native_activity/gradle/wrapper/gradle-wrapper.properties"
            ),
        ),
        (
            "gradle/wrapper/gradle-wrapper.jar.sha256",
            include_str!(
                "../../examples/android_native_activity/gradle/wrapper/gradle-wrapper.jar.sha256"
            ),
        ),
        (
            "gradlew",
            include_str!("../../examples/android_native_activity/gradlew"),
        ),
        (
            "gradlew.bat",
            include_str!("../../examples/android_native_activity/gradlew.bat"),
        ),
        (
            "app/build.gradle.kts",
            include_str!("../../examples/android_native_activity/app/build.gradle.kts"),
        ),
        (
            "app/src/main/AndroidManifest.xml",
            include_str!("../../examples/android_native_activity/app/src/main/AndroidManifest.xml"),
        ),
        // Keep this as a template file: Cargo excludes nested package roots
        // from published crates, but `amec new` must embed the manifest.
        (
            "rust/Cargo.toml",
            include_str!("../../examples/android_native_activity/rust/Cargo.toml.template"),
        ),
        (
            "rust/src/lib.rs",
            include_str!("../../examples/android_native_activity/rust/src/lib.rs"),
        ),
        (
            "rust/src/main.ame",
            include_str!("../../examples/android_native_activity/rust/src/main.ame"),
        ),
    ];
    fs::create_dir(&temp).map_err(|error| format!("{}: {error}", temp.display()))?;
    let result = (|| {
        for (relative, template) in files {
            let destination = temp.join(relative);
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("{}: {error}", parent.display()))?;
            }
            let contents = template
                .replace("AmeAndroidStarter", name)
                .replace("dev.ameui.starter", &package)
                .replace("ame_android_starter", &library)
                .replace("ame-android-starter", &slug.replace('_', "-"))
                .replace("path = \"../../..\"", &format!("path = {ame_ui_path}"))
                .replace(
                    "Android NativeActivity starter",
                    &format!("{name} Android app"),
                )
                .replace(
                    "android:label=\"Ame UI\"",
                    &format!("android:label=\"{name}\""),
                )
                .replace("Ame UI Android", name);
            fs::write(&destination, contents)
                .map_err(|error| format!("{}: {error}", destination.display()))?;
        }
        fs::write(
            temp.join("gradle/wrapper/gradle-wrapper.jar"),
            include_bytes!(
                "../../examples/android_native_activity/gradle/wrapper/gradle-wrapper.jar"
            ),
        )
        .map_err(|error| format!("{}: {error}", temp.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let gradlew = temp.join("gradlew");
            let mut permissions = fs::metadata(&gradlew)
                .map_err(|error| format!("{}: {error}", gradlew.display()))?
                .permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&gradlew, permissions)
                .map_err(|error| format!("{}: {error}", gradlew.display()))?;
        }
        fs::rename(&temp, &output).map_err(|error| format!("{}: {error}", output.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result?;
    println!("Created Android project at {}", output.display());
    println!("Open it in Android Studio; see README.md for SDK and NDK setup.");
    Ok(())
}

fn valid_project_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic())
        && chars.all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
}

fn usage() -> String {
    "usage:\n  amec --version\n  amec new NAME --android [--output DIR]\n  amec fmt FILE.ame [--check]\n  amec check FILE.ame [--format json|text] [--dry-run --scenario FILE.json]  (REQ-494: structured diagnostics / scenario validation)\n  amec schema  (REQ-494: self-describing widgets, arguments, modifiers, theme/accessibility keys as JSON)\n  amec tree FILE.ame [--action NAME ...]
  amec semantic-tree FILE.ame [--scale F]\n  amec measure FILE.ame [options]  (headless render + snapshot; see `amec measure --help`)\n  amec trace FILE.ame [--output PATH] [--frames N] [--width PX --height PX]  (Chrome Trace / Perfetto profile with layout + paint events)\n  amec visual BASELINE.png ACTUAL.png [--width PX] [--per-channel N] [--max-changed-pixels N] [--ignore-alpha] [--case NAME] [--theme THEME] [--format json|text] [--output PATH]  (pixel diff; nonzero exit on regression)\n  amec snapshot --scene SCENE.json [--baseline SCENE.json] [--format json|text] [--output PATH]  (digest + caller-supplied perf report; see `amec snapshot --help`)\n  amec svg FILE.ame [--output PATH] [--width PX --height PX]  (vector snapshot of painted nodes)\n  amec codegen FILE.ame --target typescript|python
  amec build FILE.ame --target rust [-o OUT.rs] [--emit-app DIR] [--minimal] [--platform native|wasm32] [--manifest FILE.json]  (static view tree transpile; --minimal resolves an opt-level=z + LTO + strip + unused-asset-exclusion profile, with wasm-opt -Oz on wasm32, recorded in the manifest)
  amec build FILE.ame --target bytecode -o OUT.amec [--minimal] [--manifest FILE.json]  (static view tree + window/theme blob; format version 1; see docs/req-204-aot.md)
  amec bundle FILE.ame --out DIR  (minimal deterministic distribution bundle: app.ame + manifest.json + README.txt)
  amec export-assets FILE.ame [--output DIR]
  amec preview FILE.ame [--watch] [--metrics] [--inspect] [--layout-motion]
  amec run FILE.ame
  amec --help"
        .to_owned()
}

fn measure_usage() -> String {
    "usage: amec measure FILE.ame [options]

Renders the app offscreen through the headless harness and prints JSON diagnostics.

Viewport and output:
  --width PX --height PX     logical viewport size (default 1280x800)
  --viewport WIDTHxHEIGHT    same as --width x --height
  --sweep-width PX           render across a width sweep
  --scale F                  scale factor (e.g. 2.0); repeat for multi-scale with {scale} in paths
  --bindings NAME=VALUE      inject an initial binding value; repeat for multiple
                             bindings. Scalars: true/false -> Bool, int -> Int, decimal ->
                             Float, otherwise String. JSON `[...]`/`{...}` is parsed into
                             List/Record values (quotes inside are JSON strings, e.g.
                             rows=[{id: 1, title: \"Draft\"}])
  --snapshot PATH            write a PNG capture (requires --width/--height or accepts full-page)
  --full-page / --full-bleed extend the capture beyond the viewport
  --baseline PATH            compare against a stored baseline
  --approve-baseline PATH    bless the current capture as the baseline
  --diff PATH                write a diff image against the baseline
  --scroll-x X --scroll-y Y  scroll into view before capture
  --output PATH              write the JSON report to a file
  --output json|quiet        suppress the JSON (or select format)
  --list-targets             REQ-494: list clickable/typable elements as JSON (label, role, bounds, value, binding)

Interactions and assertions:
  --click LABEL|at:X,Y       click a labeled widget or logical coordinates; repeatable
  --action NAME              dispatch a named action
  --type FIELD=TEXT          type into a field matched by placeholder
  --key-press FIELD=KEY      press a key with modifiers (e.g. Notes=Primary+A)
  --assert-text LABEL=TEXT / --assert-text-contains LABEL=SUBSTRING
  --assert-bounds LABEL=RECT / --assert-width-range LABEL=MIN,MAX
  --assert-focused LABEL     expect a labeled node to hold focus
  --assert-state NAME=VALUE  expect a bound state value
  --assert-centered[-x|-y]   centered within viewport
  --assert-aligned-x|--assert-aligned-y / --assert-gap-x|--assert-gap-y
  --assert-no-overflow / --assert-no-clip / --assert-no-overlap
  --assert-stationary|--assert-motion|--assert-settled
  --assert-window-title TEXT --assert-cursor LABEL --assert-ime-* ...

Quality audits (results are also recorded in the JSON report):
  --assert-no-missing-glyphs    fail on `.notdef` / tofu glyphs
  --max-missing-glyphs N        allow up to N missing glyphs
  --max-low-contrast-texts N    allow up to N texts below the contrast floor
  --min-contrast-ratio R        WCAG contrast floor (default 4.5)
  --dump-a11y                   include the accessibility audit in the report
  --assert-a11y-complete        fail on unlabeled interactive controls
  --sweep-scroll                scroll the first few scroll regions and re-audit
  --assert-no-jitter            fail when a re-measure moves layout bounds
  --assert-touch-targets        fail on interactive controls below 44dp
  --gpu                         probe the headless wgpu + Vello render path
  --probe-ime                   verify IME cursor bounds & Commit/Backspace/Delete round-trip
  --bench-frames N              measure N consecutive frames (p50/p95/max ms)
  --max-p95-ms MS               fail if --bench-frames p95 exceeds MS

Budgets:
  --max-click-dispatch-ms MS --max-headless-frame-ms MS
  --max-overflows N --max-clipped-text-pixels N --max-changed-ratio R
  --sample-ms MS --system-theme dark|light --window-focused true|false
  --change-scale F --pinch-zoom F --drop-file PATH --ink-center-tolerance PX
  --center-tolerance PX --bounds-tolerance PX --alignment-tolerance PX
  --gap-tolerance PX --overlap-tolerance PX --stationary-tolerance PX
  --motion-tolerance PX --settled-tolerance PX --visual-center-tolerance PX"
        .to_owned()
}

fn format_file(path: &str, check_only: bool) -> Result<(), String> {
    let source = fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let formatted = ame_ui::lang::format_source(&source);
    if check_only {
        if formatted == source {
            println!("{path}: formatted");
            Ok(())
        } else {
            Err(format!("{path}: needs formatting; run `amec fmt {path}`"))
        }
    } else if formatted == source {
        println!("{path}: already formatted");
        Ok(())
    } else {
        fs::write(path, formatted).map_err(|error| format!("{path}: {error}"))?;
        println!("{path}: formatted");
        Ok(())
    }
}

#[cfg(test)]
mod main_thread_tests {
    use super::runs_native_window;

    #[test]
    fn measure_help_documents_every_quality_audit_flag() {
        let help = super::measure_usage();
        let source = include_str!("amec/measure/quality_audits.rs");
        let mut flags: Vec<&str> = source
            .match_indices("\"--")
            .filter_map(|(index, _)| {
                let rest = &source[index + 1..];
                let end = rest.find('"')?;
                let flag = &rest[..end];
                (flag.len() > 2
                    && flag
                        .chars()
                        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'))
                .then_some(flag)
            })
            .collect();
        flags.sort_unstable();
        flags.dedup();
        assert!(
            flags.len() >= 10,
            "expected at least the ten audit flags, parsed {}",
            flags.len()
        );
        for flag in flags {
            assert!(help.contains(flag), "amec measure --help is missing {flag}");
        }
    }

    #[test]
    fn native_window_commands_stay_on_the_main_thread() {
        assert!(runs_native_window(Some("run")));
        assert!(runs_native_window(Some("preview")));
        for command in [
            None,
            Some("measure"),
            Some("check"),
            Some("record"),
            Some("--help"),
        ] {
            assert!(
                !runs_native_window(command),
                "{command:?} must use the worker"
            );
        }
    }
}
