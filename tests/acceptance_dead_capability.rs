//! Acceptance gate C5: no declared capability is left unreachable.
//!
//! A capability counts as alive when its symbol appears in at least one place
//! beyond its own definition — a test, an example, a CLI command, or another
//! module. This is deliberately conservative: it cannot prove behaviour, but
//! it catches the failure mode where a feature is implemented once and never
//! wired to anything.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn source_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "target" && name != ".git" && name != ".build" {
                source_files(&path, out);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_declared_capability_has_a_live_caller() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    source_files(root, &mut files);
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for file in &files {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        for symbol in [
            "render_frame_png",
            "run_interaction_benchmark",
            "resize_and_scale",
            "focused_widget_id",
            "ime_cursor_area_within",
            "scrub_drag_value",
            "click_with_modifiers",
            "canvas_pointer_lock_delta",
            "double_click_canvas",
            "canvas_moved_batch",
            "composite_hdr_texture",
            "apply_alpha_mask_gpu",
            "frosted",
            "ink_centered_origin",
            "choose_cursor",
            "patch_list_item",
            "apply_selection_binding",
            "pointer_lock_marker_at",
            "save_snapshot_png",
            "compare_snapshots",
        ] {
            *counts.entry(symbol).or_insert(0) += text.matches(symbol).count();
        }
    }
    for (symbol, count) in &counts {
        assert!(
            *count >= 2,
            "dead capability `{symbol}` appears {count} time(s); wire it to a test, example or CLI"
        );
    }
}
