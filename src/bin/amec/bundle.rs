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

    // 1. Verbatim copy of the source as `app.ame`.
    let app_dest = out.join("app.ame");
    fs::write(&app_dest, &source).map_err(|error| format!("{}: {error}", app_dest.display()))?;

    // 2. Deterministic manifest: sorted, de-duplicated import file names.
    let manifest = serde_json::json!({
        "app_name": runtime.app_name,
        "window_title": runtime.rendered_window_title(),
        "target_platform": TARGET_PLATFORM,
        "imports": imported_module_names(&source),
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
