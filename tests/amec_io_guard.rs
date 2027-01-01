//! Lint guard: `src/bin/amec/` production code must use the shared bounded
//! I/O, image-decoding, and private temp-dir helpers instead of raw calls.

use std::path::{Path, PathBuf};

fn is_test_cfg_attribute(trimmed: &str) -> bool {
    trimmed.starts_with("#[cfg(") && trimmed.contains("test") && !trimmed.contains("not(test)")
}

fn production_source(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_string_lossy();
    if name.contains("test") {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let mut source = String::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if is_test_cfg_attribute(trimmed) {
            let mut lookahead = lines.clone();
            let mut next_item = None;
            while let Some(candidate) = lookahead.peek() {
                let candidate = candidate.trim_start();
                if candidate.is_empty()
                    || candidate.starts_with("//")
                    || candidate.starts_with("#[")
                {
                    lookahead.next();
                    continue;
                }
                next_item = Some(candidate);
                break;
            }
            if next_item
                .is_some_and(|item| item.starts_with("mod ") || item.starts_with("pub mod "))
            {
                break;
            }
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

#[test]
fn production_source_ignores_cfg_not_test_and_keeps_inline_cfg_test_items() {
    let dir = std::env::temp_dir().join(format!(
        "amec-io-guard-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("sample.rs");
    std::fs::write(
        &path,
        r#"#[cfg(not(test))]
fn production_only() { std::fs::read("a"); }

#[cfg(test)]
fn test_helper() {}

fn after_helper() { std::fs::read("b"); }

#[cfg(all(test, unix))]
mod tests {
    fn ignored() { std::fs::read("c"); }
}
"#,
    )
    .expect("write sample");

    let source = production_source(&path).expect("source");
    assert!(
        source.contains("production_only") && source.contains("std::fs::read(\"a\")"),
        "cfg(not(test)) must not truncate the scan:\n{source}"
    );
    assert!(
        source.contains("after_helper") && source.contains("std::fs::read(\"b\")"),
        "inline cfg(test) helper must not truncate the scan:\n{source}"
    );
    assert!(
        !source.contains("ignored"),
        "cfg(test) module must be excluded:\n{source}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
