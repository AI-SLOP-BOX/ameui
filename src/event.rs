//! Normalized input and window events exposed to Ame UI applications.

use serde::{Deserialize, Serialize};

#[path = "event/theme.rs"]
mod theme;
pub use theme::theme_changed_to_dark;
mod timeline;
pub(crate) use timeline::{TimelineInput, timeline_action_invoked};

use crate::deep_link::DeepLink;
use winit::{
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    keyboard::{Key, NamedKey},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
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

impl Shortcut {
    /// Creates a shortcut matching an exact key and modifier mask.
    pub fn new(key: impl Into<String>, modifiers: KeyModifiers) -> Self {
        Self {
            key: key.into(),
            modifiers,
        }
    }

    /// Parses a standard shortcut string representation like `"Ctrl+S"`, `"Cmd+Shift+P"`, or `"Escape"`.
    pub fn parse(pattern: &str) -> Result<Self, String> {
        let mut modifiers = KeyModifiers::default();
        let mut key = None;

        for part in pattern.split('+').map(|s| s.trim()) {
            if part.is_empty() {
                continue;
            }
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.control = true,
                "shift" => modifiers.shift = true,
                "alt" | "option" | "opt" => modifiers.alt = true,
                "cmd" | "command" | "super" | "win" => modifiers.super_key = true,
                "primary" | "ctrlorcmd" | "cmdorctrl" => {
                    if crate::platform::DesktopPlatform::current()
                        == crate::platform::DesktopPlatform::MacOs
                    {
                        modifiers.super_key = true;
                    } else {
                        modifiers.control = true;
                    }
                }
                k => {
                    key = Some(k.to_ascii_lowercase());
                }
            }
        }

        let key = key.ok_or_else(|| format!("shortcut pattern '{pattern}' contains no key"))?;
        Ok(Self { key, modifiers })
    }

    /// Returns `true` if the given pressed key and active modifiers match this shortcut.
    pub fn matches(&self, event_key: &str, event_modifiers: KeyModifiers) -> bool {
        self.modifiers == event_modifiers && self.key.eq_ignore_ascii_case(event_key)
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
    WindowOccluded { occluded: bool },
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

/// Converts a winit event into Ame's platform-independent event vocabulary.
/// Unhandled platform events return `None` and remain private to the window layer.
pub fn translate(event: &WindowEvent, pointer_position: Option<(f64, f64)>) -> Option<AmeEvent> {
    translate_with_ime(event, pointer_position, false)
}

/// Translates a winit event while respecting whether text input has enabled the IME.
pub fn translate_with_ime(
    event: &WindowEvent,
    pointer_position: Option<(f64, f64)>,
    ime_enabled: bool,
) -> Option<AmeEvent> {
    translate_with_modifiers(
        event,
        pointer_position,
        ime_enabled,
        KeyModifiers::default(),
    )
}

pub fn translate_with_modifiers(
    event: &WindowEvent,
    pointer_position: Option<(f64, f64)>,
    ime_enabled: bool,
    modifiers: KeyModifiers,
) -> Option<AmeEvent> {
    Some(match event {
        WindowEvent::CloseRequested => AmeEvent::CloseRequested,
        WindowEvent::Occluded(occluded) => AmeEvent::WindowOccluded {
            occluded: *occluded,
        },
        WindowEvent::Resized(size) => AmeEvent::Resized {
            width: size.width,
            height: size.height,
        },
        WindowEvent::CursorMoved { position, .. } => AmeEvent::PointerMoved {
            x: position.x,
            y: position.y,
        },
        WindowEvent::CursorLeft { .. } => AmeEvent::PointerLeft,
        WindowEvent::MouseInput { state, button, .. } => {
            let button = match button {
                MouseButton::Left => PointerButton::Primary,
                MouseButton::Right => PointerButton::Secondary,
                MouseButton::Middle => PointerButton::Middle,
                MouseButton::Back => PointerButton::Other(4),
                MouseButton::Forward => PointerButton::Other(5),
                MouseButton::Other(index) => PointerButton::Other(*index),
            };
            let (x, y) = pointer_position?;
            match state {
                ElementState::Pressed => AmeEvent::PointerDown { button, x, y },
                ElementState::Released => AmeEvent::PointerUp { button, x, y },
            }
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let (delta_x, delta_y) = match delta {
                MouseScrollDelta::LineDelta(x, y) => (f64::from(*x) * 36.0, f64::from(*y) * 36.0),
                MouseScrollDelta::PixelDelta(position) => (position.x, position.y),
            };
            AmeEvent::Scroll { delta_x, delta_y }
        }
        WindowEvent::PinchGesture { delta, phase, .. } => AmeEvent::Pinch {
            delta: *delta,
            phase: normalize_touch_phase(*phase),
        },
        WindowEvent::PanGesture { delta, phase, .. } => AmeEvent::Pan {
            delta_x: f64::from(delta.x),
            delta_y: f64::from(delta.y),
            phase: normalize_touch_phase(*phase),
        },
        WindowEvent::RotationGesture { delta, phase, .. } => AmeEvent::Rotate {
            delta_degrees: *delta,
            phase: normalize_touch_phase(*phase),
        },
        WindowEvent::KeyboardInput { event, .. } => {
            if event.state == ElementState::Pressed
                && matches!(
                    &event.logical_key,
                    Key::Named(NamedKey::GoBack | NamedKey::BrowserBack)
                )
            {
                return Some(AmeEvent::BackRequested);
            }
            if event.state == ElementState::Pressed
                && let Some(text) = &event.text
                && should_emit_text_input(&event.logical_key, text.as_str(), ime_enabled, modifiers)
            {
                return Some(AmeEvent::TextInput(text.to_string()));
            }
            let key = match &event.logical_key {
                Key::Character(text) => text.to_string(),
                key => format!("{key:?}"),
            };
            AmeEvent::Key {
                key,
                pressed: event.state == ElementState::Pressed,
                repeat: event.repeat,
                modifiers,
            }
        }
        WindowEvent::Ime(Ime::Preedit(text, cursor_range)) => AmeEvent::ImePreedit {
            text: text.clone(),
            cursor_range: *cursor_range,
        },
        WindowEvent::Ime(Ime::Commit(text)) => AmeEvent::ImeCommit(text.clone()),
        WindowEvent::Ime(Ime::Enabled | Ime::Disabled) => return None,
        WindowEvent::Focused(focused) => AmeEvent::Focused(*focused),
        WindowEvent::ThemeChanged(theme) => AmeEvent::SystemThemeChanged {
            dark: theme_changed_to_dark(*theme),
        },
        WindowEvent::HoveredFile(path) => AmeEvent::FileDragEntered {
            path: path.to_string_lossy().into_owned(),
            x: pointer_position.map(|(x, _)| x),
            y: pointer_position.map(|(_, y)| y),
        },
        WindowEvent::HoveredFileCancelled => AmeEvent::FileDragExited,
        WindowEvent::DroppedFile(path) => AmeEvent::FileDropped {
            path: path.to_string_lossy().into_owned(),
            x: pointer_position.map(|(x, _)| x),
            y: pointer_position.map(|(_, y)| y),
        },
        WindowEvent::ModifiersChanged(_) => return None,
        WindowEvent::RedrawRequested => AmeEvent::RedrawRequested,
        _ => return None,
    })
}

fn should_emit_text_input(
    logical_key: &Key,
    text: &str,
    ime_enabled: bool,
    modifiers: KeyModifiers,
) -> bool {
    !ime_enabled
        && !modifiers.control
        && !modifiers.super_key
        && !matches!(logical_key, Key::Named(_))
        && !text.is_empty()
        && !text.chars().any(char::is_control)
}

fn normalize_touch_phase(phase: winit::event::TouchPhase) -> TouchPhase {
    match phase {
        winit::event::TouchPhase::Started => TouchPhase::Started,
        winit::event::TouchPhase::Moved => TouchPhase::Moved,
        winit::event::TouchPhase::Ended => TouchPhase::Ended,
        winit::event::TouchPhase::Cancelled => TouchPhase::Cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{ButtonView, CheckboxView, TextFieldView, View};

    #[test]
    fn named_actions_become_stable_serializable_host_events() {
        let tree = View::VStack(vec![
            View::Button(ButtonView::new("Save").action_id("document.save")),
            View::Checkbox(CheckboxView::new("Sync", false).action_id("settings.sync.changed")),
            View::TextField(
                TextFieldView::new("Draft", "Title")
                    .change_action_id("document.title.changed")
                    .submit_action_id("document.title.submit"),
            ),
        ])
        .build()
        .expect("tree builds")
        .tree;
        let tree: crate::view::ViewTree =
            serde_json::from_str(&serde_json::to_string(&tree).unwrap()).unwrap();
        let button = &tree.root.children[0];
        let checkbox = &tree.root.children[1];
        let field = &tree.root.children[2];

        let pressed = action_invoked(&tree, button.id, ActionKind::ButtonPress, None).unwrap();
        assert_eq!(
            pressed,
            AmeEvent::ActionInvoked {
                target: button.id,
                action_id: "document.save".to_owned(),
                value: None,
            }
        );
        let toggled = action_invoked(
            &tree,
            checkbox.id,
            ActionKind::CheckboxChange,
            Some(ActionValue::Checked(true)),
        )
        .unwrap();
        assert_eq!(
            toggled,
            AmeEvent::ActionInvoked {
                target: checkbox.id,
                action_id: "settings.sync.changed".to_owned(),
                value: Some(ActionValue::Checked(true)),
            }
        );
        assert_eq!(
            serde_json::to_value(toggled).unwrap()["data"]["value"],
            true
        );
        let changed = action_invoked(
            &tree,
            field.id,
            ActionKind::TextChange,
            Some(ActionValue::Text("日本語入力".to_owned())),
        )
        .unwrap();
        assert_eq!(
            changed,
            AmeEvent::ActionInvoked {
                target: field.id,
                action_id: "document.title.changed".to_owned(),
                value: Some(ActionValue::Text("日本語入力".to_owned())),
            }
        );
        let submitted = action_invoked(
            &tree,
            field.id,
            ActionKind::TextSubmit,
            Some(ActionValue::Text("日本語入力".to_owned())),
        )
        .unwrap();
        let serialized = serde_json::to_value(submitted).unwrap();
        assert_eq!(serialized["type"], "action_invoked");
        assert_eq!(serialized["data"]["action_id"], "document.title.submit");
        assert_eq!(serialized["data"]["value"], "日本語入力");
        let serialized_button = serde_json::to_value(pressed).unwrap();
        assert!(serialized_button["data"].get("value").is_none());
        assert!(action_invoked(&tree, button.id, ActionKind::TextChange, None).is_none());
    }

    #[test]
    fn clipboard_failures_are_serializable_application_events() {
        let event = AmeEvent::ClipboardFailed {
            operation: ClipboardOperation::Paste,
            message: "clipboard unavailable".to_owned(),
        };
        let encoded = serde_json::to_value(&event).expect("event serializes");
        assert_eq!(encoded["type"], "clipboard_failed");
        assert_eq!(encoded["data"]["operation"], "paste");
        assert_eq!(
            serde_json::from_value::<AmeEvent>(encoded).expect("event deserializes"),
            event
        );
    }

    #[test]
    fn deep_link_event_is_serializable() {
        let link = crate::deep_link::parse_ame_deep_link("ame://oauth/cb?code=42#done").unwrap();
        let event = AmeEvent::DeepLink(link.clone());
        let encoded = serde_json::to_value(&event).expect("deep link event serializes");
        assert_eq!(encoded["type"], "deep_link");
        assert_eq!(encoded["data"]["host"], "oauth");
        assert_eq!(
            serde_json::from_value::<AmeEvent>(encoded).expect("deep link event deserializes"),
            event
        );
    }

    #[test]
    fn modifiers_map_to_selection_modes_and_are_serializable() {
        use crate::platform::DesktopPlatform;
        assert_eq!(
            SelectionMode::for_modifiers(KeyModifiers::default(), DesktopPlatform::MacOs),
            SelectionMode::Replace
        );
        assert_eq!(
            SelectionMode::for_modifiers(KeyModifiers::ctrl(), DesktopPlatform::Linux),
            SelectionMode::Toggle
        );
        let cmd = KeyModifiers {
            super_key: true,
            ..KeyModifiers::default()
        };
        assert_eq!(
            SelectionMode::for_modifiers(cmd, DesktopPlatform::MacOs),
            SelectionMode::Toggle
        );
        assert_eq!(
            SelectionMode::for_modifiers(KeyModifiers::shift(), DesktopPlatform::MacOs),
            SelectionMode::Extend
        );
        let shift_cmd = KeyModifiers {
            shift: true,
            super_key: true,
            ..KeyModifiers::default()
        };
        assert_eq!(
            SelectionMode::for_modifiers(shift_cmd, DesktopPlatform::MacOs),
            SelectionMode::Extend
        );
        let value = ActionValue::Selection {
            group: "layers".to_owned(),
            key: "l3".to_owned(),
            mode: SelectionMode::Extend,
            anchor_key: Some("l1".to_owned()),
        };
        let json = serde_json::to_value(&value).expect("selection value serializes");
        assert_eq!(json["mode"], "extend");
        assert_eq!(json["anchor_key"], "l1");
        assert_eq!(
            serde_json::from_value::<ActionValue>(json).expect("selection value deserializes"),
            value
        );
    }

    #[test]
    fn ime_preedit_and_commit_preserve_japanese_text_and_cursor_range() {
        let preedit = WindowEvent::Ime(Ime::Preedit("にほん".to_owned(), Some((3, 6))));
        assert_eq!(
            translate_with_ime(&preedit, None, true),
            Some(AmeEvent::ImePreedit {
                text: "にほん".to_owned(),
                cursor_range: Some((3, 6)),
            })
        );
        let commit = WindowEvent::Ime(Ime::Commit("日本語".to_owned()));
        assert_eq!(
            translate_with_ime(&commit, None, true),
            Some(AmeEvent::ImeCommit("日本語".to_owned()))
        );
        assert_eq!(
            translate(&WindowEvent::Ime(Ime::Enabled), None),
            None,
            "IME lifecycle events stay private to the window runtime"
        );
    }

    #[test]
    fn named_backspace_and_delete_with_control_text_never_become_text_input() {
        use winit::keyboard::{Key, NamedKey};
        let plain = KeyModifiers::default();
        assert!(!should_emit_text_input(
            &Key::Named(NamedKey::Backspace),
            "\u{8}",
            false,
            plain
        ));
        assert!(!should_emit_text_input(
            &Key::Named(NamedKey::Delete),
            "\u{7f}",
            false,
            plain
        ));
        assert!(!should_emit_text_input(
            &Key::Named(NamedKey::Space),
            " ",
            false,
            plain
        ));
        assert!(!should_emit_text_input(
            &Key::Character("\u{7f}".into()),
            "\u{7f}",
            false,
            plain
        ));
        assert!(should_emit_text_input(
            &Key::Character("a".into()),
            "a",
            false,
            plain
        ));
        assert!(!should_emit_text_input(
            &Key::Character("a".into()),
            "a",
            true,
            plain
        ));
    }
}
