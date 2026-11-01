use super::*;

/// A Rust button declaration. Its callback stays outside the shared UI tree.
pub struct ButtonView {
    pub(super) label: String,
    pub(super) icon_name: Option<String>,
    pub(super) icon_stroke_width: Option<f32>,
    pub(super) icon_gap: Option<u32>,
    pub(super) padding_x: Option<u32>,
    pub(super) padding_y: Option<u32>,
    pub(super) corner_radius: Option<u32>,
    pub(super) border_width: Option<u32>,
    pub(super) bold: bool,
    pub(super) icon_placement: ButtonIconPlacement,
    pub(super) tone: ButtonTone,
    pub(super) size: ButtonSize,
    pub(super) tooltip: Option<String>,
    pub(super) disabled: bool,
    pub(super) loading: bool,
    pub(super) action_id: Option<String>,
    pub(super) action_value: Option<String>,
    pub(super) selection_group: Option<String>,
    pub(super) selection_key: Option<String>,
    pub(super) selected: bool,
    pub(super) on_press: Option<Box<dyn FnMut(PressEvent)>>,
}

/// A page in a controlled tab view. Its keyed identity keeps page-local state
/// attached to that page while another tab is selected.
pub struct TabPage {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) content: View,
}

impl TabPage {
    pub fn new(id: impl Into<String>, label: impl Into<String>, content: impl Into<View>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            content: content.into(),
        }
    }
}

/// Builds a tab bar and its selected page from portable button actions.
pub struct TabsView {
    pub(super) selected: String,
    pub(super) action_id: String,
    pub(super) pages: Vec<TabPage>,
}

impl TabsView {
    pub fn new(selected: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            selected: selected.into(),
            action_id: action_id.into(),
            pages: Vec::new(),
        }
    }

    pub fn page(mut self, page: TabPage) -> Self {
        self.pages.push(page);
        self
    }

    pub fn into_view(self) -> Result<View, String> {
        if self.action_id.is_empty() || self.pages.is_empty() {
            return Err("TabsView requires an action ID and at least one page".to_owned());
        }
        let mut ids = HashSet::new();
        for page in &self.pages {
            if page.id.is_empty()
                || page.id.len() > 128
                || !page
                    .id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
            {
                return Err("tab IDs must be 1–128 ASCII letters, digits, `_`, or `-`".to_owned());
            }
            if !ids.insert(page.id.as_str()) {
                return Err(format!("duplicate tab ID `{}`", page.id));
            }
        }
        let active_index = self
            .pages
            .iter()
            .position(|page| page.id == self.selected)
            .ok_or_else(|| format!("selected tab `{}` does not exist", self.selected))?;
        let buttons = self
            .pages
            .iter()
            .map(|page| {
                let button = ButtonView::new(&page.label)
                    .small()
                    .action_id(&self.action_id)
                    .action_value(&page.id);
                View::Button(if page.id == self.selected {
                    button.primary()
                } else {
                    button.secondary()
                })
            })
            .collect();
        // Keep every page mounted under its stable key. Rebuilding only the
        // selected page discarded editor and scroll state on each tab switch.
        // Inactive pages stay in the stack for state retention, but are absent
        // from hit testing, keyboard focus, and accessibility semantics.
        let mut pages = self
            .pages
            .into_iter()
            .map(|page| {
                let active = page.id == self.selected;
                let content: View = page.content.opacity(if active { 1.0 } else { 0.0 }).into();
                (StableKey::String(page.id), content.ignore_pointer(!active))
            })
            .collect::<Vec<_>>();
        pages.swap(0, active_index);
        Ok(View::Stack {
            axis: StackAxis::Vertical,
            spacing: 12,
            children: vec![
                View::Stack {
                    axis: StackAxis::Horizontal,
                    spacing: 6,
                    children: buttons,
                },
                View::KeyedZStack(pages),
            ],
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonTone {
    #[default]
    Primary,
    Secondary,
    Destructive,
    Ghost,
    /// A transparent artwork overlay whose contents appear on hover or focus.
    Overlay,
}

/// A compact, standard, or prominent button density.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonSize {
    Small,
    #[default]
    Regular,
    Large,
}

/// Horizontal placement for an optional button icon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonIconPlacement {
    #[default]
    Leading,
    Trailing,
}

impl ButtonView {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon_name: None,
            icon_stroke_width: None,
            icon_gap: None,
            padding_x: None,
            padding_y: None,
            corner_radius: None,
            border_width: None,
            bold: false,
            icon_placement: ButtonIconPlacement::Leading,
            tone: ButtonTone::Primary,
            size: ButtonSize::Regular,
            tooltip: None,
            disabled: false,
            loading: false,
            action_id: None,
            action_value: None,
            selection_group: None,
            selection_key: None,
            selected: false,
            on_press: None,
        }
    }

    /// Renders a named Ame vector icon inside this button.
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon_name = Some(name.into());
        self
    }

    /// Sets a custom stroke width for this button's built-in vector icon.
    /// Values outside the supported range are rejected when building the view tree.
    pub fn icon_stroke_width(mut self, width: f32) -> Self {
        self.icon_stroke_width = Some(width);
        self
    }

    /// Overrides the built-in button's icon-to-label gap and inner padding.
    /// Values are logical pixels; leaving a value unset keeps the size preset.
    pub fn icon_gap(mut self, icon_gap: u32) -> Self {
        self.icon_gap = Some(icon_gap);
        self
    }

    /// Overrides the horizontal inner padding while preserving the size preset's default otherwise.
    pub fn content_padding_x(mut self, padding_x: u32) -> Self {
        self.padding_x = Some(padding_x);
        self
    }

    /// Overrides the vertical inner padding while preserving the size preset's default otherwise.
    pub fn content_padding_y(mut self, padding_y: u32) -> Self {
        self.padding_y = Some(padding_y);
        self
    }

    /// Overrides the button corner radius in logical pixels (0–128).
    pub fn corner_radius(mut self, radius: u32) -> Self {
        self.corner_radius = Some(radius.min(128));
        self
    }

    /// Adds a themed outline with the requested logical-pixel thickness (0–8).
    pub fn border_width(mut self, width: u32) -> Self {
        self.border_width = Some(width.min(8));
        self
    }

    /// Renders the button label using the font's bold face.
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// Places the configured icon after the label, preserving the same
    /// centered icon-and-label group used by leading icons.
    pub fn trailing_icon(mut self) -> Self {
        self.icon_placement = ButtonIconPlacement::Trailing;
        self
    }

    pub fn primary(mut self) -> Self {
        self.tone = ButtonTone::Primary;
        self
    }

    pub fn secondary(mut self) -> Self {
        self.tone = ButtonTone::Secondary;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.tone = ButtonTone::Destructive;
        self
    }

    /// Uses a transparent surface with a restrained hover and pressed overlay.
    pub fn ghost(mut self) -> Self {
        self.tone = ButtonTone::Ghost;
        self
    }

    /// Reveals an icon or label on hover/focus over artwork without covering it at rest.
    pub fn overlay(mut self) -> Self {
        self.tone = ButtonTone::Overlay;
        self
    }

    pub fn small(mut self) -> Self {
        self.size = ButtonSize::Small;
        self
    }

    pub fn large(mut self) -> Self {
        self.size = ButtonSize::Large;
        self
    }

    /// Shows a delayed hover tooltip for this button.
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Prevents pointer and keyboard activation while keeping the button visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Keeps the button's measured content width while showing a busy spinner
    /// and preventing activation until the host clears the loading state.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn on_press(mut self, action: impl FnMut(PressEvent) + 'static) -> Self {
        self.on_press = Some(Box::new(action));
        self
    }

    /// Names this action in the language-neutral tree for non-Rust frontends.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Attaches a portable string payload to the named button action.
    pub fn action_value(mut self, value: impl Into<String>) -> Self {
        self.action_value = Some(value.into());
        self
    }

    /// Makes this button part of a host-controlled multi-selection group.
    /// Selection changes are emitted as a complete list of stable keys.
    pub fn selectable(
        mut self,
        group: impl Into<String>,
        key: impl Into<String>,
        selected: bool,
    ) -> Self {
        self.selection_group = Some(group.into());
        self.selection_key = Some(key.into());
        self.selected = selected;
        self
    }

}

impl From<ButtonView> for View {
    fn from(button: ButtonView) -> Self {
        Self::Button(button)
    }
}

/// A controlled checkbox declaration. The current value remains in app state.
pub struct CheckboxView {
    pub(super) label: String,
    pub(super) checked: bool,
    pub(super) indeterminate: bool,
    pub(super) disabled: bool,
    pub(super) action_id: Option<String>,
    pub(super) on_toggle: Option<Box<dyn FnMut(bool)>>,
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

/// Smallest accepted divider thickness in logical pixels.
pub const DIVIDER_MIN_THICKNESS: u32 = 1;
/// Largest accepted divider thickness in logical pixels.
pub const DIVIDER_MAX_THICKNESS: u32 = 64;

/// A controlled on/off toggle declaration. Unlike a checkbox a switch carries
/// no inline label: authors compose it with a `Text` sibling or an
/// accessibility name so the track keeps its fixed size in any row layout.
pub struct SwitchView {
    pub(super) checked: bool,
    pub(super) disabled: bool,
    pub(super) action_id: Option<String>,
    pub(super) on_toggle: Option<Box<dyn FnMut(bool)>>,
}

/// A controlled, mutually exclusive option in a radio group.
pub struct RadioButtonView {
    pub(super) group: String,
    pub(super) key: String,
    pub(super) label: String,
    pub(super) selected: bool,
    pub(super) disabled: bool,
    pub(super) action_id: String,
}

impl RadioButtonView {
    pub fn new(
        group: impl Into<String>,
        key: impl Into<String>,
        label: impl Into<String>,
        selected: bool,
        action_id: impl Into<String>,
    ) -> Self {
        Self {
            group: group.into(),
            key: key.into(),
            label: label.into(),
            selected,
            disabled: false,
            action_id: action_id.into(),
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl From<RadioButtonView> for View {
    fn from(radio: RadioButtonView) -> Self {
        Self::RadioButton(radio)
    }
}

impl SwitchView {
    pub fn new(checked: bool) -> Self {
        Self {
            checked,
            disabled: false,
            action_id: None,
            on_toggle: None,
        }
    }

    /// Receives the toggled state for local Rust interactions. Hosts receive
    /// the same value through the named action payload.
    pub fn on_toggle(mut self, action: impl FnMut(bool) + 'static) -> Self {
        self.on_toggle = Some(Box::new(action));
        self
    }

    /// Prevents pointer and keyboard toggles while keeping the switch visible.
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

impl From<SwitchView> for View {
    fn from(switch: SwitchView) -> Self {
        Self::Switch(switch)
    }
}

/// A theme-aware separator that stretches across its container's cross axis
/// and occupies only its declared thickness along the main axis.
pub struct DividerView {
    pub(super) orientation: StackAxis,
    pub(super) thickness: u32,
}

impl DividerView {
    /// A horizontal rule of the given logical-pixel thickness.
    pub fn new(thickness: u32) -> Self {
        Self {
            orientation: StackAxis::Horizontal,
            thickness,
        }
    }

    /// A vertical rule of the given logical-pixel thickness.
    pub fn vertical(thickness: u32) -> Self {
        Self {
            orientation: StackAxis::Vertical,
            thickness,
        }
    }

    pub fn thickness(mut self, thickness: u32) -> Self {
        self.thickness = thickness;
        self
    }
}

impl From<DividerView> for View {
    fn from(divider: DividerView) -> Self {
        Self::Divider(divider)
    }
}

/// A controlled single-line text input declaration.
pub struct TextFieldView {
    pub(super) value: String,
    pub(super) placeholder: String,
    pub(super) prefix: Option<String>,
    pub(super) suffix: Option<String>,
    pub(super) clearable: bool,
    pub(super) invalid: bool,
    pub(super) password: bool,
    pub(super) allow_reveal: bool,
    pub(super) underline: bool,
    pub(super) change_action_id: Option<String>,
    pub(super) submit_action_id: Option<String>,
    pub(super) on_change: Option<Box<dyn FnMut(String)>>,
    pub(super) on_submit: Option<Box<dyn FnMut()>>,
}

impl TextFieldView {
    pub fn new(value: impl Into<String>, placeholder: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            placeholder: placeholder.into(),
            prefix: None,
            suffix: None,
            clearable: false,
            invalid: false,
            password: false,
            allow_reveal: false,
            underline: false,
            change_action_id: None,
            submit_action_id: None,
            on_change: None,
            on_submit: None,
        }
    }

    /// Marks the field value as invalid, using the theme's error color.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Masks the displayed value and exposes a password-specific accessibility role.
    pub fn password(mut self, password: bool) -> Self {
        self.password = password;
        self
    }

    /// Adds an inline control for temporarily revealing a password value.
    pub fn allow_reveal(mut self, allow_reveal: bool) -> Self {
        self.allow_reveal = allow_reveal;
        self
    }

    /// Uses a flat, bottom-rule-only appearance for inline filter fields.
    pub fn underline(mut self, underline: bool) -> Self {
        self.underline = underline;
        self
    }

    /// Shows fixed text inside the leading edge of the input, such as a URL scheme.
    pub fn prefix(mut self, text: impl Into<String>) -> Self {
        self.prefix = Some(text.into());
        self
    }

    /// Shows fixed text inside the trailing edge of the input, such as a unit.
    pub fn suffix(mut self, text: impl Into<String>) -> Self {
        self.suffix = Some(text.into());
        self
    }

    /// Adds an inline clear button while the field contains text.
    pub fn clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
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
}

impl From<TextFieldView> for View {
    fn from(field: TextFieldView) -> Self {
        Self::TextField(field)
    }
}

/// A controlled multiline text editor declaration.
pub struct TextAreaView {
    pub(super) value: String,
    pub(super) placeholder: String,
    pub(super) height: u32,
    pub(super) change_action_id: Option<String>,
    pub(super) submit_action_id: Option<String>,
    pub(super) on_change: Option<Box<dyn FnMut(String)>>,
    pub(super) on_submit: Option<Box<dyn FnMut()>>,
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
        }
    }

    pub fn height(mut self, height: u32) -> Self {
        self.height = height;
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
    pub(super) value: f32,
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) step: Option<f32>,
    pub(super) disabled: bool,
    pub(super) action_id: Option<String>,
    pub(super) on_change: Option<Box<dyn FnMut(f32)>>,
}

/// Numeric text entry and pointer scrubbing presented as one control.
pub struct DragValueView {
    pub(super) value: f32,
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) action_id: Option<String>,
    pub(super) on_change: Option<Box<dyn FnMut(f32)>>,
}

/// A controlled single-selection menu. Values are stable IDs; labels are presentation text.
pub struct SelectView {
    pub(super) selected: String,
    pub(super) options: Vec<SelectOption>,
    pub(super) disabled: bool,
    pub(super) searchable: bool,
    pub(super) action_id: Option<String>,
    pub(super) on_change: Option<Box<dyn FnMut(String)>>,
}

/// A two-pane layout whose divider can be resized by the user.
pub struct SplitPaneView {
    pub(super) axis: StackAxis,
    pub(super) ratio: f32,
    pub(super) animation: Option<AnimationSpec>,
    pub(super) action_id: Option<String>,
    pub(super) on_change: Option<Box<dyn FnMut(f32)>>,
    pub(super) first: Box<View>,
    pub(super) second: Box<View>,
}

/// A subtree opacity value with optional target-change animation.
pub struct OpacityView {
    pub(super) opacity: f32,
    pub(super) animation: Option<AnimationSpec>,
    pub(super) child: Box<View>,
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
            initial_opacity: None,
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
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_separator: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ContextMenuItem>,
}

impl ContextMenuItem {
    pub fn new(action_id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            action_id: action_id.into(),
            label: label.into(),
            disabled: false,
            is_separator: false,
            children: Vec::new(),
        }
    }

    /// Creates a submenu entry. Activating it opens the nested items instead
    /// of emitting an action for the parent label.
    pub fn submenu(
        label: impl Into<String>,
        children: impl IntoIterator<Item = ContextMenuItem>,
    ) -> Self {
        Self {
            action_id: "__submenu__".to_owned(),
            label: label.into(),
            disabled: false,
            is_separator: false,
            children: children.into_iter().collect(),
        }
    }

    /// Adds a visual and non-interactive separator between menu commands.
    pub fn separator() -> Self {
        Self {
            // Keep the serialized record valid for existing hosts/schemas;
            // renderers ignore these placeholders when `is_separator` is set.
            action_id: "__separator__".to_owned(),
            label: " ".to_owned(),
            disabled: true,
            is_separator: true,
            children: Vec::new(),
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
    /// Adds an inline case-insensitive filter to the expanded option menu.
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

impl SliderView {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            min,
            max,
            step: None,
            disabled: false,
            action_id: None,
            on_change: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Snaps pointer and keyboard changes to increments measured from `min`.
    /// Values at the range endpoint remain reachable even when the range is
    /// not an exact multiple of the increment.
    pub fn step(mut self, step: f32) -> Self {
        self.step = Some(step);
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

/// Shared snapping rule for construction and live pointer/keyboard updates.
/// Arithmetic widens to f64 so valid finite f32 endpoints cannot overflow while
/// computing the range or the nearest step.
pub(crate) fn snap_slider_value(value: f32, min: f32, max: f32, step: Option<f32>) -> f32 {
    let Some(step) = step.filter(|step| step.is_finite() && *step > 0.0) else {
        return value.clamp(min, max);
    };
    if value <= min || value >= max {
        return value.clamp(min, max);
    }
    let min64 = f64::from(min);
    let step64 = f64::from(step);
    let snapped = min64 + ((f64::from(value) - min64) / step64).round() * step64;
    (snapped as f32).clamp(min, max)
}

impl DragValueView {
    pub fn new(value: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            min,
            max,
            action_id: None,
            on_change: None,
        }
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
        use std::{cell::RefCell, rc::Rc};

        let callback = Rc::new(RefCell::new(field.on_change.take()));
        let text_callback = Rc::clone(&callback);
        let slider_callback = Rc::clone(&callback);
        let min = field.min;
        let max = field.max;
        let mut text = TextFieldView::new(field.value.to_string(), "").on_change(move |text| {
            let Ok(value) = text.trim().parse::<f32>() else {
                return;
            };
            if value.is_finite()
                && let Some(callback) = text_callback.borrow_mut().as_mut()
            {
                callback(value.clamp(min, max));
            }
        });
        let mut slider =
            SliderView::new(field.value, field.min, field.max).on_change(move |value| {
                if let Some(callback) = slider_callback.borrow_mut().as_mut() {
                    callback(value);
                }
            });
        if let Some(action_id) = field.action_id {
            text = text.change_action_id(action_id.clone());
            slider = slider.action_id(action_id);
        }
        View::HStack(vec![
            View::TextField(text).frame(Some(96), None),
            View::Slider(slider).frame(Some(144), None),
        ])
    }
}

impl From<SliderView> for View {
    fn from(slider: SliderView) -> Self {
        Self::Slider(slider)
    }
}
