//! Lint guard: `src/bin/amec/` production code must use the shared bounded
//! I/O, image-decoding, and private temp-dir helpers instead of raw calls.

use std::path::{Path, PathBuf};

fn production_source(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    if name.contains("test") {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let mut source = String::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("#[cfg(") && trimmed.contains("test") {
            break;
        }
        source.push_str(line);
        source.push('\n');
    }
    Some(source)
}

fn amec_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            amec_sources(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn amec_production_io_goes_through_shared_bounded_helpers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bin/amec");
    let mut paths = Vec::new();
    amec_sources(&root, &mut paths);
    assert!(!paths.is_empty(), "no amec sources found under {root:?}");

    let forbidden = [
        "std::fs::read(",
        "std::fs::read_to_string(",
        "fs::read(",
        "fs::read_to_string(",
        "image::open(",
    ];
    let mut violations = Vec::new();
    for path in paths {
        let Some(source) = production_source(&path) else {
            continue;
        };
        let is_helper = path.ends_with("io_guard.rs");
        for (index, line) in source.lines().enumerate() {
            for pattern in forbidden {
                if line.contains(pattern) {
                    violations.push(format!("{}:{}: {line}", path.display(), index + 1));
                }
            }
            if !is_helper
                && (line.contains("ImageReader::open(")
                    || line.contains("std::env::temp_dir().join("))
            {
                violations.push(format!("{}:{}: {line}", path.display(), index + 1));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "raw amec I/O calls found; use crate::io_guard helpers instead:\n{}",
        violations.join("\n")
    );
}
