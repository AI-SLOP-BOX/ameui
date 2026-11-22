//! Ame UI's platform and rendering foundation.

pub mod app;
pub mod asset;
pub(crate) mod async_guard;
pub mod backup;
pub mod canvas;
// REQ-500 centralized default safety caps for untrusted input (paste length,
// ForEach expansion, SVG raster dimensions). Pure helpers + pinned defaults.
pub mod cap_policy;
pub mod clipboard;
// REQ-361 algorithm slice lives under src/core/color.rs; registered here so
// only lib.rs needs touching for module wiring (GPU call sites come later).
#[path = "core/color.rs"]
pub(crate) mod color;
// REQ-447 pure OKLCH palette harmony + scrollbar fade policy live under
// src/core/oklch.rs; exposed publicly so hosts can call `harmonize`/`contrast_ratio`
// (theme and ScrollView paint wiring is still pending).
pub mod command;
pub mod core;
pub mod docking;
// REQ-385: DOM event mapping is consumed by the wasm browser runner; on native
// targets only its unit tests exercise it, so silence dead_code there.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[path = "dom_event_map.rs"]
pub(crate) mod dom_event_map;
pub(crate) mod drag_machine;
pub mod event;
pub(crate) mod exit_retention_machine;
pub mod font;
pub mod form;
// REQ-514 declarative input validation: pure rule engine + linked error text.
// Runtime submit-guard API lives in `lang::ame_runtime::form_guard`; `.ame`
// source-level `validate:` declarations are still pending (see module docs).
pub mod form_validation;
pub mod haptics;
pub(crate) mod hover_machine;
pub mod icons;
pub mod image;
pub(crate) mod ime_composition_machine;
pub(crate) mod interaction_fsm;
pub mod lang;
pub mod layout;
pub mod lazy_list;
pub mod motion;
pub mod navigation;
pub mod notification;
#[path = "core/oklch.rs"]
pub mod oklch;
// REQ-509 declarative state persistence: pure key/value store trait, in-memory
// mock store, safe corrupt->default restore policy and `persist(...)` DSL parse.
pub mod persist;
pub mod platform;
pub(crate) mod press_machine;
pub mod rich_text_html;
pub mod search;
pub mod selection;
pub(crate) mod selection_machine;
// REQ-468 pure structured semantic-tree exporter; registered here so only
// lib.rs needs touching for module wiring (host `semantic_tree()` API / CLI
// option wiring is pending; tests consume the pure exporter today).
pub mod semantic_export;
// REQ-461 two-stroke shortcut sequence matcher; registered here so only lib.rs
// needs touching for module wiring (key-dispatch / event_dispatch wiring and
// focus-scope gating pending; tests consume the pure matcher today).
pub(crate) mod shortcut_sequence;
pub mod state;
pub mod svg;
pub mod table_reorder;
pub mod task;
pub mod testing;
pub(crate) mod text_measure_gate;
pub mod theme;
// REQ-526 pure visible-range thumbnail cancellation decision helper. Applying
// it to real decode jobs is pending (AssetDecodePool has no cancel API).
pub(crate) mod thumbnail_scope;
// REQ-526 pure type-ahead buffer + first-prefix-match helper; wired into
// selection keyboard dispatch by `widgets::focus::type_ahead`.
pub(crate) mod type_ahead;
// Crate-private atomic file replacement shared by state persistence.
pub(crate) mod atomic_file;
pub mod undo;
// REQ-462 drag/scrub undo coalescing policy slice; registered here so only
// lib.rs needs touching for module wiring (undo-runtime/Slider wiring pending).
pub(crate) mod undo_coalesce;
pub mod view;
#[cfg(target_arch = "wasm32")]
#[path = "wasm_runner.rs"]
pub mod wasm_runner;
#[path = "web_host_test.rs"]
#[cfg(test)]
mod web_host_test;
// REQ-427 check-time diagnostic slice: pure WGSL source validation for `.ame`
// shader declarations. Registered here so only lib.rs needs touching for module
// wiring (DSL declaration / `amec check` diagnostic wiring pending; the pure
// validator is consumed by the tests today).
pub mod wgsl_check;
pub mod widgets;

pub use app::{
    AppEventSender, CacheMetrics, CanvasBounds, CanvasCaret, CanvasContext, CanvasGestureEvent,
    CanvasGestureKind, CanvasImeEvent, CanvasItemRole, CanvasKeyEvent, CanvasPointerEvent,
    CanvasPointerKind, CanvasPointerPhase, CanvasPointerSample, CanvasScrollEvent,
    CanvasTextVAlign, CanvasTexture, FrameMetrics, NativeMenu, NativeMenuItem, SystemTrayConfig,
    TrayMenuItem, WindowPlacement, WindowRuntimeConfig,
};
pub use clipboard::{Clipboard, ClipboardImage};
pub use event::{KeyModifiers, Shortcut, StylusPointerPhase};
pub use font::{FontFaceSpec, FontProfile, FontRegistrationError, FontRegistry, FontScript};
pub use platform::{
    FileDialogFilter, MessageDialogButtons, MessageDialogLevel, NativeFileDialog,
    NativeMessageDialog,
};
pub use theme::Theme;
pub use view::{
    AnimationSpec, AppHeroLauncher, Breadcrumb, BreadcrumbItem, Easing, HeroAction, HeroLink,
    MenuBar, MenuBarItem, MenuBarMenu, OpacityView, TableColumn, TextContrast, TextOverflow,
    TextRole, TextWeight, TreeNode, TreeView, View,
};
/// Cursor types for `App::canvas_cursor`, re-exported so hosts do not need a
/// direct winit dependency just to name a cursor.
pub use winit::window::CursorIcon;
