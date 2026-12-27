use super::super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressEvent {
    pub x: f64,
    pub y: f64,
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
    #[serde(default, skip_serializing_if = "is_false")]
    pub disabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextMenuItem {
    pub action_id: String,
    pub label: String,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub checked: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub separator: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub submenu: Vec<ContextMenuItem>,
}

impl ContextMenuItem {
    pub fn new(action_id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            action_id: action_id.into(),
            label: label.into(),
            disabled: false,
            checked: false,
            separator: false,
            submenu: Vec::new(),
        }
    }

    pub fn separator() -> Self {
        Self {
            action_id: String::new(),
            label: String::new(),
            disabled: true,
            checked: false,
            separator: true,
            submenu: Vec::new(),
        }
    }

    pub fn submenu(label: impl Into<String>, items: Vec<ContextMenuItem>) -> Self {
        Self {
            action_id: String::new(),
            label: label.into(),
            disabled: false,
            checked: false,
            separator: false,
            submenu: items,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

impl SelectOption {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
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

fn is_false(b: &bool) -> bool {
    !*b
}
