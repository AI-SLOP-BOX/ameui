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
#[path = "filer/tests.rs"]
mod tests;
