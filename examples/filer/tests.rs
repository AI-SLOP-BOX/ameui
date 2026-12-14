use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn scratch(tag: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "ame-filer-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("scratch dir");
        path
    }

    fn fixture_dir() -> PathBuf {
        let dir = scratch("fixture");
        std::fs::write(dir.join("alpha.rs"), b"fn main() {}").unwrap();
        std::fs::write(dir.join("beta.png"), b"not really a png").unwrap();
        std::fs::write(dir.join(".secret"), b"hidden").unwrap();
        std::fs::create_dir(dir.join("z_folder")).unwrap();
        dir
    }

    #[test]
    fn read_dir_builds_entries_with_metadata_and_hidden_flag() {
        let dir = fixture_dir();
        let entries = sources::read_entries(&dir);
        assert_eq!(entries.len(), 4);
        let alpha = entries
            .iter()
            .find(|entry| entry.name == "alpha.rs")
            .unwrap();
        assert_eq!(alpha.kind, FileKind::Code);
        assert_eq!(alpha.size_bytes, 12);
        assert!(alpha.modified_ms > 0);
        assert!(!alpha.is_hidden);
        assert_eq!(alpha.path, dir.join("alpha.rs"));
        let beta = entries
            .iter()
            .find(|entry| entry.name == "beta.png")
            .unwrap();
        assert_eq!(beta.kind, FileKind::Image);
        assert!(
            entries
                .iter()
                .find(|e| e.name == ".secret")
                .unwrap()
                .is_hidden
        );
        assert_eq!(
            entries.iter().find(|e| e.name == "z_folder").unwrap().kind,
            FileKind::Directory
        );
        assert!(sources::read_entries(&dir.join("missing")).is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn filter_and_sort_pipeline_directories_first_and_hidden_gate() {
        let dir = fixture_dir();
        let entries = sources::read_entries(&dir);
        let query = FilerQuery::new(String::new());
        let sorted = filter_and_sort(&entries, &query, SortMode::default());
        assert_eq!(sorted[0].name, "z_folder");
        assert_eq!(sorted[1].name, "alpha.rs");

        let hidden = FilerQuery {
            text: String::new(),
            show_hidden: true,
            kind_filter: None,
        };
        assert_eq!(
            filter_and_sort(&entries, &hidden, SortMode::default()).len(),
            4
        );

        let fuzzy = FilerQuery::new("ba".to_owned());
        let matches = filter_and_sort(&entries, &fuzzy, SortMode::default());
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, "beta.png");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn selection_click_toggle_and_shift_range_are_path_keyed() {
        let paths: Vec<PathBuf> = ["a", "b", "c", "d"].iter().map(PathBuf::from).collect();
        let entries: Vec<FileEntry> = paths
            .iter()
            .map(|path| FileEntry::new(path.to_string_lossy(), path.clone()))
            .collect();
        let mut selection = FilerSelection::new();
        selection.select(&paths[1]);
        assert_eq!(selection.selected_count(), 1);
        assert!(selection.is_selected(&paths[1]));
        selection.toggle(&paths[3]);
        assert_eq!(selection.selected_count(), 2);
        selection.toggle(&paths[3]);
        assert_eq!(selection.selected_count(), 1);
        // A fresh plain click re-anchors the range at index 1.
        selection.select(&paths[1]);
        selection.select_range(&entries, 3);
        assert_eq!(selection.selected_count(), 3);
        assert!(selection.is_selected(&paths[3]));
        selection.clear();
        assert_eq!(selection.selected_count(), 0);
    }

    #[test]
    fn shift_range_keeps_the_original_anchor_across_repeat_clicks() {
        let paths: Vec<PathBuf> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let entries: Vec<FileEntry> = paths
            .iter()
            .map(|path| FileEntry::new(path.to_string_lossy(), path.clone()))
            .collect();
        let mut selection = FilerSelection::new();
        selection.select(&paths[1]); // anchor = b
        selection.select_range(&entries, 3); // b..d
        assert_eq!(selection.selected_count(), 3);
        selection.select_range(&entries, 4); // b..e, anchor must stay b
        assert_eq!(selection.selected_count(), 4);
        assert!(selection.is_selected(&paths[1]));
        assert!(selection.is_selected(&paths[4]));
    }

    #[test]
    fn history_back_forward_and_branch_truncation() {
        let mut history = FilerHistory::new("/home");
        history.visit("/home/projects");
        history.visit("/home/projects/ame");
        assert_eq!(history.back_len(), 2);
        assert!(history.back());
        assert_eq!(history.current(), PathBuf::from("/home/projects"));
        assert!(history.forward());
        assert_eq!(history.current(), PathBuf::from("/home/projects/ame"));
        assert!(history.back());
        history.visit("/tmp");
        assert_eq!(history.current(), PathBuf::from("/tmp"));
        assert!(!history.can_forward());
        assert_eq!(history.back_len(), 2);
    }

    #[test]
    fn breadcrumb_segments_display_and_pop_to() {
        let crumb = Breadcrumb::from_path(std::path::Path::new("/Users/dev/Desktop"));
        assert_eq!(crumb.root_label, "/");
        assert_eq!(crumb.segments, ["Users", "dev", "Desktop"]);
        assert_eq!(crumb.display(), "/ › Users › dev › Desktop");
        let mut shorter = crumb.clone();
        shorter.pop_to(2);
        assert_eq!(shorter.display(), "/ › Users › dev");
        assert_eq!(
            Breadcrumb::from_path(std::path::Path::new("/")).display(),
            "/"
        );
    }

    #[test]
    fn state_json_exposes_all_e2e_fields() {
        let context = StateContext::default();
        let app = create_app(&context);
        app.ctl.query.set("ame".to_owned());
        app.ctl.focused.set(2);
        app.ctl.show_hidden.set(true);
        app.ctl.last_open.set(Some("/tmp/report.pdf".to_owned()));
        app.ctl.selection.set({
            let mut selection = FilerSelection::new();
            selection.select("/tmp/report.pdf");
            selection
        });
        let json = app.state_json("filer").expect("filer binding");
        for key in [
            "cwd",
            "result_count",
            "selected_index",
            "selected_count",
            "sort_column",
            "query",
            "show_hidden",
            "last_open",
            "backend",
            "thumbnail_count",
        ] {
            assert!(json.get(key).is_some(), "missing E2E field {key}");
        }
        assert_eq!(json["query"], "ame");
        assert_eq!(json["selected_index"], 2);
        assert_eq!(json["selected_count"], 1);
        assert_eq!(json["show_hidden"], true);
        assert_eq!(json["last_open"], "/tmp/report.pdf");
        assert!(matches!(json["backend"].as_str(), Some("live" | "dry-run")));
        assert!(app.state_json("other").is_none());
    }

    #[test]
    fn view_builds_with_rows_preview_and_no_backdrop_blur() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        let dir = scratch("view");
        std::fs::write(dir.join("visible.txt"), b"hello").unwrap();
        app.ctl.history.set(FilerHistory::new(dir.clone()));
        app.ctl.refresh_entries();
        let tree = app.view().build().expect("view builds").tree;
        let serialized = serde_json::to_string(&tree).unwrap();
        assert!(serialized.contains("visible.txt"));
        assert!(serialized.contains("Ame Filer"));
        assert!(serialized.contains("Preview"));
        assert!(!serialized.contains("backdrop_blur"));
        assert!(!serialized.contains("BackdropBlur"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn theme_tokens_are_readable_and_visual_gate_passes() {
        let tokens = KAGARI_DARK.resolve();
        assert!(tokens.is_valid(), "resolved theme must be readable");
        assert!((tokens.panel_radius - 14.0).abs() < 0.01);
        assert!(ame_ui::visual_gate::shipped_design_passes());
    }

    #[test]
    fn preview_revision_asset_is_preseeded_at_preview_size() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        let dir = scratch("preview-asset");
        std::fs::write(dir.join("a.txt"), b"hello").unwrap();
        std::fs::create_dir(dir.join("z_folder")).unwrap();
        app.ctl.history.set(FilerHistory::new(dir.clone()));
        app.ctl.refresh_entries();

        // The preview node asks for exactly this key (id = thumb_key(path, 1),
        // revision = 1); it must be present with full-size, non-empty bytes.
        let snap = app.snapshot();
        let preview = snap.preview.expect("preview for the focused row");
        let id = preview.thumb.expect("preview thumb id");
        let key = AssetKey::new(id.clone(), 1).expect("valid preview key");
        let store = app.ctl.assets.get();
        let data = store
            .get(&key)
            .and_then(|entry| entry.as_ref().ok())
            .expect("rev-1 asset");
        assert!(
            data.bytes.len() > 100,
            "preview SVG/PNG must carry real art"
        );
        let markup = String::from_utf8_lossy(&data.bytes);
        assert!(
            markup.contains(&format!("width='{}'", PREVIEW_SPEC.max_px))
                && markup.contains(&format!("height='{}'", PREVIEW_SPEC.max_px)),
            "preview art must be generated at preview size, not a 96px copy: {markup:.120}"
        );
        assert!(matches!(data.mime, AssetMime::Svg | AssetMime::Png));
        // Every visible entry gets its own full-size preview asset.
        for entry in app.ctl.entries.get() {
            let key = AssetKey::new(thumb_key(&entry.path, 1), 1).unwrap();
            assert!(
                store.get(&key).is_some(),
                "missing preview asset for {}",
                entry.name
            );
        }
        // The rendered tree actually contains the AssetImage node at 232x168.
        let tree = app.view().build().expect("view builds").tree;
        let serialized = serde_json::to_string(&tree).unwrap();
        assert!(
            serialized.contains(&id),
            "preview AssetImage node must reference the preseeded id"
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn thumbnail_store_keys_are_stable_and_counted() {
        let dir = fixture_dir();
        let entries = sources::read_entries(&dir);
        let (store, reverse, count) = build_assets(&entries);
        assert_eq!(count, entries.len());
        assert_eq!(reverse.len(), entries.len() * 2); // row + preview revisions
        let key = thumb_key(&entries[0].path, 0);
        assert_eq!(key, thumb_key(&entries[0].path, 0));
        assert!(store.get(&AssetKey::new(key, 0).unwrap()).is_some());
        std::fs::remove_dir_all(dir).ok();
    }
}
