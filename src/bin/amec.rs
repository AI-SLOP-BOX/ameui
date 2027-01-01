#![recursion_limit = "512"]

use std::{env, fs, process::ExitCode};

#[path = "amec/agent_cli.rs"]
mod agent_cli;
#[path = "amec/baseline_mask.rs"]
mod baseline_mask;
#[path = "amec/build_cmd.rs"]
mod build_cmd;
// REQ-508: pure build-profile resolver. It lives beside the library sources but
// is compiled into the binary so its only consumer (the `build` command) can
// stay in this file; no library module wiring is required.
#[path = "../build_profile.rs"]
mod build_profile;
#[path = "amec/bundle.rs"]
mod bundle;
#[path = "amec/bundle_plan.rs"]
mod bundle_plan;
#[path = "amec/dev.rs"]
mod dev;
#[path = "amec/doctor.rs"]
mod doctor;
#[path = "amec/doctor_env.rs"]
mod doctor_env;
#[path = "amec/frames.rs"]
mod frames;
#[cfg(test)]
#[path = "amec/frames_tests.rs"]
mod frames_tests;
#[path = "amec/html_report.rs"]
mod html_report;
#[path = "amec/io_guard.rs"]
mod io_guard;
#[path = "amec/lsp.rs"]
mod lsp;
#[path = "amec/measure.rs"]
mod measure;
#[path = "amec/measure_ime_assertions.rs"]
mod measure_ime_assertions;
#[path = "amec/measure_ime_flags.rs"]
mod measure_ime_flags;
#[path = "amec/measure_render_parity.rs"]
mod measure_render_parity;
#[path = "amec/new_cmd.rs"]
mod new_cmd;
#[path = "amec/plugin_manifest.rs"]
mod plugin_manifest;
#[path = "amec/preview_smoke.rs"]
mod preview_smoke;
#[path = "amec/record.rs"]
mod record;
// REQ-575/REQ-551: make the pure snapshot policy modules reachable from the
// CLI. `visual` decodes two PNGs and gates CI on the real pixel diff;
// `snapshot` digests caller-supplied scene JSON and emits a perf report.
#[path = "amec/snapshot.rs"]
mod snapshot;
#[path = "amec/suite.rs"]
mod suite;
#[path = "amec/svg.rs"]
mod svg;
#[path = "amec/target_selector.rs"]
mod target_selector;
#[path = "amec/trace.rs"]
mod trace;
#[path = "amec/usage_and_tests.rs"]
mod usage_and_tests;
#[path = "amec/verify_dump.rs"]
mod verify_dump;
#[path = "amec/visual.rs"]
mod visual;
#[cfg(test)]
#[path = "amec/visual_tests.rs"]
mod visual_tests;

use ame_ui::{
    event::HOST_PROTOCOL_VERSION,
    lang::{AmeRuntime, ExternalTranslationSources, compile_file_with_translations},
    view::ViewTree,
};
use usage_and_tests::{measure_usage, usage};

/// Compile an `.ame` source for headless tooling. Lazy virtual lists need a
/// host-supplied window; seed an empty one so CLI commands can build a tree.
pub(crate) const MAX_AMEC_SOURCE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_AMEC_BYTES: u64 = 64 * 1024 * 1024;

fn read_bounded_file(path: &str, limit: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|error| format!("{path}: {error}"))?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{path}: {error}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{path}: file exceeds {limit} byte limit"));
    }
    Ok(bytes)
}

fn read_source_text(path: &str) -> Result<String, String> {
    let bytes = read_bounded_file(path, MAX_AMEC_SOURCE_BYTES)?;
    String::from_utf8(bytes).map_err(|error| format!("{path}: {error}"))
}

fn compile_headless(path: &str) -> Result<AmeRuntime, String> {
    compile_headless_with_translations(path, &ExternalTranslationSources::default())
}

pub(crate) fn compile_headless_with_translations(
    path: &str,
    sources: &ExternalTranslationSources,
) -> Result<AmeRuntime, String> {
    let mut runtime =
        compile_file_with_translations(path, sources).map_err(|error| error.to_string())?;
    runtime.initialize_lazy_windows_for_headless();
    Ok(runtime)
}

/// Compile an already-loaded root source for headless CLI tooling, expanding
/// relative imports and applying external translations like the file loader.
pub(crate) fn compile_headless_source_with_translations(
    path: &str,
    source: &str,
    sources: &ExternalTranslationSources,
) -> Result<AmeRuntime, String> {
    let mut runtime =
        ame_ui::lang::compile_file_with_source_and_translations(path, source, sources)
            .map_err(|error| error.to_string())?;
    runtime.initialize_lazy_windows_for_headless();
    Ok(runtime)
}

/// Read the value for a value-taking CLI option. A following option token
/// (anything starting with `--`) is never accepted as a value, so a missing
/// value cannot silently turn the next flag into a path or numeric argument.
pub(crate) fn require_option_value(
    value: Option<String>,
    flag: &str,
    expectation: &str,
) -> Result<String, String> {
    match value {
        Some(value) if !value.is_empty() && !value.starts_with("--") => Ok(value),
        _ => Err(format!("{flag} requires {expectation}")),
    }
}

fn create_private_runtime_dir_in(base: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        return None;
    }
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(token, "{byte:02x}");
    }
    let dir = base.join(format!("amec-xdg-{}-{token}", std::process::id()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    match builder.create(&dir) {
        Ok(()) => Some(dir),
        Err(_) => None,
    }
}

fn ensure_xdg_runtime_dir() {
    if env::var_os("XDG_RUNTIME_DIR").is_none()
        && let Some(dir) = create_private_runtime_dir_in(&env::temp_dir())
    {
        // SAFETY: called at process startup before worker threads are spawned.
        unsafe {
            env::set_var("XDG_RUNTIME_DIR", &dir);
        }
    }
}

fn main() -> ExitCode {
    ensure_xdg_runtime_dir();
    // Run the language pipeline on a generously sized stack: Kagari-scale
    // `.ame` sources walk recursively through lowering, validation, tree
    // construction, and JSON emission, and the default 8 MiB main stack
    // overflows on deeply expanded trees (REQ-367).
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
    let mut args = expand_eq_flags(env::args().skip(1)).into_iter().peekable();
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
    if matches!(args.peek().map(String::as_str), Some("--help" | "-h"))
        && !matches!(
            command.as_str(),
            "measure"
                | "doctor"
                | "suite"
                | "visual"
                | "frames"
                | "snapshot"
                | "trace"
                | "svg"
                | "lsp"
                | "record"
                | "dev"
                | "new"
                | "check"
        )
    {
        println!("{}", usage());
        return Ok(());
    }
    if command == "fmt" {
        return format_paths(args.collect::<Vec<_>>());
    }
    match command.as_str() {
        "bundle" => return build_cmd::run_bundle(args),
        "doctor" => return doctor::run(args.collect()),
        "build" => return build_cmd::run_build(args),
        "dev" => return dev::run(args),
        "new" => return new_cmd::new_project(args.collect()),
        "lsp" => return lsp::run(args.collect()),
        "schema" => return agent_cli::schema_command(&args.collect::<Vec<_>>()),
        "check" => {
            let mut rest: Vec<String> = Vec::new();
            if let Some(first) = args.next() {
                rest.push(first);
            }
            rest.extend(args);
            return agent_cli::check_command(&rest);
        }
        "visual" => return visual::run(args.collect()),
        "frames" => return frames::run(args.collect()),
        "snapshot" => return snapshot::run(args.collect()),
        "suite" => return suite::run(args.collect()),
        _ => {}
    }

    let path = args.next().ok_or_else(usage)?;
    match command.as_str() {
        "codegen" => return build_cmd::run_codegen(path, args),
        "svg" => {
            if matches!(path.as_str(), "--help" | "-h") {
                println!("{}", svg::usage());
                return Ok(());
            }
            let arguments: Vec<String> = args.collect();
            let runtime = compile_headless(&path)?;
            return svg::run(path, runtime, arguments);
        }
        "trace" => {
            if matches!(path.as_str(), "--help" | "-h") {
                println!("{}", trace::usage());
                return Ok(());
            }
            let arguments: Vec<String> = args.collect();
            return trace::run(path, arguments);
        }
        "record" => {
            if matches!(path.as_str(), "--help" | "-h") {
                println!("{}", record::usage());
                return Ok(());
            }
            let arguments: Vec<String> = args.collect();
            return record::run(&path, &arguments);
        }
        "measure" => {
            let mut all: Vec<String> = Vec::new();
            all.push(path.clone());
            all.extend(args);
            if let Some(app_bin_idx) = all.iter().position(|item| item == "--app-bin") {
                let app_bin = all
                    .get(app_bin_idx + 1)
                    .ok_or_else(|| "--app-bin requires a binary path".to_owned())?
                    .clone();
                let mut rest = Vec::with_capacity(all.len().saturating_sub(2));
                for (idx, item) in all.into_iter().enumerate() {
                    if idx != app_bin_idx && idx != app_bin_idx + 1 {
                        rest.push(item);
                    }
                }
                return measure::run_host_app_probe(std::path::PathBuf::from(app_bin), rest);
            }
            let (path, arguments) = if let Some(idx) = select_measure_source_index(&all) {
                let file = all.remove(idx);
                (file, all)
            } else {
                (all[0].clone(), all[1..].to_vec())
            };
            if matches!(path.as_str(), "--help" | "-h") {
                println!("{}", measure_usage());
                return Ok(());
            }
            let source = read_source_text(&path)?;
            let (translation_sources, strict_locales) =
                bundle::extract_measure_translation_sources(&arguments);
            let compile_started = std::time::Instant::now();
            let runtime = compile_headless_with_translations(&path, &translation_sources)?;
            let compile_ms = compile_started.elapsed().as_secs_f64() * 1000.0;
            let parity_issues = runtime.check_locale_parity();
            if strict_locales && !parity_issues.is_empty() {
                let summary = parity_issues
                    .iter()
                    .map(|issue| issue.summary())
                    .collect::<Vec<_>>()
                    .join(" | ");
                return Err(format!("locale parity check failed: {summary}"));
            }
            for issue in &parity_issues {
                eprintln!("warning: {}", issue.summary());
            }
            return measure::run(path, source, runtime, compile_ms, arguments);
        }
        "verify-dump" => return verify_dump::run(&path),
        "export-assets" => return build_cmd::run_export_assets(path, args),
        "pack" => return build_cmd::run_pack(path, args),
        "run" if path.ends_with(".amec") => {
            if args.next().is_some() {
                return Err(usage());
            }
            let blob = read_bounded_file(&path, MAX_AMEC_BYTES)?;
            return ame_ui::lang::run_amec_blob(&blob);
        }
        _ => {}
    }

    let source = read_source_text(&path)?;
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
            let mut scale = 1.0f32;
            let mut rest = Vec::new();
            let mut iter = args;
            while let Some(flag) = iter.next() {
                if flag == "--scale" {
                    let raw = iter.next().ok_or("--scale needs a value")?;
                    scale = raw
                        .parse::<f32>()
                        .map_err(|e| format!("bad --scale: {e}"))?;
                    if !scale.is_finite() || scale <= 0.0 {
                        return Err("--scale must be a finite positive number".to_owned());
                    }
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
            let harness =
                ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, scale)
                    .map_err(|error| error.to_string())?;
            let exported =
                ame_ui::semantic_export::semantic_tree_with_bounds(harness.tree(), scale, &|id| {
                    harness.layout_metrics(id).map(|m| m.bounds)
                });
            println!(
                "{}",
                serde_json::to_string_pretty(&exported).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        "preview" => {
            runtime.apply_os_locale();
            let flags: Vec<_> = args.collect();
            let parsed = preview_smoke::parse_preview_args(&flags)
                .map_err(|error| format!("{error}\n{}", usage()))?;
            runtime.set_frame_metrics_output(parsed.metrics);
            runtime.set_layout_inspector_output(parsed.inspect);
            if parsed.layout_motion {
                runtime.set_layout_motion_interpolation(true);
            }
            if let Some(smoke_path) = parsed.smoke_path.as_deref() {
                preview_smoke::run_preview_smoke(
                    runtime,
                    smoke_path,
                    parsed.output_json,
                    parsed.timeout_ms,
                )
            } else if parsed.watch {
                runtime
                    .run_with_reload(path, source)
                    .map_err(|error| format!("failed to run native Ame preview: {error}"))
            } else {
                runtime
                    .run()
                    .map_err(|error| format!("failed to run native Ame preview: {error}"))
            }
        }
        "run" if args.next().is_none() => {
            runtime.apply_os_locale();
            runtime.run()
        }
        .map_err(|error| format!("failed to run native Ame app: {error}")),
        _ => Err(usage()),
    }
}

fn select_measure_source_index(all: &[String]) -> Option<usize> {
    all.iter()
        .enumerate()
        .find_map(|(idx, item)| {
            (item.ends_with(".ame") && (idx == 0 || !all[idx - 1].starts_with('-'))).then_some(idx)
        })
        .or_else(|| all.iter().position(|item| item.ends_with(".ame")))
}

fn format_paths(arguments: Vec<String>) -> Result<(), String> {
    let mut check_only = false;
    let mut paths = Vec::new();
    for arg in arguments {
        if arg == "--check" {
            check_only = true;
        } else if arg.starts_with('-') {
            return Err(usage());
        } else {
            paths.push(arg);
        }
    }
    if paths.is_empty() {
        return Err(usage());
    }
    let mut files = Vec::new();
    for raw in paths {
        let path = std::path::Path::new(&raw);
        if path.is_dir() {
            doctor::collect_ame_files(path, &mut files)?;
        } else {
            files.push(path.to_path_buf());
        }
    }
    if files.is_empty() {
        return Err("no .ame files found".to_owned());
    }
    let mut errors = Vec::new();
    for file in files {
        if let Err(error) = new_cmd::format_file(&file.to_string_lossy(), check_only) {
            errors.push(error);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// Expands `--flag=value` arguments into `["--flag", "value"]` across all
/// `amec` subcommands while leaving positional args, values containing `=`,
/// and anything after `--` untouched.
fn expand_eq_flags(raw: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut expanded = Vec::new();
    let mut passthrough = false;
    for arg in raw {
        if passthrough {
            expanded.push(arg);
            continue;
        }
        if arg == "--" {
            passthrough = true;
            expanded.push(arg);
            continue;
        }
        if let Some((flag, value)) = arg.split_once('=')
            && flag.starts_with("--")
            && flag.len() > 2
        {
            expanded.push(flag.to_owned());
            expanded.push(value.to_owned());
            continue;
        }
        expanded.push(arg);
    }
    expanded
}

#[cfg(test)]
mod eq_flag_tests {
    use super::{expand_eq_flags, select_measure_source_index};

    #[test]
    fn expands_long_flag_equals_value_and_preserves_rest() {
        let input = [
            "measure",
            "examples/cjk_tracking.ame",
            "--theme=light",
            "--width=800",
            "--expr=a=b",
            "--flag-with-dash=ok",
            "key=val",
            "--",
            "--raw=kept",
        ]
        .into_iter()
        .map(str::to_owned);
        assert_eq!(
            expand_eq_flags(input),
            vec![
                "measure",
                "examples/cjk_tracking.ame",
                "--theme",
                "light",
                "--width",
                "800",
                "--expr",
                "a=b",
                "--flag-with-dash",
                "ok",
                "key=val",
                "--",
                "--raw=kept",
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn private_runtime_dir_creation_uses_unique_private_directories() {
        use std::os::unix::fs::PermissionsExt as _;
        let base =
            std::env::temp_dir().join(format!("amec_runtime_dir_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let first = super::create_private_runtime_dir_in(&base).unwrap();
        let second = super::create_private_runtime_dir_in(&base).unwrap();
        assert_ne!(first, second);
        for dir in [&first, &second] {
            let mode = std::fs::symlink_metadata(dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
            assert!(std::fs::symlink_metadata(dir).unwrap().is_dir());
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn require_option_value_rejects_missing_and_option_like_values() {
        assert_eq!(
            super::require_option_value(Some("out.json".into()), "--output", "a path").unwrap(),
            "out.json"
        );
        assert!(super::require_option_value(None, "--output", "a path").is_err());
        assert!(super::require_option_value(Some(String::new()), "--output", "a path").is_err());
        assert!(super::require_option_value(Some("--other".into()), "--output", "a path").is_err());
        assert_eq!(
            super::require_option_value(Some("-".into()), "--output", "a path").unwrap(),
            "-"
        );
    }

    #[test]
    fn measure_source_ignores_ame_flag_values_before_the_source() {
        let args: Vec<String> = ["--translations", "en.ame", "app.ame"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(select_measure_source_index(&args), Some(2));

        let args: Vec<String> = ["app.ame", "--translations", "en.ame"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(select_measure_source_index(&args), Some(0));

        let args: Vec<String> = ["--width", "400", "app.ame"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(select_measure_source_index(&args), Some(2));
    }
}
