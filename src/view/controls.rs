use super::*;

#[path = "controls/drag_value_scrub.rs"]
mod drag_value_scrub;
#[path = "controls/text_field_metrics.rs"]
mod text_field_metrics;
pub use drag_value_scrub::{
    DragValueScrub, SCRUB_PX_PER_STEP, format_scrub_value, parse_leading_number, parse_scrub_text,
    quantize_scrub, reset_value, scrub_delta, scrub_step, scrub_value,
};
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
    pub(crate) on_focus_change: Option<Box<dyn FnMut(bool)>>,
    pub(crate) debounce_ms: Option<u32>,
    pub(crate) disabled: bool,
    pub(crate) read_only: bool,
    pub(crate) select_stem: bool,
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
            on_focus_change: None,
            debounce_ms: None,
            disabled: false,
            read_only: false,
            select_stem: false,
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

    pub fn on_submit(mut self, action: impl FnMut() + 'static) -> Self {
        self.on_submit = Some(Box::new(action));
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressEvent {
    pub x: f64,
    pub y: f64,
}

/// A horizontal, controlled slider with an optional Rust callback or portable action ID.
pub struct SliderView {
    pub(crate) value: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) disabled: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) thumb_color: Option<String>,
    pub(crate) active_color: Option<String>,
    pub(crate) track_color: Option<String>,
    pub(crate) track_thickness: Option<f32>,
    pub(crate) height: Option<f32>,
    pub(crate) on_change: Option<Box<dyn FnMut(f32)>>,
    pub(crate) on_release: Option<Box<dyn FnMut(f32)>>,
}

/// Numeric text entry and pointer scrubbing presented as one control.
///
/// `compact = false` (the default) keeps the classic HStack(TextField, Slider)
/// tree byte-for-byte. `compact = true` lowers to a single numeric scrub box
/// with no slider (REQ-542).
pub struct DragValueView {
    pub(crate) value: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) step: Option<f32>,
    pub(crate) unit: Option<String>,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(f32)>>,
    pub(crate) compact: bool,
    pub(crate) fine_step: Option<f32>,
    pub(crate) default_value: Option<f32>,
    pub(crate) precision: Option<u32>,
}

/// A controlled single-selection menu. Values are stable IDs; labels are presentation text.
pub struct SelectView {
    pub(crate) selected: String,
    pub(crate) options: Vec<SelectOption>,
    pub(crate) disabled: bool,
    pub(crate) searchable: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

/// A two-pane layout whose divider can be resized by the user.
pub struct SplitPaneView {
    pub(crate) axis: StackAxis,
    pub(crate) ratio: f32,
    pub(crate) animation: Option<AnimationSpec>,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(f32)>>,
    pub(crate) first: Box<View>,
    pub(crate) second: Box<View>,
}

/// A subtree opacity value with optional target-change animation.
pub struct OpacityView {
    pub(crate) opacity: f32,
    pub(crate) animation: Option<AnimationSpec>,
    pub(crate) child: Box<View>,
}

impl OpacityView {
    pub fn new(opacity: f32, child: impl Into<View>) -> Self {
        Self {
            opacity,
            animation: None,
            child: Box::new(child.into()),
        }
    }

    pub fn animate(mut self, duration_ms: u32, easing: Easing) -> Self {
        self.animation = Some(AnimationSpec::new(duration_ms, easing));
        self
    }
}

impl From<OpacityView> for View {
    fn from(opacity: OpacityView) -> Self {
        Self::Opacity {
            opacity: opacity.opacity,
            animation: opacity.animation,
            child: opacity.child,
        }
    }
}

impl SplitPaneView {
    pub fn new(
        axis: StackAxis,
        ratio: f32,
        first: impl Into<View>,
        second: impl Into<View>,
    ) -> Self {
        Self {
            axis,
            ratio,
            animation: None,
            action_id: None,
            on_change: None,
            first: Box::new(first.into()),
            second: Box::new(second.into()),
        }
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Smoothly animates programmatic ratio changes. User dragging remains immediate.
    pub fn animate(mut self, duration_ms: u32, easing: Easing) -> Self {
        self.animation = Some(AnimationSpec::new(duration_ms, easing));
        self
    }

    /// Track bar thickness in logical pixels (`2`–`24`) (`REQ-714`).
    pub fn track_thickness(mut self, thickness: f32) -> Self {
        self.track_thickness = Some(thickness);
        self
    }

    /// Control box height in logical pixels (`16`–`96`) (`REQ-714`).
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<SplitPaneView> for View {
    fn from(split: SplitPaneView) -> Self {
        Self::SplitPane {
            axis: split.axis,
            ratio: split.ratio,
            animation: split.animation,
            action_id: split.action_id,
            on_change: split.on_change,
            first: split.first,
            second: split.second,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectOption {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextMenuItem {
    pub action_id: String,
    pub label: String,
    #[serde(default)]
    pub disabled: bool,
}

impl ContextMenuItem {
    pub fn new(action_id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            action_id: action_id.into(),
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl SelectOption {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

impl SelectView {
    pub fn new(
        selected: impl Into<String>,
        options: impl IntoIterator<Item = SelectOption>,
    ) -> Self {
        Self {
            selected: selected.into(),
            options: options.into_iter().collect(),
            disabled: false,
            searchable: false,
            action_id: None,
            on_change: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Shows a text filter in the expanded menu for long option lists.
    pub fn searchable(mut self, searchable: bool) -> Self {
        self.searchable = searchable;
        self
    }
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<SelectView> for View {
    fn from(select: SelectView) -> Self {
        Self::Select(select)
    }
}

/// One command offered by a [`CommandPaletteView`]. IDs are stable values the
/// host dispatches on; labels are presentation text and `hint` is an optional
/// right-aligned annotation such as a key binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandEntry {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl CommandEntry {
    /// Creates a command with no hint annotation.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            hint: None,
        }
    }

    /// Sets the right-aligned hint annotation (for example a key binding).
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// A keyboard-first command search: a query row over a filtered command list.
/// The query and highlighted row are node-scoped state, so they survive
/// rebuilds without touching app bindings; choosing a command reports its
/// stable `id` through `on_change` (and the declared action in `.ame`).
#[derive(Default)]
pub struct CommandPaletteView {
    pub(crate) commands: Vec<CommandEntry>,
    pub(crate) action_id: Option<String>,
    pub(crate) placeholder: Option<String>,
    pub(crate) on_query: Option<Box<dyn FnMut(String)>>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

impl CommandPaletteView {
    /// Creates a palette offering `commands`.
    pub fn new(commands: impl IntoIterator<Item = CommandEntry>) -> Self {
        Self {
            commands: commands.into_iter().collect(),
            action_id: None,
            placeholder: None,
            on_query: None,
            on_change: None,
        }
    }

    /// Sets the placeholder shown while the query is empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Declares the action invoked when a command is chosen. The host
    /// receives the command's stable `id` as the action value.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives query text updates as the user types.
    pub fn on_query(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_query = Some(Box::new(action));
        self
    }

    /// Receives the chosen command's stable `id`.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<CommandPaletteView> for View {
    fn from(palette: CommandPaletteView) -> Self {
        Self::CommandPalette(palette)
    }
}

/// Node-scoped command palette state: the query text, the highlighted
/// row within the current filtered list, and the recently activated
/// command ids (most recent first) that rank first on an empty query.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommandPaletteState {
    pub query: String,
    pub selected: usize,
    pub recent: Vec<String>,
}

impl SliderView {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            min,
            max,
            disabled: false,
            action_id: None,
            thumb_color: None,
            active_color: None,
            track_color: None,
            track_thickness: None,
            height: None,
            on_change: None,
            on_release: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Override the thumb color (`#RRGGBB` or `#RRGGBBAA`) without changing the theme (`REQ-661`).
    pub fn thumb_color(mut self, hex: impl Into<String>) -> Self {
        self.thumb_color = Some(hex.into());
        self
    }

    /// Override the active (filled) track color (`#RRGGBB` or `#RRGGBBAA`) (`REQ-661`).
    pub fn active_color(mut self, hex: impl Into<String>) -> Self {
        self.active_color = Some(hex.into());
        self
    }

    /// Override the inactive track color (`#RRGGBB` or `#RRGGBBAA`) (`REQ-661`).
    pub fn track_color(mut self, hex: impl Into<String>) -> Self {
        self.track_color = Some(hex.into());
        self
    }

    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    /// Receives the committed value once when a drag ends (or a keyboard step
    /// lands), so hosts can create one undo entry per gesture instead of one
    /// per tick. `on_change` still fires continuously during drags.
    pub fn on_release(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_release = Some(Box::new(action));
        self
    }
}

impl DragValueView {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            min,
            max,
            step: None,
            unit: None,
            action_id: None,
            on_change: None,
            compact: false,
            fine_step: None,
            default_value: None,
            precision: None,
        }
    }

    /// Quantization step for pointer scrubbing and text commits (REQ-400).
    pub fn step(mut self, step: f32) -> Self {
        self.step = Some(step);
        self
    }

    /// Suffix shown next to the numeric value (REQ-400).
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<DragValueView> for View {
    fn from(mut field: DragValueView) -> Self {
        // REQ-542: compact boxes never build a Slider. The legacy path below
        // is deliberately untouched when `compact` is false.
        if field.compact {
            return drag_value_scrub::lower_compact(field);
        }
        use std::{cell::RefCell, rc::Rc};

        let callback = Rc::new(RefCell::new(field.on_change.take()));
        let text_callback = Rc::clone(&callback);
        let slider_callback = Rc::clone(&callback);
        let min = field.min;
        let max = field.max;
        let step = field.step.filter(|value| value.is_finite() && *value > 0.0);
        let quantize: Rc<dyn Fn(f32) -> f32> = Rc::new(move |value| {
            let clamped = value.clamp(min, max);
            match step {
                Some(step) => {
                    let snapped = min + ((clamped - min) / step).round() * step;
                    snapped.clamp(min, max)
                }
                None => clamped,
            }
        });
        let text_quantize = Rc::clone(&quantize);
        let slider_quantize = Rc::clone(&quantize);
        let mut text = TextFieldView::new(field.value.to_string(), "").on_change(move |text| {
            let Ok(value) = text.trim().parse::<f32>() else {
                return;
            };
            if value.is_finite()
                && let Some(callback) = text_callback.borrow_mut().as_mut()
            {
                callback(text_quantize(value));
            }
        });
        let mut slider =
            SliderView::new(field.value, field.min, field.max).on_change(move |value| {
                if let Some(callback) = slider_callback.borrow_mut().as_mut() {
                    callback(slider_quantize(value));
                }
            });
        if let Some(action_id) = field.action_id {
            text = text.change_action_id(action_id.clone());
            slider = slider.action_id(action_id);
        }
        let mut children = vec![
            View::TextField(text).frame(Some(96), None),
            View::Slider(slider).frame(Some(144), None),
        ];
        if let Some(unit) = field.unit {
            children.push(View::Text(unit));
        }
        View::HStack(children)
    }
}

impl From<SliderView> for View {
    fn from(slider: SliderView) -> Self {
        Self::Slider(slider)
    }
}
