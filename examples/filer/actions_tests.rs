use super::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FilerControllers;
    use ame_ui::{
        app::StateContext,
        asset::AssetStore,
        filer_model::{FilerHistory, FilerSelection, SortMode},
    };
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "ame-filer-actions-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("scratch dir");
            Self(path)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).expect("read file")
    }

    #[test]
    fn copy_preserves_content_and_returns_plain_destination() {
        let scratch = Scratch::new("copy");
        let src = scratch.path().join("a.txt");
        let sub = scratch.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(&src, b"alpha content").unwrap();
        let dest = copy_path(scratch.path(), &src, &sub).unwrap();
        assert_eq!(dest, sub.join("a.txt"));
        assert_eq!(read(&dest), "alpha content");
        assert_eq!(read(&src), "alpha content"); // source survives
    }

    #[test]
    fn copy_collision_appends_copy_suffix_deterministically() {
        let scratch = Scratch::new("copy-collision");
        let src = scratch.path().join("b.txt");
        std::fs::write(&src, b"payload").unwrap();
        std::fs::write(scratch.path().join("b (copy).txt"), b"older").unwrap();
        let dest = copy_path(scratch.path(), &src, scratch.path()).unwrap();
        assert_eq!(dest.file_name().unwrap(), "b (copy) 2.txt");
        assert_eq!(read(&dest), "payload");
        assert_eq!(read(&scratch.path().join("b (copy).txt")), "older");
        // Deterministic: same inputs produce the same suffix. The first
        // `(copy)` slot is still occupied by the "older" file, so the next
        // free slot is again `(copy) 2`.
        std::fs::remove_file(&dest).unwrap();
        assert_eq!(
            collision_dest(scratch.path(), "b.txt", CollisionStyle::Copy),
            scratch.path().join("b (copy) 2.txt")
        );
    }

    #[test]
    fn cut_paste_moves_and_removes_the_source() {
        let scratch = Scratch::new("cut");
        let src = scratch.path().join("note.md");
        let sub = scratch.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(&src, b"notes").unwrap();
        let dest = move_path(scratch.path(), &src, &sub).unwrap();
        assert_eq!(dest, sub.join("note.md"));
        assert!(!src.exists(), "cut must remove the original");
        assert_eq!(read(&dest), "notes");
    }

    #[test]
    fn move_collision_appends_numeric_suffix() {
        let scratch = Scratch::new("move-collision");
        let sub = scratch.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        let src = sub.join("b.txt");
        std::fs::write(&src, b"fresh").unwrap();
        std::fs::write(scratch.path().join("b.txt"), b"existing").unwrap();
        let dest = move_path(scratch.path(), &src, scratch.path()).unwrap();
        assert_eq!(dest.file_name().unwrap(), "b 2.txt");
        assert_eq!(read(&dest), "fresh");
        assert_eq!(read(&scratch.path().join("b.txt")), "existing");
        assert!(!src.exists());
    }

    #[test]
    fn rename_updates_the_name_and_keeps_content() {
        let scratch = Scratch::new("rename");
        let src = scratch.path().join("a.txt");
        std::fs::write(&src, b"body").unwrap();
        let dest = rename_path(scratch.path(), &src, "renamed.txt").unwrap();
        assert_eq!(dest, scratch.path().join("renamed.txt"));
        assert!(!src.exists());
        assert_eq!(read(&dest), "body");
        // An occupied name is suffixed, never overwritten.
        std::fs::write(scratch.path().join("taken.txt"), b"old").unwrap();
        let second = rename_path(scratch.path(), &dest, "taken.txt").unwrap();
        assert_eq!(second.file_name().unwrap(), "taken 2.txt");
        assert_eq!(read(&scratch.path().join("taken.txt")), "old");
    }

    #[test]
    fn trash_delete_is_recoverable_under_ame_trash() {
        let scratch = Scratch::new("trash");
        let target = scratch.path().join("draft.txt");
        std::fs::write(&target, b"recover me").unwrap();
        let dest = trash_path(scratch.path(), &target).unwrap();
        assert!(!target.exists());
        assert!(dest.starts_with(scratch.path().join(".ame-trash")));
        assert!(
            dest.file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with("_draft.txt")
        );
        assert_eq!(read(&dest), "recover me");
        // The trash directory itself cannot be trashed.
        assert!(trash_path(scratch.path(), scratch.path()).is_err());
    }

    #[test]
    fn path_escape_is_rejected_for_parent_and_symlink() {
        let scratch = Scratch::new("escape");
        let outside = scratch.path().parent().unwrap();
        let inside = scratch.path().join("inside.txt");
        std::fs::write(&inside, b"x").unwrap();
        assert!(!path_under(scratch.path(), &outside.join("..")));
        assert!(!path_under(
            scratch.path(),
            &scratch.path().join("..").join("outside.txt")
        ));
        // A source outside the root is refused by every operation.
        assert!(copy_path(scratch.path(), &outside.join("nope.txt"), scratch.path()).is_err());
        assert!(move_path(scratch.path(), &scratch.path().join(".."), scratch.path()).is_err());
        assert!(trash_path(scratch.path(), &scratch.path().join("..")).is_err());
    }

    #[test]
    fn new_folder_creates_and_suffixes_on_collision() {
        let scratch = Scratch::new("folder");
        let first = make_folder(scratch.path(), scratch.path(), "reports").unwrap();
        assert_eq!(first, scratch.path().join("reports"));
        assert!(first.is_dir());
        let second = make_folder(scratch.path(), scratch.path(), "reports").unwrap();
        assert_eq!(second.file_name().unwrap(), "reports 2");
        assert!(second.is_dir());
    }

    #[test]
    fn invalid_leaf_names_are_rejected_everywhere() {
        for name in ["", ".", "..", "../escape", "a/b", "a\\b", "  ", "a\0b"] {
            assert!(!valid_leaf_name(name), "should reject {name:?}");
        }
        assert!(valid_leaf_name("renamed.txt"));
        assert!(valid_leaf_name("New Folder"));
        let scratch = Scratch::new("invalid");
        assert!(rename_path(scratch.path(), &scratch.path().join("missing"), "../x").is_err());
        assert!(make_folder(scratch.path(), scratch.path(), "../x").is_err());
    }

    #[test]
    fn copy_tree_preserves_a_directory_recursively() {
        let scratch = Scratch::new("tree");
        let src = scratch.path().join("src");
        let nested = src.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(src.join("top.txt"), b"top").unwrap();
        std::fs::write(nested.join("deep.txt"), b"deep").unwrap();
        let dest = copy_path(scratch.path(), &src, scratch.path()).unwrap();
        assert_eq!(dest, scratch.path().join("src (copy)"));
        assert_eq!(read(&dest.join("top.txt")), "top");
        assert_eq!(read(&dest.join("nested").join("deep.txt")), "deep");
        assert!(
            src.join("top.txt").exists(),
            "copying a tree is non-destructive"
        );
    }

    #[test]
    fn collision_style_preserves_extension_for_extensionless_names() {
        let scratch = Scratch::new("noext");
        std::fs::write(scratch.path().join("Makefile"), b"one").unwrap();
        let dest = collision_dest(scratch.path(), "Makefile", CollisionStyle::Copy);
        assert_eq!(dest.file_name().unwrap(), "Makefile (copy)");
        let numbered = collision_dest(scratch.path(), "Makefile", CollisionStyle::Numbered);
        assert_eq!(numbered.file_name().unwrap(), "Makefile 2");
    }

    fn controller(root: &Path) -> FilerControllers {
        let context = StateContext::default();
        FilerControllers {
            query: context.state(String::new()),
            history: context.state(FilerHistory::new(root.to_path_buf())),
            entries: context.state(Vec::new()),
            selection: context.state(FilerSelection::new()),
            focused: context.state(0usize),
            sort: context.state(SortMode::default()),
            show_hidden: context.state(false),
            last_open: context.state(None),
            assets: context.state(AssetStore::default()),
            thumb_count: context.state(0usize),
            thumb_paths: context.state(HashMap::new()),
            modifiers: context.state(KeyModifiers::default()),
            last_action: context.state(String::new()),
            pending_op: context.state(PendingOp::None),
            action_buf: context.state(String::new()),
            clipboard: context.state(None),
            live: false,
        }
    }

    #[test]
    fn clipboard_mark_does_not_capture_later_shortcuts() {
        let scratch = Scratch::new("intercept");
        let ctl = controller(scratch.path());
        let mut selection = FilerSelection::new();
        selection.select(scratch.path().join("a.txt"));
        ctl.selection.set(selection);
        assert!(intercept_key(&ctl, "c", KeyModifiers::ctrl()));
        assert_eq!(ctl.pending_op.get(), PendingOp::Copy);
        assert!(ctl.clipboard.get().is_some());
        // A clipboard mark is NOT a text modal: host navigation and other
        // shortcuts must still reach filer.rs after Ctrl+C / Ctrl+X.
        assert!(!intercept_key(
            &ctl,
            "Named(ArrowLeft)",
            KeyModifiers::alt()
        ));
        assert!(intercept_key(&ctl, "v", KeyModifiers::ctrl()));
        assert_eq!(
            ctl.pending_op.get(),
            PendingOp::Copy,
            "copy stays available"
        );

        // Rename IS a text modal: F2 is ours to handle and it captures keys
        // until Enter / Escape. ArrowLeft must be swallowed only now.
        assert!(intercept_key(&ctl, "Named(F2)", KeyModifiers::default()));
        assert_eq!(ctl.pending_op.get(), PendingOp::Rename);
        assert!(intercept_key(&ctl, "Named(ArrowLeft)", KeyModifiers::alt()));
        assert!(intercept(&ctl, &AmeEvent::TextInput("x".to_owned())));
        assert_eq!(ctl.action_buf.get(), "x");
    }

    #[test]
    fn pending_op_labels_are_stable_for_the_debug_contract() {
        assert_eq!(PendingOp::None.as_str(), "none");
        assert_eq!(PendingOp::Copy.as_str(), "copy");
        assert_eq!(PendingOp::Cut.as_str(), "cut");
        assert_eq!(PendingOp::Rename.as_str(), "rename");
        assert_eq!(PendingOp::NewFolder.as_str(), "new_folder");
    }
}
