use std::{fs, path::PathBuf};

use super::{build_profile, bundle, compile_headless, usage};

pub(super) fn run_bundle(args: impl Iterator<Item = String>) -> Result<(), String> {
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
    bundle::run(&source_path, &out_dir)
}

pub(super) fn run_build(args: impl Iterator<Item = String>) -> Result<(), String> {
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
    let bytecode = target.as_str() == "bytecode";
    let runtime = compile_headless(&source_path)?;
    // Emit the resolved profile before the target-specific early returns so
    // every build mode gets the same manifest treatment.
    if let Some(path) = manifest_path {
        let profile = build_profile::resolve(minimal, platform);
        let manifest = profile.manifest(&runtime.app_name, &target);
        let text = serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
        fs::write(&path, format!("{text}\n")).map_err(|error| format!("{path}: {error}"))?;
        eprintln!("wrote build manifest to {path}");
    }
    if bytecode {
        let blob = ame_ui::lang::emit_bytecode_amec(&runtime).map_err(|error| error.to_string())?;
        match output_path {
            Some(path) => {
                fs::write(&path, &blob).map_err(|error| format!("{path}: {error}"))?;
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
            fs::write(&path, code).map_err(|error| format!("{path}: {error}"))?;
            eprintln!("wrote {path}");
        }
        None => println!("{code}"),
    }
    Ok(())
}

pub(super) fn run_codegen(path: String, args: impl Iterator<Item = String>) -> Result<(), String> {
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
    Ok(())
}

pub(super) fn run_export_assets(
    path: String,
    args: impl Iterator<Item = String>,
) -> Result<(), String> {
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
    Ok(())
}

pub(super) fn run_pack(path: String, args: impl Iterator<Item = String>) -> Result<(), String> {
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
    Ok(())
}
