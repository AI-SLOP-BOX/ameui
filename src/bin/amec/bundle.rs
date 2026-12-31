//! `amec bundle` — a minimal, deterministic single-platform distribution
//! slice (REQ-223). It validates a `.ame` source by compiling it and writes a
//! self-contained bundle directory holding the source, a manifest, and a
//! one-line run instruction. Real installers / code signing / platform
//! packaging are deliberately out of scope for this slice.

use ame_ui::atomic_file::atomic_write;
use ame_ui::lang::{ExternalTranslationSources, compile_file};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// This slice targets the desktop host only. Deterministic by design.
const TARGET_PLATFORM: &str = "desktop";

/// Compile (and thereby validate) `source_path`, then write a bundle into
/// `out_dir` containing `app.ame`, `manifest.json`, and `README.txt`.
pub fn run(source_path: &str, out_dir: &str) -> Result<(), String> {
    let source =
        fs::read_to_string(source_path).map_err(|error| format!("{source_path}: {error}"))?;
    // Validation happens through the full compile pipeline, which expands
    // imports just like `amec check`/`amec run` do.
    let runtime = compile_file(source_path).map_err(|error| error.to_string())?;

    let out = Path::new(out_dir);
    fs::create_dir_all(out).map_err(|error| format!("{}: {error}", out.display()))?;

    // 1. Verbatim copy of the entry source as `app.ame` and recursive copies
    // of all imported `.ame` modules preserving their relative paths.
    let app_dest = out.join("app.ame");
    atomic_write(&app_dest, source.as_bytes())
        .map_err(|error| format!("{}: {error}", app_dest.display()))?;
    let entry_canonical =
        fs::canonicalize(source_path).map_err(|error| format!("{source_path}: {error}"))?;
    let entry_dir = entry_canonical.parent().unwrap_or_else(|| Path::new("."));
    let mut visited = BTreeSet::new();
    let mut copied_imports = BTreeSet::new();
    copy_imports_recursive(
        entry_dir,
        &entry_canonical,
        &source,
        out,
        &mut visited,
        &mut copied_imports,
    )?;

    // 2. Deterministic manifest: sorted, de-duplicated imported module paths.
    let manifest = serde_json::json!({
        "app_name": runtime.app_name,
        "window_title": runtime.rendered_window_title(),
        "target_platform": TARGET_PLATFORM,
        "imports": copied_imports.into_iter().collect::<Vec<_>>(),
    });
    let manifest_text =
        serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?;
    let manifest_dest = out.join("manifest.json");
    atomic_write(&manifest_dest, format!("{manifest_text}\n").as_bytes())
        .map_err(|error| format!("{}: {error}", manifest_dest.display()))?;

    // 3. One-line run instruction.
    let readme_dest = out.join("README.txt");
    atomic_write(&readme_dest, b"Run with: amec run app.ame\n")
        .map_err(|error| format!("{}: {error}", readme_dest.display()))?;

    eprintln!("wrote bundle to {}", out.display());
    Ok(())
}

/// Extract the set of imported module *file names* from `import "…";` lines.
/// `compile_file` above is the authoritative import resolver; this only records
/// and copies the referenced files for the bundle.
fn copy_imports_recursive(
    entry_dir: &Path,
    file_path: &Path,
    source: &str,
    out_dir: &Path,
    visited: &mut BTreeSet<std::path::PathBuf>,
    copied: &mut BTreeSet<String>,
) -> Result<(), String> {
    let parent_dir = file_path.parent().unwrap_or(entry_dir);
    for raw_import in raw_import_paths(source) {
        let imported = parent_dir.join(&raw_import);
        let canonical = fs::canonicalize(&imported)
            .map_err(|error| format!("{}: {error}", imported.display()))?;
        if !visited.insert(canonical.clone()) {
            continue;
        }
        let rel = canonical.strip_prefix(entry_dir).map_err(|_| {
            format!(
                "import {} escapes bundle root {}",
                canonical.display(),
                entry_dir.display()
            )
        })?;
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let dest = out_dir.join(rel);
        if let Some(dest_parent) = dest.parent() {
            fs::create_dir_all(dest_parent)
                .map_err(|error| format!("{}: {error}", dest_parent.display()))?;
        }
        const MAX_BUNDLE_MODULE_BYTES: u64 = 16 * 1024 * 1024;
        if fs::metadata(&canonical)
            .map_err(|error| format!("{}: {error}", canonical.display()))?
            .len()
            > MAX_BUNDLE_MODULE_BYTES
        {
            return Err(format!(
                "{}: module exceeds 16 MiB limit",
                canonical.display()
            ));
        }
        let mod_src = fs::read_to_string(&canonical)
            .map_err(|error| format!("{}: {error}", canonical.display()))?;
        atomic_write(&dest, mod_src.as_bytes())
            .map_err(|error| format!("{}: {error}", dest.display()))?;
        copied.insert(rel_str);
        copy_imports_recursive(entry_dir, &canonical, &mod_src, out_dir, visited, copied)?;
    }
    Ok(())
}

fn strip_line_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else if b == b'"' {
            in_string = true;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn raw_import_paths(source: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in source.lines() {
        let line = strip_line_comment(line).trim();
        let Some(rest) = line.strip_prefix("import") else {
            continue;
        };
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(path) = rest.trim().strip_suffix(';') else {
            continue;
        };
        let path = path.trim();
        if path.starts_with('"') && path.ends_with('"') && path.len() >= 2 {
            let inner = &path[1..path.len() - 1];
            if !inner.is_empty() {
                paths.push(inner.to_owned());
            }
        }
    }
    paths
}

pub(crate) fn extract_measure_translation_sources(
    args: &[String],
) -> (ExternalTranslationSources, bool) {
    let mut sources = ExternalTranslationSources::default();
    let mut strict_locales = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--translations" if i + 1 < args.len() => {
                sources
                    .ame_files
                    .push(std::path::PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--locales" if i + 1 < args.len() => {
                sources
                    .locales_dirs
                    .push(std::path::PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--strict-locales" => {
                strict_locales = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    (sources, strict_locales)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_import_paths_handles_trailing_comments_and_whitespace() {
        let src = r#"
            import   "theme.ame" ; // trailing comment
            import "sub/components.ame";
            // import "commented_out.ame";
            import "has_//_in_name.ame";
        "#;
        assert_eq!(
            raw_import_paths(src),
            vec!["theme.ame", "sub/components.ame", "has_//_in_name.ame"]
        );
    }

    #[test]
    fn bundle_writes_files_without_temp_artifacts() {
        let dir = std::env::temp_dir().join(format!("amec_bundle_atomic_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("src");
        fs::create_dir_all(src.join("parts")).unwrap();
        fs::write(
            src.join("parts/sub.ame"),
            "component Sub() { Text(\"ok\") }\n",
        )
        .unwrap();
        fs::write(
            src.join("main.ame"),
            "app Main {\n  window { title: \"M\" size: 300, 200 min_size: 200, 120 }\n  import \"parts/sub.ame\";\n  view { Sub() }\n}\n",
        )
        .unwrap();
        let out = dir.join("out");

        run(
            src.join("main.ame").to_str().unwrap(),
            out.to_str().unwrap(),
        )
        .unwrap();

        assert!(out.join("app.ame").is_file());
        assert!(out.join("parts/sub.ame").is_file());
        assert!(out.join("manifest.json").is_file());
        assert!(!has_temp_artifact(&out));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn bundle_refuses_symlink_manifest_destination() {
        let dir = std::env::temp_dir().join(format!(
            "amec_bundle_manifest_symlink_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let src = dir.join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(
            src.join("main.ame"),
            "app Main {\n  window { title: \"M\" size: 300, 200 min_size: 200, 120 }\n  view { Text(\"ok\") }\n}\n",
        )
        .unwrap();
        let out = dir.join("out");
        fs::create_dir_all(&out).unwrap();
        let real = dir.join("real.json");
        fs::write(&real, b"keep").unwrap();
        let link = out.join("manifest.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let err = run(
            src.join("main.ame").to_str().unwrap(),
            out.to_str().unwrap(),
        )
        .unwrap_err();

        assert!(err.contains("manifest.json"), "{err}");
        assert_eq!(fs::read(&real).unwrap(), b"keep");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        let _ = fs::remove_dir_all(&dir);
    }

    fn has_temp_artifact(dir: &Path) -> bool {
        let Ok(entries) = fs::read_dir(dir) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.contains("tmp-") || (entry.path().is_dir() && has_temp_artifact(&entry.path()))
        })
    }
}
