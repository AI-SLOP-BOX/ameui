use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use super::{build_profile, bundle, compile_headless, direct_apk, usage};
use ame_ui::atomic_file::atomic_write;

pub(super) fn run_bundle(args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut source_path: Option<String> = None;
    let mut out_dir: Option<String> = None;
    let mut options = bundle::BundleOptions::default();
    let remaining: Vec<String> = args.collect();
    let mut iter = remaining.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--out" => {
                let dir = crate::require_option_value(iter.next(), "--out", "a directory path")?;
                out_dir = Some(dir);
            }
            "--platform" => {
                let value =
                    crate::require_option_value(iter.next(), "--platform", "a platform name")?;
                options.platform = bundle::BundlePlatform::parse(&value)?;
            }
            "--dry-run" => options.dry_run = true,
            "--allow-jit" => options.allow_jit = true,
            "--version" => {
                options.version =
                    crate::require_option_value(iter.next(), "--version", "a version")?;
            }
            "--bundle-id" => {
                options.bundle_id = Some(crate::require_option_value(
                    iter.next(),
                    "--bundle-id",
                    "a bundle id",
                )?);
            }
            "--sign-identity" => {
                options.sign_identity = Some(crate::require_option_value(
                    iter.next(),
                    "--sign-identity",
                    "a signing identity",
                )?);
            }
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
    bundle::run_with_options(&source_path, &out_dir, &options)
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
    if remaining
        .iter()
        .any(|arg| arg == "--android" || arg == "--direct")
    {
        return direct_apk::run_direct(remaining);
    }
    let mut iter = remaining.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--target" => {
                let value =
                    crate::require_option_value(iter.next(), "--target", "rust or bytecode")?;
                if value != "rust" && value != "bytecode" {
                    return Err(format!("unknown --target `{value}`; use rust or bytecode"));
                }
                if target.is_some() {
                    return Err("duplicate --target flag".to_owned());
                }
                target = Some(value);
            }
            "--output" | "-o" => {
                let path = crate::require_option_value(iter.next(), &item, "an output file path")?;
                output_path = Some(path);
            }
            "--emit-app" => {
                let dir =
                    crate::require_option_value(iter.next(), "--emit-app", "a directory path")?;
                emit_app_dir = Some(dir);
            }
            "--minimal" if !minimal => minimal = true,
            "--platform" => {
                let value =
                    crate::require_option_value(iter.next(), "--platform", "native|wasm32")?;
                platform = build_profile::parse_platform(&value)?;
            }
            "--manifest" => {
                manifest_path = Some(crate::require_option_value(
                    iter.next(),
                    "--manifest",
                    "a file path",
                )?)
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
    if emit_app_dir.is_some() && bytecode {
        return Err("--emit-app cannot be combined with --target bytecode".to_owned());
    }
    if emit_app_dir.is_some() && output_path.is_some() {
        return Err("--emit-app cannot be combined with --output/-o".to_owned());
    }
    if bytecode && output_path.is_none() {
        return Err("--target bytecode requires -o OUT.amec (the blob is binary)".to_owned());
    }
    let runtime = compile_headless(&source_path)?;
    // Emit the resolved profile before the target-specific early returns so
    // every build mode gets the same manifest treatment.
    if let Some(path) = manifest_path {
        let profile = build_profile::resolve(minimal, platform);
        let manifest = profile.manifest(&runtime.app_name, &target);
        let text = serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
        atomic_write(std::path::Path::new(&path), format!("{text}\n").as_bytes())
            .map_err(|error| format!("{path}: {error}"))?;
        eprintln!("wrote build manifest to {path}");
    }
    if bytecode {
        let blob = ame_ui::lang::emit_bytecode_amec(&runtime).map_err(|error| error.to_string())?;
        match output_path {
            Some(path) => {
                atomic_write(std::path::Path::new(&path), &blob)
                    .map_err(|error| format!("{path}: {error}"))?;
                eprintln!("wrote {} bytes to {path}", blob.len());
            }
            None => unreachable!("bytecode output path was validated before compiling"),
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
        ame_ui::lang::emit_rust_app_skeleton(&runtime, dir).map_err(|error| error.to_string())?;
        eprintln!("wrote emit-app skeleton to {}", dir.display());
        return Ok(());
    }
    let code = ame_ui::lang::emit_static_view_rust(&runtime).map_err(|error| error.to_string())?;
    match output_path {
        Some(path) => {
            atomic_write(std::path::Path::new(&path), code.as_bytes())
                .map_err(|error| format!("{path}: {error}"))?;
            eprintln!("wrote {path}");
        }
        None => println!("{code}"),
    }
    Ok(())
}

pub(super) fn run_codegen(path: String, args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut target: Option<String> = None;
    let mut source_path: Option<String> = None;
    let mut remaining = vec![path];
    remaining.extend(args);
    let mut iter = remaining.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--target" => {
                let value =
                    crate::require_option_value(iter.next(), "--target", "typescript or python")?;
                if value != "typescript" && value != "python" {
                    return Err(format!(
                        "unknown codegen target `{value}`; use typescript or python"
                    ));
                }
                if target.is_some() {
                    return Err("duplicate --target flag".to_owned());
                }
                target = Some(value);
            }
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

fn safe_asset_destination(output_dir: &Path, filename: &str) -> Result<PathBuf, String> {
    let rel = Path::new(filename);
    if rel.as_os_str().is_empty() || rel.is_absolute() {
        return Err(format!("invalid asset path `{filename}`"));
    }
    let mut clean = PathBuf::new();
    for component in rel.components() {
        match component {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("asset path `{filename}` escapes output directory"));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(format!("invalid asset path `{filename}`"));
    }
    Ok(output_dir.join(clean))
}

pub(super) fn run_export_assets(
    path: String,
    args: impl Iterator<Item = String>,
) -> Result<(), String> {
    let mut output_dir = PathBuf::from("assets");
    let mut source_path: Option<String> = None;
    let mut remaining = vec![path];
    remaining.extend(args);
    let mut iter = remaining.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--output" | "-o" => {
                let dir = crate::require_option_value(iter.next(), &item, "a directory path")?;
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
        let dest = safe_asset_destination(&output_dir, filename)?;
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        atomic_write(&dest, bytes).map_err(|error| format!("{}: {error}", dest.display()))?;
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
    let mut remaining = vec![path];
    remaining.extend(args);
    let mut source_path: Option<String> = None;
    let mut iter = remaining.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "-o" | "--output" => {
                let path = crate::require_option_value(iter.next(), &item, "an output file path")?;
                out_path = Some(path);
            }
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
    atomic_write(std::path::Path::new(&dest), &blob).map_err(|e| format!("{dest}: {e}"))?;
    println!("packed {} bytes -> {dest}", blob.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_rejects_missing_output_and_emit_app_values() {
        let err = run_build(
            ["app.ame", "--target", "rust", "-o"]
                .into_iter()
                .map(str::to_owned),
        )
        .expect_err("missing -o value must error");
        assert!(err.contains("requires an output file path"));

        let err = run_build(
            ["app.ame", "--target", "rust", "--emit-app"]
                .into_iter()
                .map(str::to_owned),
        )
        .expect_err("missing --emit-app value must error");
        assert!(err.contains("requires a directory path"));

        let err = run_build(
            ["app.ame", "--target", "wasm"]
                .into_iter()
                .map(str::to_owned),
        )
        .expect_err("unknown --target must error");
        assert!(err.contains("unknown --target"));

        let err = run_build(
            ["app.ame", "--target", "bytecode", "--emit-app", "out"]
                .into_iter()
                .map(str::to_owned),
        )
        .expect_err("bytecode plus --emit-app must error");
        assert!(err.contains("--emit-app cannot be combined with --target bytecode"));

        let err = run_build(
            [
                "app.ame",
                "--target",
                "rust",
                "--emit-app",
                "out",
                "-o",
                "out.rs",
            ]
            .into_iter()
            .map(str::to_owned),
        )
        .expect_err("--emit-app plus -o must error");
        assert!(err.contains("--emit-app cannot be combined with --output/-o"));
    }

    #[test]
    fn failed_bytecode_build_does_not_write_manifest() {
        let dir = std::env::temp_dir().join(format!("amec_build_manifest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("app.ame");
        std::fs::write(
            &source,
            "app ManifestSideEffect {\n  window { title: \"M\" size: 320, 240 min_size: 200, 160 }\n  view { Text(\"ok\") }\n}\n",
        )
        .unwrap();
        let manifest = dir.join("build-manifest.json");
        let err = run_build(
            [
                source.to_string_lossy().into_owned(),
                "--target".to_owned(),
                "bytecode".to_owned(),
                "--manifest".to_owned(),
                manifest.to_string_lossy().into_owned(),
            ]
            .into_iter(),
        )
        .expect_err("bytecode build without -o must fail");
        assert!(err.contains("requires -o"), "{err}");
        assert!(
            !manifest.exists(),
            "a failed build must not leave a stale manifest behind"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundle_and_pack_reject_missing_flag_values() {
        let err = run_bundle(["app.ame", "--out"].into_iter().map(str::to_owned))
            .expect_err("missing --out value must error");
        assert!(err.contains("--out requires a directory path"));

        let err = run_pack("app.ame".to_owned(), ["-o".to_owned()].into_iter())
            .expect_err("missing -o value must error");
        assert!(err.contains("requires an output file path"));
    }

    #[test]
    fn safe_asset_destination_blocks_traversal_and_allows_nested_paths() {
        let root = Path::new("/tmp/assets");
        assert!(safe_asset_destination(root, "../secret.png").is_err());
        assert!(safe_asset_destination(root, "/etc/passwd").is_err());
        assert_eq!(
            safe_asset_destination(root, "icons/logo.png").unwrap(),
            PathBuf::from("/tmp/assets/icons/logo.png")
        );
    }

    #[cfg(unix)]
    #[test]
    fn build_refuses_symlink_output_and_preserves_target() {
        let dir =
            std::env::temp_dir().join(format!("amec_build_symlink_output_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("main.ame");
        fs::write(
            &source,
            "app Main {\n  window { title: \"M\" size: 300, 200 min_size: 200, 120 }\n  view { Text(\"ok\") }\n}\n",
        )
        .unwrap();
        let real = dir.join("real.rs");
        fs::write(&real, b"keep").unwrap();
        let link = dir.join("out.rs");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let err = run_build(
            [
                source.to_str().unwrap().to_owned(),
                "--target".to_owned(),
                "rust".to_owned(),
                "-o".to_owned(),
                link.to_str().unwrap().to_owned(),
            ]
            .into_iter(),
        )
        .unwrap_err();

        assert!(err.contains("out.rs"), "{err}");
        assert_eq!(fs::read(&real).unwrap(), b"keep");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pack_writes_output_without_temp_artifacts() {
        let dir = std::env::temp_dir().join(format!("amec_pack_atomic_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("main.ame");
        fs::write(
            &source,
            "app Main {\n  window { title: \"M\" size: 300, 200 min_size: 200, 120 }\n  view { Text(\"ok\") }\n}\n",
        )
        .unwrap();
        let dest = dir.join("main.amec");

        run_pack(
            source.to_str().unwrap().to_owned(),
            ["-o".to_owned(), dest.to_str().unwrap().to_owned()].into_iter(),
        )
        .unwrap();

        assert!(dest.is_file());
        let mut names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["main.ame", "main.amec"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
