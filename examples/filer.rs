#![allow(clippy::items_after_test_module)]

//! Ame Filer — the flagship native file manager built only with AmeUI.
//!
//! The decision layer comes from `ame_ui::filer_model`, thumbnails from
//! `ame_ui::filer_thumbnails`, widgets from `ame_ui::view`. This file owns the
//! host boundary (std::fs), the controllers and the `App` implementation.
//! No OS process is spawned unless `AME_FILER_LIVE=1` is set.

#[path = "filer/actions.rs"]
mod actions;
#[path = "filer/sources.rs"]
mod sources;
#[path = "filer/ui.rs"]
mod ui;

use actions::{Clipboard, PendingOp};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use ame_ui::{
    app::{App, State, StateContext, WindowConfig, WindowPlacement},
    asset::{AssetData, AssetKey, AssetMime, AssetStore},
    design_theme::{DesignDensity, DesignTheme, ResolvedTheme, Rgba},
    event::{AmeEvent, KeyModifiers},
    filer_model::{
        Breadcrumb, FileEntry, FileKind, FilerHistory, FilerQuery, FilerSelection, SortColumn,
        SortMode, filter_and_sort, format_size, sort_entries,
    },
    filer_thumbnails::{
        ThumbSpec, fill_thumb_store_with_kinds, svg_placeholder, thumb_key, thumbnail_for_image,
    },
    theme::Theme,
    view::View,
};

use ui::{Crumb, FilerUi, PreviewView, RowView};

/// Black + restrained teal, 14px resolved panel radius, 4px grid density.
const KAGARI_DARK: DesignTheme = DesignTheme {
    name: "kagari_dark",
    panel: Rgba::new(0.050, 0.052, 0.058, 1.0),
    border: Rgba::new(0.17, 0.18, 0.20, 1.0),
    border_width: 1.0,
    selection: Rgba::new(0.12, 0.21, 0.23, 1.0),
    accent: Rgba::new(0.36, 0.72, 0.70, 1.0),
    accent_text: Rgba::new(0.02, 0.05, 0.05, 1.0),
    text: Rgba::new(0.94, 0.95, 0.96, 1.0),
    muted_text: Rgba::new(0.61, 0.64, 0.66, 1.0),
    // Compact density multiplies radii by 0.82; invert so the token is 14px.
    panel_radius: 14.0 / DesignDensity::Compact.scale(),
    pill_radius: 8.0 / DesignDensity::Compact.scale(),
    shadow_blur: 24.0,
    shadow_opacity: 0.35,
    glass_blur: 0.0,
    density: DesignDensity::Compact,
};

const THUMB_SPEC: ThumbSpec = ThumbSpec {
    max_px: 96,
    quality: 80,
};
const PREVIEW_SPEC: ThumbSpec = ThumbSpec {
    max_px: 256,
    quality: 85,
};

/// Cloneable handles shared with view callbacks. Every mutation routes through
/// a `State<T>` so Ame invalidates exactly the affected view subtree.
#[derive(Clone)]
pub struct FilerControllers {
    pub query: State<String>,
    pub history: State<FilerHistory>,
    pub entries: State<Vec<FileEntry>>,
    pub selection: State<FilerSelection>,
    pub focused: State<usize>,
    pub sort: State<SortMode>,
    pub show_hidden: State<bool>,
    pub last_open: State<Option<String>>,
    pub assets: State<AssetStore>,
    pub thumb_count: State<usize>,
    pub thumb_paths: State<HashMap<String, PathBuf>>,
    pub modifiers: State<KeyModifiers>,
    pub last_action: State<String>,
    pub pending_op: State<PendingOp>,
    pub action_buf: State<String>,
    pub clipboard: State<Option<Clipboard>>,
    live: bool,
}

/// Result of generating thumbnails for one directory: the store, the reverse
/// map from stable asset id back to path, and the number of inserted assets.
/// Row thumbnails and the preview share the renderer's four-job decode pool.
/// When a large directory queues dozens of row decodes, the preview's rev-1
/// leaf is starved and stays a flat placeholder forever. Only a small prefix
/// of rows gets a decoded asset; every other row uses the always-painting text
/// glyph fallback. Preview art is seeded for every entry, so selecting any row
/// has full-size bytes available without waiting for a decode slot.
const ROW_THUMB_BUDGET: usize = 8;

fn build_assets(entries: &[FileEntry]) -> (AssetStore, HashMap<String, PathBuf>, usize) {
    let all: Vec<&FileEntry> = entries.iter().take(sources::MAX_THUMBNAILS).collect();
    let mut store = AssetStore::default();
    let mut reverse = HashMap::new();

    // Preview revision (rev 1) — generated at PREVIEW size, not a copy of the
    // 96px row asset. The preview node asks for exactly `thumb_key(path, 1)`
    // at revision 1, so this key must always exist with real, full-size art.
    for entry in &all {
        let data = thumbnail_for_image(&entry.path, &PREVIEW_SPEC)
            .and_then(|bytes| AssetData::new(AssetMime::Png, bytes).ok())
            .or_else(|| {
                AssetData::new(
                    AssetMime::Svg,
                    svg_placeholder(entry.kind, PREVIEW_SPEC.max_px),
                )
                .ok()
            });
        let Some(data) = data else { continue };
        let Ok(key) = AssetKey::new(thumb_key(&entry.path, 1), 1) else {
            continue;
        };
        store.insert(key, Ok(data));
        reverse.insert(thumb_key(&entry.path, 1), entry.path.clone());
    }

    // Row thumbnails (rev 0) for a bounded prefix. Passing the host's kinds
    // keeps folders on the folder glyph and teal tile instead of the generic
    // extensionless placeholder.
    let row_paths: Vec<PathBuf> = all
        .iter()
        .take(ROW_THUMB_BUDGET)
        .map(|e| e.path.clone())
        .collect();
    let row_kinds: Vec<FileKind> = all.iter().take(ROW_THUMB_BUDGET).map(|e| e.kind).collect();
    let count = fill_thumb_store_with_kinds(&row_paths, &row_kinds, &mut store, &THUMB_SPEC);
    for path in row_paths {
        reverse.insert(thumb_key(&path, 0), path);
    }
    (store, reverse, count)
}

impl FilerControllers {
    fn current_dir(&self) -> PathBuf {
        self.history.get().current().to_path_buf()
    }

    /// Re-read the current directory, re-sort and refresh thumbnails. All I/O
    /// errors are absorbed by `sources::read_entries`.
    fn refresh_entries(&self) {
        let dir = self.current_dir();
        let mut entries = sources::read_entries(&dir);
        sort_entries(&mut entries, self.sort.get());
        let live_paths: HashSet<PathBuf> = entries.iter().map(|entry| entry.path.clone()).collect();
        let mut selection = self.selection.get();
        selection.selected.retain(|path| live_paths.contains(path));
        self.selection.set(selection);
        self.entries.set(entries.clone());
        if self.focused.get() >= entries.len() {
            self.focused.set(entries.len().saturating_sub(1));
        }
        let (store, reverse, count) = build_assets(&entries);
        self.assets.set(store);
        self.thumb_paths.set(reverse);
        self.thumb_count.set(count);
    }

    fn reset_and_refresh(&self) {
        self.selection.set(FilerSelection::new());
        self.focused.set(0);
        self.refresh_entries();
    }

    pub fn navigate(&self, path: PathBuf) {
        if !path.is_dir() {
            return;
        }
        self.history.update(|history| history.visit(path));
        self.reset_and_refresh();
    }

    pub fn go_back(&self) {
        let moved = self
            .history
            .update(|history| history.can_back() && history.back());
        if moved {
            self.reset_and_refresh();
        }
    }

    pub fn go_forward(&self) {
        let moved = self
            .history
            .update(|history| history.can_forward() && history.forward());
        if moved {
            self.reset_and_refresh();
        }
    }

    pub fn toggle_hidden(&self) {
        self.show_hidden.update(|value| *value = !*value);
    }

    pub fn set_sort_column(&self, column: SortColumn) {
        self.sort.update(|mode| {
            if mode.column == column {
                mode.ascending = !mode.ascending;
            } else {
                *mode = SortMode::new(column, true, true);
            }
        });
    }

    /// Borrowed-but-owned display slice: query gates then stable sort.
    fn visible(&self) -> Vec<FileEntry> {
        let entries = self.entries.get();
        let query = FilerQuery {
            text: self.query.get(),
            show_hidden: self.show_hidden.get(),
            kind_filter: None,
        };
        filter_and_sort(&entries, &query, self.sort.get())
            .into_iter()
            .cloned()
            .collect()
    }

    /// Modifier-aware row click. The modifier mask is the last one observed on
    /// a key event (Ame's `PressEvent` intentionally carries only x/y).
    pub fn select_index(&self, index: usize) {
        let visible = self.visible();
        let Some(entry) = visible.get(index) else {
            return;
        };
        let modifiers = self.modifiers.get();
        let mut selection = self.selection.get();
        if modifiers.shift {
            selection.select_range(&visible, index);
        } else if modifiers.control || modifiers.super_key {
            selection.toggle(&entry.path);
        } else {
            selection.select(&entry.path);
        }
        self.selection.set(selection);
        self.focused.set(index);
    }

    pub fn move_focus(&self, delta: isize, extend: bool) {
        let visible = self.visible();
        if visible.is_empty() {
            return;
        }
        let current = self.focused.get() as isize;
        let last = visible.len() as isize - 1;
        let next = (current + delta).clamp(0, last) as usize;
        let mut selection = self.selection.get();
        if extend {
            selection.select_range(&visible, next);
        } else {
            selection.select(&visible[next].path);
        }
        self.selection.set(selection);
        self.focused.set(next);
    }

    pub fn activate_focused(&self) {
        let visible = self.visible();
        let Some(entry) = visible.get(self.focused.get()) else {
            return;
        };
        if entry.is_dir() {
            self.navigate(entry.path.clone());
            return;
        }
        self.last_open
            .set(Some(entry.path.to_string_lossy().into_owned()));
        if self.live {
            let _ = sources::open_live(&entry.path);
        }
    }

    pub fn ensure_asset(&self, asset_id: &str, revision: u64) {
        let Some(path) = self.thumb_paths.with(|map| map.get(asset_id).cloned()) else {
            return;
        };
        let data = thumbnail_for_image(&path, &PREVIEW_SPEC)
            .and_then(|bytes| AssetData::new(AssetMime::Png, bytes).ok())
            .or_else(|| {
                let kind = self
                    .entries
                    .with(|entries| {
                        entries
                            .iter()
                            .find(|entry| entry.path == path)
                            .map(|e| e.kind)
                    })
                    .unwrap_or_else(|| FileKind::from_path(&path));
                AssetData::new(AssetMime::Svg, svg_placeholder(kind, PREVIEW_SPEC.max_px)).ok()
            });
        let (Some(data), Ok(key)) = (data, AssetKey::new(asset_id, revision)) else {
            return;
        };
        self.assets.update(|store| store.insert(key, Ok(data)));
    }

    fn thumb_for(&self, entry: &FileEntry, revision: u64) -> Option<String> {
        let key = thumb_key(&entry.path, revision);
        self.thumb_paths
            .with(|map| map.contains_key(&key))
            .then_some(key)
    }
}

/// The native application.
pub struct FilerApp {
    ctl: FilerControllers,
    tokens: ResolvedTheme,
}

fn create_app(context: &StateContext) -> FilerApp {
    let dir = actions::start_dir();
    let mut entries = sources::read_entries(&dir);
    sort_entries(&mut entries, SortMode::default());
    let (assets, thumb_paths, thumbnail_count) = build_assets(&entries);
    let ctl = FilerControllers {
        query: context.state(String::new()),
        history: context.state(FilerHistory::new(dir)),
        entries: context.state(entries),
        selection: context.state(FilerSelection::new()),
        focused: context.state(0usize),
        sort: context.state(SortMode::default()),
        show_hidden: context.state(false),
        last_open: context.state(None),
        assets: context.state(assets),
        thumb_count: context.state(thumbnail_count),
        thumb_paths: context.state(thumb_paths),
        modifiers: context.state(KeyModifiers::default()),
        last_action: context.state(String::new()),
        pending_op: context.state(PendingOp::None),
        action_buf: context.state(String::new()),
        clipboard: context.state(None),
        live: sources::live_backend(),
    };
    FilerApp {
        ctl,
        tokens: KAGARI_DARK.resolve(),
    }
}

impl FilerApp {
    fn snapshot(&self) -> FilerUi {
        let cwd = self.ctl.current_dir();
        let visible = self.ctl.visible();
        let selection = self.ctl.selection.get();
        let focused = self.ctl.focused.get();
        let rows: Vec<RowView> = visible
            .iter()
            .enumerate()
            .map(|(index, entry)| RowView {
                index,
                name: entry.name.clone(),
                path: entry.path.clone(),
                kind: entry.kind,
                extension: entry.extension_label(),
                size_label: entry.display_size(),
                modified_label: sources::format_modified(entry.modified_ms),
                selected: selection.is_selected(&entry.path),
                focused: index == focused,
                thumb: self.ctl.thumb_for(entry, 0),
            })
            .collect();
        let chosen = visible
            .iter()
            .find(|entry| selection.is_selected(&entry.path))
            .or_else(|| visible.get(focused));
        let preview = chosen.map(|entry| PreviewView {
            name: entry.name.clone(),
            kind: entry.kind,
            size_label: if entry.is_dir() {
                "folder".to_owned()
            } else {
                format_size(entry.size_bytes)
            },
            modified_label: sources::format_modified(entry.modified_ms),
            path: entry.path.to_string_lossy().into_owned(),
            thumb: self.ctl.thumb_for(entry, 1),
        });

        let crumb = Breadcrumb::from_path(&cwd);
        let mut root = PathBuf::from(&crumb.root_label);
        if root.as_os_str().is_empty() {
            root = PathBuf::from(".");
        }
        let mut crumbs = vec![Crumb {
            label: crumb.root_label.clone(),
            path: root.clone(),
        }];
        let mut cursor = root;
        for segment in &crumb.segments {
            cursor = cursor.join(segment);
            crumbs.push(Crumb {
                label: segment.clone(),
                path: cursor.clone(),
            });
        }

        FilerUi {
            crumbs,
            rows,
            preview,
            result_count: visible.len(),
            selected_count: selection.selected_count(),
            sort: self.ctl.sort.get(),
            query: self.ctl.query.get(),
            show_hidden: self.ctl.show_hidden.get(),
            can_back: self.ctl.history.with(|history| history.can_back()),
            can_forward: self.ctl.history.with(|history| history.can_forward()),
            last_open: self.ctl.last_open.get(),
            live: self.ctl.live,
            last_action: self.ctl.last_action.get(),
            pending_op: self.ctl.pending_op.get().as_str(),
        }
    }
}

impl App for FilerApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame Filer".to_owned(),
            width: 1120.0,
            height: 720.0,
            min_width: 760.0,
            min_height: 520.0,
            titlebar_hidden: true,
            csd: true,
            csd_corner_radius: 14.0,
            csd_shadow: true,
            placement: WindowPlacement::Center,
            ..WindowConfig::default()
        }
    }

    fn full_bleed_layout(&self) -> bool {
        true
    }

    fn theme(&self) -> Theme {
        self.tokens.to_ame_theme()
    }

    fn asset_store(&self) -> AssetStore {
        self.ctl.assets.get()
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if actions::intercept(&self.ctl, event) {
            return;
        }
        match event {
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                self.ctl.modifiers.set(*modifiers);
                match key.as_str() {
                    "Named(ArrowDown)" => self.ctl.move_focus(1, modifiers.shift),
                    "Named(ArrowUp)" => self.ctl.move_focus(-1, modifiers.shift),
                    "Named(ArrowLeft)" if modifiers.alt => self.ctl.go_back(),
                    "Named(ArrowRight)" if modifiers.alt => self.ctl.go_forward(),
                    "Named(Enter)" => self.ctl.activate_focused(),
                    "Named(Backspace)" => self.ctl.go_back(),
                    "Named(Escape)" => {
                        self.ctl.query.set(String::new());
                        self.ctl.selection.set(FilerSelection::new());
                    }
                    // Focus-free typing: printable keys arrive as either a raw
                    // single-character Key (ctrl/alt chord-free) or TextInput.
                    // The widget dispatcher consumes TextInput when no field
                    // has focus, so read printable Key chars directly here.
                    other
                        if other.chars().count() == 1
                            && !modifiers.control
                            && !modifiers.super_key
                            && !modifiers.alt =>
                    {
                        if let Some(ch) = other.chars().next().filter(|ch| !ch.is_control()) {
                            let mut query = self.ctl.query.get();
                            query.push(ch);
                            self.ctl.query.set(query);
                            self.ctl.selection.set(FilerSelection::new());
                        }
                    }
                    _ => {}
                }
            }
            AmeEvent::TextInput(text) | AmeEvent::ImeCommit(text) => {
                let mut query = self.ctl.query.get();
                query.push_str(text);
                self.ctl.query.set(query);
                self.ctl.selection.set(FilerSelection::new());
            }
            AmeEvent::ActionInvoked {
                action_id,
                value: Some(ame_ui::event::ActionValue::Text(text)),
                ..
            } if action_id == "filer.search.changed" => {
                self.ctl.query.set(text.clone());
            }
            AmeEvent::Key { modifiers, .. } => self.ctl.modifiers.set(*modifiers),
            AmeEvent::AssetRequested { asset_id, revision } => {
                self.ctl.ensure_asset(asset_id, *revision)
            }
            _ => {}
        }
    }

    /// The optional OS-global hotkey acts as a quick "show hidden" toggle.
    fn on_global_hotkey(&mut self, _chord_id: u32) {
        self.ctl.toggle_hidden();
    }

    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        if name != "filer" {
            return None;
        }
        Some(serde_json::json!({
            "cwd": self.ctl.current_dir().to_string_lossy(),
            "result_count": self.ctl.visible().len(),
            "selected_index": self.ctl.focused.get(),
            "selected_count": self.ctl.selection.get().selected_count(),
            "sort_column": format!("{:?}", self.ctl.sort.get().column),
            "sort_ascending": self.ctl.sort.get().ascending,
            "directories_first": self.ctl.sort.get().directories_first,
            "query": self.ctl.query.get(),
            "show_hidden": self.ctl.show_hidden.get(),
            "last_open": self.ctl.last_open.get(),
            "last_action": self.ctl.last_action.get(),
            "pending_op": self.ctl.pending_op.get().as_str(),
            "backend": if self.ctl.live { "live" } else { "dry-run" },
            "thumbnail_count": self.ctl.thumb_count.get(),
            "can_back": self.ctl.history.get().can_back(),
            "can_forward": self.ctl.history.get().can_forward(),
            "focused_name": self
                .ctl
                .visible()
                .get(self.ctl.focused.get())
                .map(|entry| entry.name.clone()),
            "selected_paths": self
                .ctl
                .selection
                .get()
                .selected
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
        }))
    }

    fn view(&mut self) -> View {
        let snapshot = self.snapshot();
        ui::build_view(snapshot, self.ctl.clone(), self.tokens)
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run_with(create_app)
}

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
