//! `amec bundle` — a minimal, deterministic single-platform distribution
//! slice (REQ-223). It validates a `.ame` source by compiling it and writes a
//! self-contained bundle directory holding the source, a manifest, and a
//! one-line run instruction. Real installers / code signing / platform
//! packaging are deliberately out of scope for this slice.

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
    fs::write(&app_dest, &source).map_err(|error| format!("{}: {error}", app_dest.display()))?;
    let entry_canonical = fs::canonicalize(source_path)
        .map_err(|error| format!("{source_path}: {error}"))?;
    let entry_dir = entry_canonical
        .parent()
        .unwrap_or_else(|| Path::new("."));
    let mut visited = BTreeSet::new();
    let mut copied_imports = BTreeSet::new();
    copy_imports_recursive(entry_dir, &entry_canonical, &source, out, &mut visited, &mut copied_imports)?;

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
    fs::write(&manifest_dest, format!("{manifest_text}\n"))
        .map_err(|error| format!("{}: {error}", manifest_dest.display()))?;

    // 3. One-line run instruction.
    let readme_dest = out.join("README.txt");
    fs::write(&readme_dest, "Run with: amec run app.ame\n")
        .map_err(|error| format!("{}: {error}", readme_dest.display()))?;

    eprintln!("wrote bundle to {}", out.display());
    Ok(())
}

/// Extract the set of imported module *file names* from `import "…";` lines.
/// A simple string scan is sufficient here; `compile_file` above is the
/// authoritative import resolver, this only records the names for the
/// manifest. Results are sorted for determinism.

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
        let mod_src = fs::read_to_string(&canonical)
            .map_err(|error| format!("{}: {error}", canonical.display()))?;
        fs::write(&dest, &mod_src)
            .map_err(|error| format!("{}: {error}", dest.display()))?;
        copied.insert(rel_str);
        copy_imports_recursive(entry_dir, &canonical, &mod_src, out_dir, visited, copied)?;
    }
    Ok(())
}

fn raw_import_paths(source: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in source.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("import ") else {
            continue;
        };
        let Some(path) = rest.strip_suffix(';') else {
            continue;
        };
        let path = path.trim().trim_matches('"');
        if !path.is_empty() {
            paths.push(path.to_owned());
        }
    }
    paths
}

#[allow(dead_code)]
fn imported_module_names(source: &str) -> Vec<String> {
    let mut names = BTreeSet::new();
    for line in source.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("import ") else {
            continue;
        };
        let Some(path) = rest.strip_suffix(';') else {
            continue;
        };
        let path = path.trim().trim_matches('"');
        if path.is_empty() {
            continue;
        }
        let file_name = Path::new(path)
            .file_name()
            .and_then(|part| part.to_str())
            .unwrap_or(path);
        names.insert(file_name.to_owned());
    }
    names.into_iter().collect()
}
pub(crate) fn extract_measure_translation_sources(args: &[String]) -> (ExternalTranslationSources, bool) {
    let mut sources = ExternalTranslationSources::default();
    let mut strict_locales = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--translations" if i + 1 < args.len() => {
                sources.ame_files.push(std::path::PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--locales" if i + 1 < args.len() => {
                sources.locales_dirs.push(std::path::PathBuf::from(&args[i + 1]));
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
