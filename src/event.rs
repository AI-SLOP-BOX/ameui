//! Normalized input and window events exposed to Ame UI applications.

use serde::{Deserialize, Serialize};

#[path = "event/theme.rs"]
mod theme;
pub use theme::theme_changed_to_dark;
mod timeline;
pub(crate) use timeline::{TimelineInput, timeline_action_invoked};

use crate::deep_link::DeepLink;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
    Other(u16),
}

/// Lifecycle notifications forwarded from the native application event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StylusPointerPhase {
    Moved,
    Down,
    Up,
    Cancelled,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
}

impl KeyModifiers {
    /// True when no modifier keys are held.
    pub const fn is_empty(self) -> bool {
        !self.shift && !self.control && !self.alt && !self.super_key
    }

    /// True if the primary accelerator key is held for the current platform
    /// (Cmd/Super on macOS, Ctrl on Windows and Linux).
    pub const fn is_primary(self) -> bool {
        crate::platform::DesktopPlatform::current().is_primary_modifier(self)
    }

    /// Convenience builder with Ctrl (or Cmd on macOS when matching primary).
    pub const fn ctrl() -> Self {
        Self {
            shift: false,
            control: true,
            alt: false,
            super_key: false,
        }
    }

    /// Convenience builder with Shift.
    pub const fn shift() -> Self {
        Self {
            shift: true,
            control: false,
            alt: false,
            super_key: false,
        }
    }

    /// Convenience builder with Alt (Option on macOS).
    pub const fn alt() -> Self {
        Self {
            shift: false,
            control: false,
            alt: true,
            super_key: false,
        }
    }
}

/// Toggle state of keyboard lock keys (#950).
///
/// Kept separate from [`KeyModifiers`] so shortcut matching and existing
/// modifier struct literals remain unchanged.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LockKeyState {
    pub caps_lock: bool,
    pub num_lock: bool,
    pub scroll_lock: bool,
}

impl LockKeyState {
    const CAPS_BIT: u8 = 1 << 0;
    const NUM_BIT: u8 = 1 << 1;
    const SCROLL_BIT: u8 = 1 << 2;

    /// Returns `true` when no lock keys are active.
    pub const fn is_empty(self) -> bool {
        !self.caps_lock && !self.num_lock && !self.scroll_lock
    }

    /// Returns `true` when at least one lock key is active.
    pub const fn any(self) -> bool {
        !self.is_empty()
    }

    /// Packs the lock-key flags into a compact bitmask.
    pub const fn to_bits(self) -> u8 {
        (if self.caps_lock { Self::CAPS_BIT } else { 0 })
            | (if self.num_lock { Self::NUM_BIT } else { 0 })
            | (if self.scroll_lock {
                Self::SCROLL_BIT
            } else {
                0
            })
    }

    /// Unpacks lock-key flags from a compact bitmask produced by [`Self::to_bits`].
    pub const fn from_bits(bits: u8) -> Self {
        Self {
            caps_lock: bits & Self::CAPS_BIT != 0,
            num_lock: bits & Self::NUM_BIT != 0,
            scroll_lock: bits & Self::SCROLL_BIT != 0,
        }
    }

    /// Toggles `caps_lock`.
    pub const fn toggle_caps_lock(&mut self) {
        self.caps_lock = !self.caps_lock;
    }

    /// Toggles `num_lock`.
    pub const fn toggle_num_lock(&mut self) {
        self.num_lock = !self.num_lock;
    }

    /// Toggles `scroll_lock`.
    pub const fn toggle_scroll_lock(&mut self) {
        self.scroll_lock = !self.scroll_lock;
    }
}

static LOCK_KEY_STATE_BITS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Returns the latest recorded keyboard lock-key state (#950).
///
/// Hosts and platform backends update this via [`set_lock_key_state`] when OS
/// modifier/lock events arrive. Password fields and CAD/spreadsheet tools can
/// query it without coupling to platform-specific APIs.
pub fn current_lock_key_state() -> LockKeyState {
    LockKeyState::from_bits(LOCK_KEY_STATE_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Records the current keyboard lock-key state reported by the host or OS (#950).
pub fn set_lock_key_state(state: LockKeyState) {
    LOCK_KEY_STATE_BITS.store(state.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// A parsed keyboard shortcut pattern that matches key names and modifiers.
///
/// Supports strings such as `"Ctrl+S"`, `"Cmd+Shift+P"`, `"Ctrl+Alt+Delete"`, or `"F5"`.
/// `"Cmd"` or `"Command"` matches `super_key` (Cmd on macOS, Windows key on PC).
/// `"Primary"` or `"CtrlOrCmd"` automatically resolves to Cmd on macOS and Ctrl elsewhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub key: String,
    pub modifiers: KeyModifiers,
}

/// Canonical form of a shortcut trigger key.
///
/// Native event keys spell named keys as `"Named(Enter)"` while shortcut
/// patterns are written as `"Enter"`, and character keys can arrive with
/// Shift-applied casing. Shortcut matching and equality both normalize through
/// this helper so the two spellings resolve to the same trigger.
pub(crate) fn normalize_shortcut_key(key: &str) -> String {
    let trimmed = key
        .get(..6)
        .filter(|prefix| prefix.eq_ignore_ascii_case("named("))
        .and_then(|_| key.ends_with(')').then(|| &key[6..key.len() - 1]))
        .unwrap_or(key);
    trimmed.to_ascii_lowercase()
}

impl Shortcut {
    /// Creates a shortcut matching an exact key and modifier mask.
    pub fn new(key: impl Into<String>, modifiers: KeyModifiers) -> Self {
        let raw = key.into();
        Self {
            key: normalize_shortcut_key(&raw),
            modifiers,
        }
    }

    /// Parses a standard shortcut string representation like `"Ctrl+S"`, `"Cmd+Shift+P"`, or `"Escape"`.
    pub fn parse(pattern: &str) -> Result<Self, String> {
        let mut modifiers = KeyModifiers::default();
        let trimmed = pattern.trim();
        let (modifiers_pattern, plus_key) = match trimmed.strip_suffix("++") {
            Some(prefix) => (prefix, true),
            None => (trimmed, trimmed == "+"),
        };
        let mut key = plus_key.then(|| "+".to_owned());

        for part in modifiers_pattern.split('+').map(|s| s.trim()) {
            if part.is_empty() {
                continue;
            }
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.control = true,
                "shift" => modifiers.shift = true,
                "alt" | "option" | "opt" => modifiers.alt = true,
                "cmd" | "command" | "super" | "win" => modifiers.super_key = true,
                "primary" | "ctrlorcmd" | "cmdorctrl" => {
                    let super_only = KeyModifiers {
                        super_key: true,
                        ..KeyModifiers::default()
                    };
                    if crate::platform::DesktopPlatform::current().is_primary_modifier(super_only) {
                        modifiers.super_key = true;
                    } else {
                        modifiers.control = true;
                    }
                }
                k => {
                    if key.is_some() {
                        return Err(format!(
                            "shortcut pattern '{pattern}' contains multiple triggers"
                        ));
                    }
                    key = Some(normalize_shortcut_key(k));
                }
            }
        }

        let key = key.ok_or_else(|| format!("shortcut pattern '{pattern}' contains no key"))?;
        Ok(Self { key, modifiers })
    }

    /// Returns `true` if the given pressed key and active modifiers match this shortcut.
    pub fn matches(&self, event_key: &str, event_modifiers: KeyModifiers) -> bool {
        self.modifiers == event_modifiers
            && normalize_shortcut_key(&self.key) == normalize_shortcut_key(event_key)
    }
}

/// The kind of language-neutral action declared on a shared view node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    ButtonPress,
    CheckboxChange,
    TextChange,
    TextSubmit,
    SliderChange,
    SelectChange,
    CommandSelect,
    FontChange,
    GradientChange,
    CurveChange,
    SplitPaneChange,
    OverlayDismiss,
    ColorChange,
    DateChange,
    StepperChange,
    PaginationChange,
    TimelineScrub,
    /// A keyframe/marker was dragged to a new time.
    TimelineMarkerMove,
}

/// JSON value carried by a named host action. Scalar actions map directly to
/// JSON scalars; drops carry the payload and relative insertion position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ActionValue {
    Text(String),
    Checked(bool),
    Number(f64),
    /// Structured same-window drop data. `payload` remains host-owned; position
    /// describes where the pointer landed relative to the target.
    Drop {
        payload: String,
        position: DropPosition,
    },
    /// Host-applied selection request (REQ-544). The host owns the complete
    /// data set and can therefore apply Shift ranges even when rows are
    /// virtualized. `mode` maps from pointer modifiers (Shift => Extend,
    /// Cmd/Ctrl => Toggle, plain click => Replace) via
    /// [`SelectionMode::for_modifiers`]; `anchor_key` is the range origin.
    Selection {
        group: String,
        key: String,
        mode: SelectionMode,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_key: Option<String>,
    },
    /// Host-applied arrow-key nudge (#3177). `dx`/`dy` already include the
    /// shift multiplier and fine step from the `.nudge(...)` declaration.
    Nudge {
        dx: f64,
        dy: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionMode {
    Replace,
    Toggle,
    Extend,
    /// Clear the whole selection group (empty drag / blank click).
    Clear,
}

impl SelectionMode {
    /// Maps a real pointer/key modifier state to [`ActionValue::Selection`]:
    /// Shift => `Extend` (range from the anchor), Cmd/Ctrl => `Toggle`,
    /// no primary modifier => `Replace` (unchanged single-select default).
    /// Shift wins over Cmd, matching `Widgets::selection_action_for_data`.
    pub const fn for_modifiers(
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Self {
        if modifiers.shift {
            Self::Extend
        } else if platform.is_primary_modifier(modifiers) {
            Self::Toggle
        } else {
            Self::Replace
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DropPosition {
    Before,
    Inside,
    After,
    /// Docks to the left edge of the target region (docking workspaces).
    Left,
    /// Docks to the right edge of the target region (docking workspaces).
    Right,
    /// Docks to the top edge of the target region (docking workspaces).
    Top,
    /// Docks to the bottom edge of the target region (docking workspaces).
    Bottom,
}

/// Version of the JSON Lines host/action protocol, independent of tree schema versions.
pub const HOST_PROTOCOL_VERSION: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardOperation {
    Copy,
    Cut,
    Paste,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum AmeEvent {
    CloseRequested,
    /// System/hardware back navigation request (e.g. Android back gesture/key).
    BackRequested,
    WindowOccluded {
        occluded: bool,
    },
    /// Emitted when the native window becomes mapped/viewable (#106).
    WindowMapped,
    /// Periodic tick emitted when `App::tick_interval()` returns `Some(...)` (#104).
    Tick,
    /// Emitted when repeated surface acquire `Occluded` / `Timeout` outcomes occur (#106).
    SurfaceStalled {
        reason: String,
        count: u32,
    },
    /// Emitted when a Canvas draw/texture operation reports an error (#105).
    CanvasDrawError {
        canvas_id: String,
        error: String,
    },
    /// Typed UI-thread completion from `NativeFileDialog::*_ui` (#110).
    DialogResult {
        id: String,
        outcome: crate::platform::DialogOutcome,
    },
    /// Context menu activation carrying the click position (#115).
    ContextMenuActivated {
        target: crate::view::ViewId,
        action_id: String,
        x: f64,
        y: f64,
    },
    AppResumed,
    AppSuspended,
    /// A task spawned through [`crate::task::TaskManager`] changed status or
    /// produced a result. Hosts route this to the app so bound `.ame` fields
    /// refresh before the next frame.
    TaskUpdated {
        task_id: u64,
    },
    /// Message delivered from background app work on the native event loop.
    AppMessage(String),
    /// An OS-level `ame://...` deep link opened for this app. A host installs
    /// the URL handler / single-instance listener and forwards the raw URL
    /// with `AppEventSender::send_deep_link`; Ame validates it and emits this
    /// event alongside `App::on_deep_link` on the native event loop.
    DeepLink(DeepLink),
    /// A `.ame`-side `toast(...)` call (or a host-side API) proposes a host-
    /// owned toast. Hosts decide presentation; `ToastQueue` is the shared
    /// queue for bounded inbox consumption. `priority` orders the overlay and
    /// drives eviction; missing in older events, defaults to Normal.
    ToastProposed {
        message: String,
        tone: super::notification::ToastTone,
        #[serde(default)]
        priority: super::notification::ToastPriority,
        #[serde(default)]
        retry_action: Option<String>,
        #[serde(default)]
        cancel_action: Option<String>,
    },
    /// Host request to re-dispatch the action bound to a toast's Retry
    /// affordance. Hosts that do not implement Retry may ignore it; the
    /// AmeRuntime default re-invokes the named action.
    NotificationRetry {
        action_id: String,
    },
    /// Host request to re-dispatch the action bound to a toast's Cancel
    /// affordance. Hosts that do not implement Cancel may ignore it; the
    /// AmeRuntime default re-invokes the named action.
    NotificationCancel {
        action_id: String,
    },
    AssetRequested {
        asset_id: String,
        revision: u64,
    },
    Resized {
        width: u32,
        height: u32,
    },
    /// Emitted when a window's DPI / scale factor changes (#128).
    /// `window_key` is `None` for the primary window and `Some(key)` for secondary windows.
    ScaleFactorChanged {
        window_key: Option<String>,
        scale_factor: f64,
    },
    PointerMoved {
        x: f64,
        y: f64,
    },
    PointerDown {
        button: PointerButton,
        x: f64,
        y: f64,
    },
    PointerUp {
        button: PointerButton,
        x: f64,
        y: f64,
    },
    /// Raw relative motion from `DeviceEvent::MouseMotion` while a canvas
    /// holds a locked grab: unclamped, in device units (REQ-543).
    PointerLockDelta {
        delta_x: f64,
        delta_y: f64,
    },
    /// Native stylus input with optional hardware measurements. Coordinates
    /// and samples are in physical window pixels before event normalization.
    StylusPointer {
        phase: StylusPointerPhase,
        pointer_id: u64,
        x: f64,
        y: f64,
        button: Option<PointerButton>,
        pressure: Option<f32>,
        tilt: Option<[f32; 2]>,
        coalesced_samples: Vec<crate::app::CanvasPointerSample>,
    },
    /// Native touch input. The window layer maps the first active touch to
    /// Ame's primary pointer interactions while preserving this event for hosts.
    Touch {
        pointer_id: u64,
        phase: TouchPhase,
        x: f64,
        y: f64,
        /// Normalized native touch pressure where the platform reports it.
        pressure: Option<f32>,
    },
    ButtonClicked(crate::view::ViewId),
    CheckboxChanged {
        target: crate::view::ViewId,
        checked: bool,
    },
    SliderChanged {
        target: crate::view::ViewId,
        value: f32,
    },
    SplitPaneChanged {
        target: crate::view::ViewId,
        ratio: f32,
    },
    /// Fired while a table column divider is dragged. `column` is the index of
    /// the column whose width changed; `width` is the new width in logical
    /// pixels. Hosts that persist table column widths re-declare the value on
    /// their next tree build.
    TableColumnWidthChanged {
        target: crate::view::ViewId,
        column: u32,
        width: f32,
    },
    TextFieldChanged(crate::view::ViewId, String),
    /// Serializable action dispatch shared by Rust and foreign-language frontends.
    ActionInvoked {
        target: crate::view::ViewId,
        action_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<ActionValue>,
    },
    PointerLeft,
    Scroll {
        delta_x: f64,
        delta_y: f64,
    },
    /// Two-finger magnification gesture. Positive delta zooms in. Android
    /// reports a relative distance change; iOS reports the native gesture delta.
    Pinch {
        delta: f64,
        phase: TouchPhase,
    },
    /// Multi-finger pan gesture, in logical pixels per update.
    Pan {
        delta_x: f64,
        delta_y: f64,
        phase: TouchPhase,
    },
    /// Two-finger rotation gesture, in degrees.
    Rotate {
        delta_degrees: f32,
        phase: TouchPhase,
    },
    Key {
        key: String,
        pressed: bool,
        repeat: bool,
        modifiers: KeyModifiers,
    },
    TextInput(String),
    ImePreedit {
        text: String,
        cursor_range: Option<(usize, usize)>,
    },
    ImeCommit(String),
    ClipboardFailed {
        operation: ClipboardOperation,
        message: String,
    },
    Focused(bool),
    /// The host reports an OS-level theme change. Built-in styling can
    /// switch on it; the native window runtime also forwards it.
    SystemThemeChanged {
        dark: bool,
    },
    /// A native file is being dragged over the window. `path` is a lossy UTF-8
    /// display path so it can cross the JSON host boundary on every platform.
    FileDragEntered {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
    },
    FileDragExited,
    /// A native file was dropped. Coordinates are logical window units when
    /// supplied by the platform; an app may use them to choose its destination.
    FileDropped {
        path: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
    },
    RedrawRequested,
}

/// Builds the serializable host event for a named action on a shared tree.
/// Text actions carry `ActionValue::Text`, checkbox actions carry
/// `ActionValue::Checked`, slider actions carry numbers, and drops carry a
/// payload plus a target-relative position.
pub fn action_invoked(
    tree: &crate::view::ViewTree,
    target: crate::view::ViewId,
    kind: ActionKind,
    value: Option<ActionValue>,
) -> Option<AmeEvent> {
    let action_id = match kind {
        ActionKind::ButtonPress => tree.button_action_id(target),
        ActionKind::CheckboxChange => tree.checkbox_action_id(target),
        ActionKind::TextChange => tree.text_change_action_id(target),
        ActionKind::TextSubmit => tree.text_submit_action_id(target),
        ActionKind::SliderChange => tree.slider_action_id(target),
        ActionKind::SelectChange => tree.select_action_id(target),
        ActionKind::CommandSelect => tree.command_palette_action_id(target),
        ActionKind::FontChange => tree.font_picker_action_id(target),
        ActionKind::GradientChange => tree.gradient_picker_action_id(target),
        ActionKind::CurveChange => tree.curve_editor_action_id(target),
        ActionKind::SplitPaneChange => tree.split_pane_action_id(target),
        ActionKind::OverlayDismiss => tree.overlay_dismiss_action_id(target),
        ActionKind::ColorChange => tree.color_action_id(target),
        ActionKind::DateChange => tree.date_action_id(target),
        ActionKind::StepperChange => tree.stepper_action_id(target),
        ActionKind::PaginationChange => tree.pagination_action_id(target),
        ActionKind::TimelineScrub | ActionKind::TimelineMarkerMove => {
            tree.timeline_action_id(target)
        }
    }?;
    Some(AmeEvent::ActionInvoked {
        target,
        action_id: action_id.to_owned(),
        value,
    })
}

#[path = "event/winit_translate.rs"]
mod winit_translate;
pub use winit_translate::{translate, translate_with_ime, translate_with_modifiers};

#[cfg(test)]
use winit::event::{Ime, WindowEvent};
#[cfg(test)]
use winit_translate::should_emit_text_input;
#[cfg(test)]
#[path = "event/tests.rs"]
mod tests;

#[cfg(test)]
mod lock_key_tests {
    use super::LockKeyState;

    #[test]
    fn lock_key_state_round_trips_bits_and_toggles() {
        let mut state = LockKeyState::default();
        assert!(state.is_empty());
        assert!(!state.any());
        assert_eq!(state.to_bits(), 0);

        state.toggle_caps_lock();
        assert!(!state.is_empty());
        assert!(state.any());
        assert!(state.caps_lock);
        assert!(!state.num_lock);
        assert!(!state.scroll_lock);

        state.toggle_scroll_lock();
        let round_tripped = LockKeyState::from_bits(state.to_bits());
        assert_eq!(round_tripped, state);

        state.toggle_num_lock();
        assert_eq!(state.to_bits(), 0b111);
        assert_eq!(LockKeyState::from_bits(0b111), state);
    }
}
