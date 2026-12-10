//! Capability reachability guard — the "ultimate AmeUI" anti-dead-code pin.
//!
//! A module that is implemented + unit-tested but never referenced outside its
//! own file is a capability the user paid for yet cannot reach. This test
//! does a source-level audit: for a curated list of modules that MUST be
//! reachable from a live path (public API re-export, event/render pipeline,
//! CLI, or an example), assert at least one external reference exists.
//!
//! It intentionally does NOT try to make every module reachable — many are
//! pure policy helpers reached only through their parent module (that is
//! fine). It guards the specific modules we have wired, so they cannot silently
//! become dead again.

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

/// Count references to `module::` outside the module's own file and its own
/// `_tests.rs` companion. We scan src/ and examples/ only — the live crate and
/// its demos. Test-only references do not count as reachability.
fn external_refs(module: &str, own_file: &str) -> usize {
    let root = repo_root();
    let needle = format!("{module}::");
    let mut count = 0;
    for dir in [root.join("src"), root.join("examples")] {
        let mut stack = vec![dir];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !name.ends_with(".rs") || name == own_file {
                    continue;
                }
                // Skip sibling test companions of the module itself.
                if name.starts_with(&format!("{module}_tests")) {
                    continue;
                }
                if let Ok(text) = std::fs::read_to_string(&path) {
                    count += text.match_indices(&needle).count();
                }
            }
        }
    }
    count
}

#[test]
fn wired_capabilities_stay_reachable() {
    // (module name, its own source filename) — every entry below was wired in
    // the "make AmeUI ultimate" work. If a future refactor drops the call
    // site, this fails rather than letting the capability go silent again.
    let wired = [
        ("key_sequence", "key_sequence.rs"),
        ("undo_coalesce", "undo_coalesce.rs"),
        ("liquid_glass", "liquid_glass.rs"),
        ("path_morph", "path_morph.rs"),
        ("memory_budget", "memory_budget.rs"),
        ("inspect_hud", "inspect_hud.rs"),
    ];
    let mut dead = Vec::new();
    for (module, file) in wired {
        let n = external_refs(module, file);
        if n == 0 {
            dead.push(module);
        }
    }
    assert!(
        dead.is_empty(),
        "wired capabilities lost their live call site: {dead:?}"
    );
}
