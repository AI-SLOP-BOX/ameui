use super::*;

#[path = "controls/command_palette.rs"]
mod command_palette;
#[path = "controls/drag_value_scrub.rs"]
mod drag_value_scrub;
#[path = "controls/selection_and_layout.rs"]
mod selection_and_layout;
#[path = "controls/sliders_and_drag.rs"]
mod sliders_and_drag;
#[path = "controls/text_field_metrics.rs"]
mod text_field_metrics;
pub use command_palette::{CommandEntry, CommandPaletteState, CommandPaletteView};
pub use drag_value_scrub::{
    DragValueScrub, SCRUB_PX_PER_STEP, format_scrub_value, parse_leading_number, parse_scrub_text,
    quantize_scrub, reset_value, scrub_delta, scrub_step, scrub_value,
};
pub use selection_and_layout::{
    ContextMenuItem, OpacityView, PressEvent, SelectOption, SelectView, SplitPaneView,
};
pub use sliders_and_drag::{DragValueView, SliderView};
pub use text_field_metrics::{LEADING_ICON_WIDTH, text_field_content_width, text_field_text_x};

/// Displays a controlled, keyboard-focusable checkbox with a change callback.
#[allow(non_snake_case)]
pub fn Checkbox(label: impl Into<String>, checked: bool) -> CheckboxView {
    CheckboxView::new(label, checked)
}

#[allow(non_snake_case)]
pub fn TextField(value: impl ToString, placeholder: impl Into<String>) -> TextFieldView {
    TextFieldView::new(value.to_string(), placeholder)
}

/// Displays a controlled, multiline text editor. Enter inserts a line break;
/// Command/Control+Enter submits when a submit action is configured.
#[allow(non_snake_case)]
pub fn TextArea(value: impl ToString, placeholder: impl Into<String>) -> TextAreaView {
    TextAreaView::new(value.to_string(), placeholder)
}

/// A controlled checkbox declaration. The current value remains in app state.
/// Toggle switch — same semantics as [`CheckboxView`] rendered as a pill toggle.
pub struct SwitchView {
    pub(crate) label: String,
    pub(crate) checked: bool,
    pub(crate) disabled: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) on_toggle: Option<Box<dyn FnMut(bool)>>,
}

impl SwitchView {
    pub fn new(label: impl Into<String>, checked: bool) -> Self {
        Self {
            label: label.into(),
            checked,
            disabled: false,
            action_id: None,
            on_toggle: None,
        }
    }

    pub fn on_toggle(mut self, action: impl FnMut(bool) + 'static) -> Self {
        self.on_toggle = Some(Box::new(action));
        self
    }

    pub fn action_id(mut self, action_id: impl Into<String>) -> Self {
        self.action_id = Some(action_id.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn checked(&self) -> bool {
        self.checked
    }

    pub fn label(&self) -> &str {
        &self.label
    }
}

pub struct CheckboxView {
    pub(crate) label: String,
    pub(crate) checked: bool,
    pub(crate) indeterminate: bool,
    pub(crate) disabled: bool,
    pub(crate) strikethrough: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) on_toggle: Option<Box<dyn FnMut(bool)>>,
}

impl CheckboxView {
    pub fn new(label: impl Into<String>, checked: bool) -> Self {
        Self {
            label: label.into(),
            checked,
            indeterminate: false,
            disabled: false,
            strikethrough: true,
            action_id: None,
            on_toggle: None,
        }
    }

    pub fn on_toggle(mut self, action: impl FnMut(bool) + 'static) -> Self {
        self.on_toggle = Some(Box::new(action));
        self
    }

    /// Shows the mixed state used by aggregate selection controls.
    /// Activating a mixed checkbox emits `true`, selecting all items.
    pub fn indeterminate(mut self, indeterminate: bool) -> Self {
        self.indeterminate = indeterminate;
        self
    }

    /// Prevents pointer and keyboard toggles while keeping the checkbox visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Controls whether checked state dims the label and draws a strikethrough.
    /// Defaults to `true` (completion-style); pass `false` for settings toggles.
    pub fn strikethrough(mut self, enabled: bool) -> Self {
        self.strikethrough = enabled;
        self
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }
}

impl From<CheckboxView> for View {
    fn from(checkbox: CheckboxView) -> Self {
        Self::Checkbox(checkbox)
    }
}

/// A controlled single-line text input declaration.
///
/// A text field reserves an intrinsic minimum height of 36 logical pixels
/// (scaled by density, and taller on `Comfortable` density) so the line box
/// and CJK ink never clip. Frame it with an unrestricted height (`None`) or at
/// least 36px; an explicit frame shorter than that clamps the field to the
/// frame height instead of reporting a `LayoutOverflow`.
pub struct TextFieldView {
    pub(crate) value: String,
    pub(crate) placeholder: String,
    pub(crate) invalid: bool,
    pub(crate) password: bool,
    pub(crate) allow_reveal: bool,
    pub(crate) change_action_id: Option<String>,
    pub(crate) submit_action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
    pub(crate) on_submit: Option<Box<dyn FnMut()>>,
    pub(crate) on_submit_value: Option<Box<dyn FnMut(String)>>,
    pub(crate) on_focus_change: Option<Box<dyn FnMut(bool)>>,
    pub(crate) debounce_ms: Option<u32>,
    pub(crate) disabled: bool,
    pub(crate) read_only: bool,
    pub(crate) select_stem: bool,
    pub(crate) select_all_on_focus: bool,
    pub(crate) autofocus: bool,
    pub(crate) borderless: bool,
    /// REQ-542: when present, this field is also a compact numeric scrub box.
    pub(crate) scrub: Option<DragValueScrub>,
    /// Leading icon rendered inside the field, left-aligned with the text.
    pub(crate) leading_icon: Option<String>,
}

impl TextFieldView {
    /// Creates a field whose displayed text is controlled by `value`.
    ///
    /// On every rebuild Ame compares the declared value with what the editor
    /// is showing: unchanged values keep the caret, selection, IME
    /// composition, and undo history exactly as the user left them, while a
    /// changed value (document switch, form reset, external write) replaces
    /// the text and resets that editing state. Editing always writes back
    /// through `on_change` / the change action, so the host stays the source
    /// of truth.
    pub fn new(value: impl Into<String>, placeholder: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            placeholder: placeholder.into(),
            invalid: false,
            password: false,
            allow_reveal: false,
            change_action_id: None,
            submit_action_id: None,
            on_change: None,
            on_submit: None,
            on_submit_value: None,
            on_focus_change: None,
            debounce_ms: None,
            disabled: false,
            read_only: false,
            select_stem: false,
            select_all_on_focus: false,
            autofocus: false,
            borderless: false,
            scrub: None,
            leading_icon: None,
        }
    }

    /// Renders a built-in icon inside the field at the left edge and shifts
    /// the placeholder/value text (and hit testing) to start after it.
    pub fn leading_icon(mut self, icon: impl Into<String>) -> Self {
        self.leading_icon = Some(icon.into());
        self
    }

    /// REQ-542: marks the field as the visible body of a compact `DragValue`.
    pub fn scrub(mut self, spec: DragValueScrub) -> Self {
        self.scrub = Some(spec);
        self
    }

    /// Select the filename stem (up to the last `.`) when this field first
    /// takes focus, so inline rename can replace the base name in one type.
    pub fn select_stem(mut self, enabled: bool) -> Self {
        self.select_stem = enabled;
        self
    }

    /// Select the entire field value when this field first takes focus
    /// (for example, URL bars and quick search inputs).
    pub fn select_all_on_focus(mut self, enabled: bool) -> Self {
        self.select_all_on_focus = enabled;
        self
    }

    /// Prevents pointer and keyboard editing while keeping the field visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Keeps the value selectable and copyable but blocks edits. Unlike
    /// `disabled`, a read-only field can still take focus so its text can be
    /// selected; typing and other edits are ignored.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Marks the field value as invalid, using the theme's error color.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Masks the field's displayed value while keeping its controlled value intact.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    /// Adds a trailing reveal control while keeping the initial value masked.
    pub fn allow_reveal(mut self, allow: bool) -> Self {
        self.allow_reveal = allow;
        self
    }

    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    /// Requests initial keyboard focus when this field mounts.
    pub fn autofocus(mut self, enabled: bool) -> Self {
        self.autofocus = enabled;
        self
    }

    /// Hides the built-in input surface and border so the field can sit
    /// inside a custom-styled container without a double box.
    pub fn borderless(mut self, enabled: bool) -> Self {
        self.borderless = enabled;
        self
    }

    pub fn on_submit(mut self, action: impl FnMut() + 'static) -> Self {
        self.on_submit = Some(Box::new(action));
        self
    }

    /// Runs `action` with the field's current text when submitted (Enter).
    pub fn on_submit_value(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_submit_value = Some(Box::new(action));
        self
    }

    /// Names the change action for language-neutral frontends.
    pub fn change_action_id(mut self, id: impl Into<String>) -> Self {
        self.change_action_id = Some(id.into());
        self
    }

    /// Names the submit action for language-neutral frontends.
    pub fn submit_action_id(mut self, id: impl Into<String>) -> Self {
        self.submit_action_id = Some(id.into());
        self
    }

    /// Declares the host's quiet-window before change actions fire. Editing
    /// still updates the controlled text eagerly; only the host-action
    /// dispatch is coalesced. `None` (default) keeps immediate dispatch.
    /// Useful for search-as-you-type fields. The value is clamped to
    /// `0..=5000` at the wire layer.
    pub fn with_debounce_ms(mut self, ms: u32) -> Self {
        self.debounce_ms = Some(ms.min(5000));
        self
    }

    /// Receives `true` when the field gains keyboard focus and `false` when it
    /// loses it (clicking elsewhere, tabbing away, or the field leaving the
    /// tree). Use this to commit edits on blur without forcing Enter.
    pub fn on_focus_change(mut self, action: impl FnMut(bool) + 'static) -> Self {
        self.on_focus_change = Some(Box::new(action));
        self
    }
}

impl From<TextFieldView> for View {
    fn from(field: TextFieldView) -> Self {
        Self::TextField(field)
    }
}

/// A controlled multiline text editor declaration.
pub struct TextAreaView {
    pub(crate) value: String,
    pub(crate) placeholder: String,
    pub(crate) height: u32,
    pub(crate) change_action_id: Option<String>,
    pub(crate) submit_action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
    pub(crate) on_submit: Option<Box<dyn FnMut()>>,
    pub(crate) read_only: bool,
}

impl TextAreaView {
    pub fn new(value: impl Into<String>, placeholder: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            placeholder: placeholder.into(),
            height: 160,
            change_action_id: None,
            submit_action_id: None,
            on_change: None,
            on_submit: None,
            read_only: false,
        }
    }

    pub fn height(mut self, height: u32) -> Self {
        self.height = height;
        self
    }

    /// Keeps the value selectable and copyable but blocks edits (REQ-488).
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    pub fn on_submit(mut self, action: impl FnMut() + 'static) -> Self {
        self.on_submit = Some(Box::new(action));
        self
    }

    pub fn change_action_id(mut self, id: impl Into<String>) -> Self {
        self.change_action_id = Some(id.into());
        self
    }

    pub fn submit_action_id(mut self, id: impl Into<String>) -> Self {
        self.submit_action_id = Some(id.into());
        self
    }
}

impl From<TextAreaView> for View {
    fn from(area: TextAreaView) -> Self {
        Self::TextArea(area)
    }
}
