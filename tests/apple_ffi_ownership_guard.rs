//! Static ownership guard for Apple `objc2` FFI adapters in `src/platform/`.
//!
//! Every `alloc` site must transfer ownership into a `Retained` immediately so
//! Objective-C objects cannot leak on early-return paths.

use std::path::{Path, PathBuf};

fn platform_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            platform_sources(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Pre-existing manual retain/release implementation tracked separately; new
/// files must not add raw `alloc` ownership without `Retained::from_raw`.
const MANUAL_OWNERSHIP_EXCEPTIONS: &[&str] = &["src/platform/mobile_ios.rs"];

#[test]
fn apple_alloc_sites_transfer_ownership_to_retained() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform");
    let mut paths = Vec::new();
    platform_sources(&root, &mut paths);
    let mut violations = Vec::new();
    for path in paths {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        let relative = path
            .strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")))
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let has_alloc = text.contains(", alloc]");
        if !has_alloc || MANUAL_OWNERSHIP_EXCEPTIONS.contains(&relative.as_str()) {
            continue;
        }
        let uses_retained_from_raw =
            text.contains("Retained::from_raw") || text.contains("Retained::<AnyObject>::from_raw");
        if !uses_retained_from_raw {
            violations.push(format!(
                "{relative}: uses objc2 `alloc` without `Retained::from_raw`"
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "raw Objective-C allocations must be wrapped in Retained:\n{}",
        violations.join("\n")
    );
}
