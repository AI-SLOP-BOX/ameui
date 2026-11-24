//! ユーザーが削除を指示したランチャー（`examples/launcher.rs` /
//! `src/launcher_*.rs`）が再混入していないことを固定する。
//!
//! Ame Command (`examples/palette.rs`) は別アプリなので影響しない。

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn names_with(prefix_or_part: &str, dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().and_then(|n| n.to_str()) == Some("target") {
                continue;
            }
            names_with(prefix_or_part, &path, out);
            continue;
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            if name.to_ascii_lowercase().contains(prefix_or_part) {
                out.push(path);
            }
        }
    }
}

#[test]
fn deleted_launcher_has_not_been_resurrected() {
    let root = repo_root();
    let mut found = Vec::new();
    names_with("launcher", &root.join("examples"), &mut found);
    names_with("launcher", &root.join("src"), &mut found);
    assert!(
        found.is_empty(),
        "landed launcher files again (user asked to delete it): {found:?}"
    );
}

#[test]
fn ame_command_palette_still_exists() {
    // The Raycast-style palette is a DIFFERENT app the user explicitly asked
    // to build. It must not be confused with the deleted launcher.
    let root = repo_root();
    assert!(root.join("examples/palette.rs").is_file());
    assert!(root.join("examples/palette/ui.rs").is_file());
}
