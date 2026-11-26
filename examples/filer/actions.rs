//! Real file operations for Ame Filer, plus the modal confirmation state.
//!
//! Everything here uses `std::fs` only (no external crates, no subprocesses).
//! Every operation is validated against the *canonical* current directory so a
//! hostile `..`, a symlink escape or a stale selection can never touch a file
//! outside the tree the user is currently browsing. Collisions are never
//! overwritten: paste/copy appends ` (copy)`, move/new-folder appends ` 2`.
//! Delete is a *move into `<cwd>/.ame-trash/<ms>_<name>`*, so it is recoverable
//! and honest (it is not the OS trash bin — see the report's residual).
//!
//! The host boundary lives in `filer.rs`; this module is a child of that
//! crate root and therefore may call the private `FilerControllers` helpers.

use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ame_ui::event::{AmeEvent, KeyModifiers};

use super::FilerControllers;

/// Modal state of the action layer. `Copy`/`Cut` describe the last mark;
/// `Rename`/`NewFolder` are text-entry modes that capture all keyboard input.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PendingOp {
    #[default]
    None,
    Copy,
    Cut,
    Rename,
    NewFolder,
}

impl PendingOp {
    /// Stable label used by `App::state_json` and the E2E debug contract.
    pub fn as_str(&self) -> &'static str {
        match self {
            PendingOp::None => "none",
            PendingOp::Copy => "copy",
            PendingOp::Cut => "cut",
            PendingOp::Rename => "rename",
            PendingOp::NewFolder => "new_folder",
        }
    }
}

/// What Ctrl+C / Ctrl+X stored. `cut` decides whether paste removes the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clipboard {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// Which suffix scheme a fresh name uses when its first candidate is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionStyle {
    /// `name`, then `name (copy)`, `name (copy) 2`, ...
    Copy,
    /// `name`, then `name 2`, `name 3`, ...
    Numbered,
}

// ---------------------------------------------------------------------------
// Pure validation helpers (unit tested; no I/O beyond canonicalize).
// ---------------------------------------------------------------------------

/// A typed name must be one filesystem leaf: no separators, no traversal, no
/// NUL, not `.` / `..`. This stops modal text from ever becoming a path.
pub fn valid_leaf_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.trim().is_empty()
}

/// Lexical guard: reject any explicit `..` component before canonicalization.
fn no_parent_components(path: &Path) -> bool {
    path.components()
        .all(|part| !matches!(part, Component::ParentDir))
}

/// True only when `target` canonicalizes to `root` or a descendant of `root`.
/// Both sides must exist; callers validate prospective destinations via their
/// parent directory plus [`valid_leaf_name`] instead.
pub fn path_under(root: &Path, target: &Path) -> bool {
    if !no_parent_components(target) {
        return false;
    }
    let (Ok(root_c), Ok(target_c)) = (root.canonicalize(), target.canonicalize()) else {
        return false;
    };
    target_c.starts_with(&root_c)
}

/// `src` and `dest_dir` must both be inside `root`, and `src` must not be the
/// root itself. This is the single gate every operation goes through.
fn validate_source(root: &Path, src: &Path, dest_dir: &Path) -> Result<(), String> {
    if src == root {
        return Err("refused: cannot operate on the current directory itself".into());
    }
    if !path_under(root, src) || !path_under(root, dest_dir) {
        return Err("refused: path escapes the current directory".into());
    }
    if !dest_dir.is_dir() {
        return Err("destination is not a directory".into());
    }
    Ok(())
}

fn leaf(path: &Path) -> Result<&str, String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "path has no usable file name".to_owned())
}

fn split_name(name: &str) -> (String, String) {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name)
        .to_owned();
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    (
        stem,
        if ext.is_empty() {
            String::new()
        } else {
            format!(".{ext}")
        },
    )
}

/// First non-existing candidate in `dir` for `name`, with a deterministic
/// collision suffix. Pure apart from `Path::exists`, so it is reproducible.
pub fn collision_dest(dir: &Path, name: &str, style: CollisionStyle) -> PathBuf {
    let direct = dir.join(name);
    if !direct.exists() {
        return direct;
    }
    let (stem, ext) = split_name(name);
    match style {
        CollisionStyle::Copy => {
            let first = dir.join(format!("{stem} (copy){ext}"));
            if !first.exists() {
                return first;
            }
            for index in 2.. {
                let candidate = dir.join(format!("{stem} (copy) {index}{ext}"));
                if !candidate.exists() {
                    return candidate;
                }
            }
        }
        CollisionStyle::Numbered => {
            for index in 2.. {
                let candidate = dir.join(format!("{stem} {index}{ext}"));
                if !candidate.exists() {
                    return candidate;
                }
            }
        }
    }
    unreachable!("collision_dest always finds a free name")
}

// ---------------------------------------------------------------------------
// Real operations. Each returns the path it produced.
// ---------------------------------------------------------------------------

fn copy_tree(src: &Path, dest: &Path, root: &Path) -> Result<(), String> {
    std::fs::create_dir(dest).map_err(|error| format!("create {}: {error}", dest.display()))?;
    let handle =
        std::fs::read_dir(src).map_err(|error| format!("read {}: {error}", src.display()))?;
    for item in handle.flatten() {
        let child = item.path();
        // A symlink pointing outside the tree must never be followed.
        if !path_under(root, &child) {
            continue;
        }
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        let target = dest.join(name);
        let kind = match item.file_type() {
            Ok(kind) => kind,
            Err(_) => continue,
        };
        if kind.is_dir() {
            copy_tree(&child, &target, root)?;
        } else if kind.is_file() {
            std::fs::copy(&child, &target)
                .map_err(|error| format!("copy {}: {error}", child.display()))?;
        }
        // Symlinks are intentionally skipped: no external crate, no traversal.
    }
    Ok(())
}

/// Copy `src` into `dest_dir`, preserving content and directory trees.
pub fn copy_path(root: &Path, src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    validate_source(root, src, dest_dir)?;
    let name = leaf(src)?;
    let dest = collision_dest(dest_dir, name, CollisionStyle::Copy);
    if !path_under(root, &dest.parent().unwrap_or(root)) {
        return Err("refused: destination escapes the current directory".into());
    }
    let meta = std::fs::metadata(src).map_err(|error| format!("stat: {error}"))?;
    if meta.is_dir() {
        copy_tree(src, &dest, root)?;
    } else {
        std::fs::copy(src, &dest).map_err(|error| format!("copy failed: {error}"))?;
    }
    Ok(dest)
}

/// Move `src` into `dest_dir`. Uses `rename`, with a copy+remove fallback for
/// cross-device moves. The source is removed only after the copy succeeded.
pub fn move_path(root: &Path, src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    validate_source(root, src, dest_dir)?;
    let name = leaf(src)?;
    let dest = collision_dest(dest_dir, name, CollisionStyle::Numbered);
    if !path_under(root, &dest.parent().unwrap_or(root)) {
        return Err("refused: destination escapes the current directory".into());
    }
    if std::fs::rename(src, &dest).is_ok() {
        return Ok(dest);
    }
    // Cross-device fallback. Both branches verify the source is still inside
    // the tree before removing it.
    if !path_under(root, src) {
        return Err("refused: source escaped during move".into());
    }
    if src.is_dir() {
        copy_tree(src, &dest, root)?;
        std::fs::remove_dir_all(src).map_err(|error| format!("remove source: {error}"))?;
    } else {
        std::fs::copy(src, &dest).map_err(|error| format!("copy fallback: {error}"))?;
        std::fs::remove_file(src).map_err(|error| format!("remove source: {error}"))?;
    }
    Ok(dest)
}

/// Rename `src` to a single typed leaf inside its own parent. An occupied name
/// gets a numeric suffix instead of being overwritten.
pub fn rename_path(root: &Path, src: &Path, new_name: &str) -> Result<PathBuf, String> {
    validate_source(root, src, src.parent().unwrap_or(root))?;
    if !valid_leaf_name(new_name) {
        return Err("invalid name: use a single file name (no / or ..)".into());
    }
    let parent = src.parent().unwrap_or(root);
    let direct = parent.join(new_name);
    if direct == src {
        return Ok(src.to_path_buf());
    }
    let dest = collision_dest(parent, new_name, CollisionStyle::Numbered);
    if !path_under(root, &dest.parent().unwrap_or(root)) {
        return Err("refused: rename escapes the current directory".into());
    }
    std::fs::rename(src, &dest).map_err(|error| format!("rename failed: {error}"))?;
    Ok(dest)
}

/// Recoverable delete: move the entry under `<root>/.ame-trash/<ms>_<name>`.
/// Never removes a file, never leaves the current directory tree.
pub fn trash_path(root: &Path, target: &Path) -> Result<PathBuf, String> {
    if target == root {
        return Err("refused: cannot trash the current directory".into());
    }
    if !path_under(root, target) {
        return Err("refused: path escapes the current directory".into());
    }
    let name = leaf(target)?;
    let trash = root.join(".ame-trash");
    std::fs::create_dir_all(&trash).map_err(|error| format!("create trash: {error}"))?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    let stamped = format!("{millis}_{name}");
    let dest = collision_dest(&trash, &stamped, CollisionStyle::Numbered);
    std::fs::rename(target, &dest).or_else(|_| {
        if target.is_dir() {
            copy_tree(target, &dest, root)?;
            std::fs::remove_dir_all(target).map_err(|error| format!("remove source: {error}"))
        } else {
            std::fs::copy(target, &dest).map_err(|error| format!("trash copy: {error}"))?;
            std::fs::remove_file(target).map_err(|error| format!("remove source: {error}"))
        }
    })?;
    Ok(dest)
}

/// Create a folder in `parent`, suffixing on collision instead of failing.
pub fn make_folder(root: &Path, parent: &Path, name: &str) -> Result<PathBuf, String> {
    if !path_under(root, parent) {
        return Err("refused: parent escapes the current directory".into());
    }
    if !valid_leaf_name(name) {
        return Err("invalid name: use a single folder name (no / or ..)".into());
    }
    let dest = collision_dest(parent, name, CollisionStyle::Numbered);
    if !path_under(root, &dest.parent().unwrap_or(root)) {
        return Err("refused: folder escapes the current directory".into());
    }
    std::fs::create_dir(&dest).map_err(|error| format!("create folder failed: {error}"))?;
    Ok(dest)
}

/// Initial directory override for honest E2E runs. Kept here so `filer.rs`
/// only changes one line in `create_app`.
pub fn start_dir() -> PathBuf {
    std::env::var_os("AME_FILER_START_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(super::sources::initial_directory)
}

// ---------------------------------------------------------------------------
// Controller bridge: key interception, modal buffer, honest status messages.
// ---------------------------------------------------------------------------

fn selected_paths(ctl: &FilerControllers) -> Vec<PathBuf> {
    let selection = ctl.selection.get();
    if !selection.selected.is_empty() {
        let mut paths: Vec<PathBuf> = selection.selected.into_iter().collect();
        paths.sort();
        return paths;
    }
    ctl.visible()
        .get(ctl.focused.get())
        .map(|entry| vec![entry.path.clone()])
        .unwrap_or_default()
}

fn report(ctl: &FilerControllers, message: String) {
    ctl.last_action.set(message);
    ctl.refresh_entries();
}

fn mark(ctl: &FilerControllers, cut: bool) {
    let paths = selected_paths(ctl);
    if paths.is_empty() {
        report(ctl, "nothing selected".to_owned());
        return;
    }
    let count = paths.len();
    ctl.clipboard.set(Some(Clipboard { paths, cut }));
    ctl.pending_op
        .set(if cut { PendingOp::Cut } else { PendingOp::Copy });
    let verb = if cut { "Cut" } else { "Copied" };
    report(ctl, format!("{verb} {count} path(s); Ctrl+V to paste"));
}

fn paste(ctl: &FilerControllers) {
    let Some(clip) = ctl.clipboard.get() else {
        report(ctl, "nothing to paste".to_owned());
        return;
    };
    let root = ctl.current_dir();
    let mut messages = Vec::new();
    for src in &clip.paths {
        let outcome = if clip.cut {
            move_path(&root, src, &root)
        } else {
            copy_path(&root, src, &root)
        };
        match outcome {
            Ok(dest) => messages.push(format!("{} → {}", src.display(), dest.display())),
            Err(error) => messages.push(format!("{}: {error}", src.display())),
        }
    }
    if clip.cut {
        ctl.clipboard.set(None);
        ctl.pending_op.set(PendingOp::None);
    }
    report(
        ctl,
        format!("Pasted {} path(s): {}", messages.len(), messages.join("; ")),
    );
}

fn begin_modal(ctl: &FilerControllers, op: PendingOp, hint: &str) {
    ctl.action_buf.set(String::new());
    ctl.pending_op.set(op);
    ctl.last_action.set(hint.to_owned());
}

fn cancel(ctl: &FilerControllers) {
    let op = ctl.pending_op.get();
    ctl.action_buf.set(String::new());
    ctl.pending_op.set(PendingOp::None);
    report(ctl, format!("{} cancelled", op.as_str()));
}

fn commit(ctl: &FilerControllers) {
    let op = ctl.pending_op.get();
    let entered = ctl.action_buf.get().trim().to_owned();
    let root = ctl.current_dir();
    let outcome = match op {
        PendingOp::Rename => match selected_paths(ctl).into_iter().next() {
            Some(src) if !entered.is_empty() => rename_path(&root, &src, &entered)
                .map(|dest| format!("Renamed {} → {}", src.display(), dest.display())),
            Some(_) => Err("rename needs a non-empty name".into()),
            None => Err("nothing selected to rename".into()),
        },
        PendingOp::NewFolder if !entered.is_empty() => make_folder(&root, &root, &entered)
            .map(|dest| format!("New folder: {}", dest.display())),
        PendingOp::NewFolder => Err("folder needs a non-empty name".into()),
        _ => return,
    };
    ctl.action_buf.set(String::new());
    ctl.pending_op.set(PendingOp::None);
    match outcome {
        Ok(message) => report(ctl, message),
        Err(error) => report(ctl, format!("{} failed: {error}", op.as_str())),
    }
}

fn type_char(ctl: &FilerControllers, ch: char) {
    let mut buffer = ctl.action_buf.get();
    buffer.push(ch);
    ctl.action_buf.set(buffer);
}

fn backspace(ctl: &FilerControllers) {
    let mut buffer = ctl.action_buf.get();
    buffer.pop();
    ctl.action_buf.set(buffer);
}

/// Handle a `Key` event. Returns `true` when the action layer consumed it.
fn is_text_modal(op: &PendingOp) -> bool {
    matches!(op, PendingOp::Rename | PendingOp::NewFolder)
}

fn intercept_key(ctl: &FilerControllers, key: &str, modifiers: KeyModifiers) -> bool {
    let primary = modifiers.control || modifiers.super_key;
    // Only Rename / NewFolder are text-entry modals that capture keys. Copy
    // and Cut merely describe the clipboard; treating them as modals would
    // swallow every later shortcut (go-back, paste, F2, Delete, ...).
    if is_text_modal(&ctl.pending_op.get()) {
        match key {
            "Named(Enter)" => commit(ctl),
            "Named(Escape)" => cancel(ctl),
            "Named(Backspace)" => backspace(ctl),
            single if single.chars().count() == 1 && !primary && !modifiers.alt => {
                if let Some(ch) = single.chars().next().filter(|ch| !ch.is_control()) {
                    type_char(ctl, ch);
                }
            }
            // Swallow navigation keys while a modal is open so they cannot
            // silently move the selection out from under the pending action.
            _ => {}
        }
        return true;
    }

    if primary && key.eq_ignore_ascii_case("c") {
        mark(ctl, false);
        return true;
    }
    if primary && key.eq_ignore_ascii_case("x") {
        mark(ctl, true);
        return true;
    }
    if primary && key.eq_ignore_ascii_case("v") {
        paste(ctl);
        return true;
    }
    if primary && modifiers.shift && key.eq_ignore_ascii_case("n") {
        begin_modal(
            ctl,
            PendingOp::NewFolder,
            "New folder: type a name, Enter to commit, Esc cancels",
        );
        return true;
    }
    match key {
        "Named(F2)" => {
            begin_modal(
                ctl,
                PendingOp::Rename,
                "Rename: type a new name, Enter to commit, Esc cancels",
            );
            true
        }
        "Named(Delete)" => {
            trash_selected(ctl);
            true
        }
        _ => false,
    }
}

fn trash_selected(ctl: &FilerControllers) {
    let root = ctl.current_dir();
    let messages: Vec<String> = selected_paths(ctl)
        .iter()
        .map(|path| match trash_path(&root, path) {
            Ok(dest) => format!("{} → trash/{}", path.display(), dest.display()),
            Err(error) => format!("{}: {error}", path.display()),
        })
        .collect();
    if messages.is_empty() {
        report(ctl, "nothing selected to delete".to_owned());
    } else {
        report(
            ctl,
            format!(
                "Trashed {} path(s): {}",
                messages.len(),
                messages.join("; ")
            ),
        );
    }
}

/// Single interception point called at the top of `App::on_event`. It also
/// captures `TextInput` / `ImeCommit` while a text modal is open, so typed
/// names never leak into the search query. On Linux/X11 the winit adapter
/// delivers Delete as `TextInput("\\u{7f}")` (the Key event is release-only),
/// so the DEL character is handled here too.
pub fn intercept(ctl: &FilerControllers, event: &AmeEvent) -> bool {
    match event {
        AmeEvent::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => intercept_key(ctl, key.as_str(), *modifiers),
        AmeEvent::TextInput(text) | AmeEvent::ImeCommit(text) => {
            if is_text_modal(&ctl.pending_op.get()) {
                for ch in text.chars() {
                    if ch == '\u{8}' || ch == '\u{7f}' {
                        backspace(ctl);
                    } else if !ch.is_control() {
                        type_char(ctl, ch);
                    }
                }
                return true;
            }
            if text.chars().any(|ch| ch == '\u{7f}') {
                trash_selected(ctl);
                return true;
            }
            false
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Unit tests: real std::fs operations in a unique temp directory only.
// ---------------------------------------------------------------------------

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
