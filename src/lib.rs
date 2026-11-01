//! Ame UI's platform and rendering foundation.

pub mod app;
pub mod asset;
pub mod clipboard;
pub mod core;
pub mod event;
pub mod icons;
pub mod image;
pub mod lang;
pub mod layout;
pub mod platform;
pub mod state;
pub mod svg;
pub mod testing;
pub mod theme;
pub mod view;
pub mod widgets;

pub use app::{
    CacheMetrics, CanvasBounds, CanvasContext, CanvasPointerEvent, CanvasPointerKind,
    CanvasPointerPhase, CanvasTexture, FrameMetrics, NativeMenu, NativeMenuItem, SystemTrayConfig,
    TrayMenuItem,
};
pub use clipboard::{Clipboard, ClipboardImage};
pub use event::{KeyModifiers, Shortcut};
pub use platform::{
    FileDialogFilter, MessageDialogButtons, MessageDialogLevel, NativeFileDialog,
    NativeMessageDialog,
};
pub use theme::Theme;
pub use view::{
    AnimationSpec, Easing, OpacityView, TableColumn, TextContrast, TextRole, TextWeight, View,
};
