//! Static guards for the #3157 FFI helper consolidation.
//!
//! Raw pointer conversions and Objective-C ownership transfers must stay in
//! the audited helper modules (`lang/ffi/canvas/c_api.rs` pointer helpers and
//! `platform/apple_objc.rs`), so future call sites cannot silently reintroduce
//! per-site `unsafe` pointer handling.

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

fn code_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
}

#[test]
fn canvas_c_exports_route_raw_pointers_through_helpers() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lang/ffi/canvas/c_api.rs");
    let text = std::fs::read_to_string(&path).expect("c_api.rs readable");
    let marker = text
        .find("fn clipped_axis")
        .expect("helper section marker present");
    let exports = &text[marker..];
    let unsafe_blocks: Vec<usize> = code_lines(exports)
        .filter(|(_, line)| line.contains("unsafe {"))
        .map(|(index, _)| index + 1)
        .collect();
    assert!(
        unsafe_blocks.is_empty(),
        "c_api.rs export bodies must route pointer conversions through helpers; raw unsafe at lines {unsafe_blocks:?}"
    );
    assert!(!exports.contains("from_raw_parts"));
    for helper in [
        "fn canvas_mut<'a>",
        "fn input_bytes<'a>",
        "fn output_bytes<'a>",
    ] {
        assert!(
            text.contains(helper),
            "expected audited pointer helper `{helper}`"
        );
    }
}

#[test]
fn platform_objc_adapters_keep_raw_ownership_in_apple_objc_helpers() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform");
    let mut paths = Vec::new();
    platform_sources(&root, &mut paths);
    let mut violations = Vec::new();
    for path in paths {
        if path.file_name().and_then(|name| name.to_str()) == Some("apple_objc.rs") {
            continue;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        let relative = path
            .strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")))
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        for (index, line) in code_lines(&text) {
            if line.contains("Retained::from_raw")
                || line.contains("Retained::<AnyObject>::from_raw")
                || line.contains("Retained::retain(")
            {
                violations.push(format!("{relative}:{}: {line}", index + 1));
            }
            if line.contains("(*text).to_string()")
                || line.contains("(*ptr).to_string()")
                || line.contains("(*name).to_string()")
            {
                violations.push(format!("{relative}:{}: {line}", index + 1));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Objective-C raw pointer ownership must go through platform::apple_objc helpers:\n{}",
        violations.join("\n")
    );
}

#[test]
fn apple_objc_helper_module_documents_its_invariants() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform/host/apple_objc.rs");
    let text = std::fs::read_to_string(&path).expect("apple_objc.rs readable");
    for helper in [
        "pub(crate) fn class(",
        "pub(crate) fn owned(",
        "pub(crate) fn retained(",
        "pub(crate) fn alloc_init(",
        "pub(crate) fn new_object(",
        "pub(crate) fn string_from_obj(",
        "pub(crate) struct ObjcHandle",
    ] {
        assert!(text.contains(helper), "expected helper `{helper}`");
    }
    let safety_blocks = text.matches("// SAFETY:").count();
    let unsafe_blocks = text.matches("unsafe {").count();
    assert!(
        safety_blocks >= unsafe_blocks && unsafe_blocks > 0,
        "every unsafe block in apple_objc.rs needs a SAFETY note ({unsafe_blocks} blocks, {safety_blocks} notes)"
    );
}
