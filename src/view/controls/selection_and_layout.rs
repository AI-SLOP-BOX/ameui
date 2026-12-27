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
    pub(crate) placeholder: Option<String>,
    pub(crate) clearable: bool,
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
            placeholder: None,
            clearable: false,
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
    /// Sets placeholder text displayed when no option is selected (`selected` is empty).
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        self.placeholder = (!text.trim().is_empty()).then_some(text);
        self
    }
    /// Enables opting into clearing the current selection back to an empty value.
    pub fn clearable(mut self, clearable: bool) -> Self {
        self.clearable = clearable;
        self
    }
    /// Returns `true` when the select intentionally holds no selected option ID.
    #[must_use]
    pub fn is_empty_selection(&self) -> bool {
        self.selected.is_empty()
    }
    /// Returns the active display label, falling back to `placeholder` when empty.
    #[must_use]
    pub fn display_label(&self) -> Option<&str> {
        if self.selected.is_empty() {
            return self.placeholder.as_deref();
        }
        self.options
            .iter()
            .find(|option| option.id == self.selected)
            .map(|option| option.label.as_str())
    }
    /// Validates a candidate selection ID without silently falling back to the first option.
    #[must_use]
    pub fn resolve_selection<'a>(&self, candidate: &'a str) -> Option<&'a str> {
        if self.disabled {
            return None;
        }
        if candidate.is_empty() {
            return self.clearable.then_some("");
        }
        self.options
            .iter()
            .find(|option| option.id == candidate && !option.disabled)
            .map(|_| candidate)
    }
    /// Returns `true` when the user can currently clear a non-empty selection.
    #[must_use]
    pub fn can_clear(&self) -> bool {
        !self.disabled && self.clearable && !self.selected.is_empty()
    }
    /// Returns enabled options eligible for interactive selection or typeahead.
    #[must_use]
    pub fn enabled_options(&self) -> Vec<&SelectOption> {
        self.options
            .iter()
            .filter(|option| !option.disabled)
            .collect()
    }
    /// Returns a human-readable state description for empty or unavailable selections.
    #[must_use]
    pub fn state_description(&self) -> Option<&str> {
        if self.selected.is_empty() {
            return self.placeholder.as_deref();
        }
        self.options
            .iter()
            .find(|option| option.id == self.selected && option.disabled)
            .map(|_| "Selected option unavailable")
    }
    /// Clears the selection to empty when `clearable` is enabled and control is active.
    pub fn clear_selection(&mut self) -> bool {
        if !self.can_clear() {
            return false;
        }
        self.selected.clear();
        true
    }
    /// Selects `id` when valid and enabled (or clears when `clearable` and `id` is empty).
    pub fn select_option(&mut self, id: &str) -> bool {
        let Some(resolved) = self.resolve_selection(id).map(str::to_owned) else {
            return false;
        };
        self.selected = resolved;
        true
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_view_supports_placeholder_and_clearable_state() {
        let select = SelectView::new("", [SelectOption::new("a", "Alpha")])
            .placeholder("Choose an option")
            .clearable(true);
        assert!(select.is_empty_selection());
        assert_eq!(select.display_label(), Some("Choose an option"));
        assert!(select.clearable);

        let selected =
            SelectView::new("a", [SelectOption::new("a", "Alpha")]).placeholder("Choose an option");
        assert!(!selected.is_empty_selection());
        assert_eq!(selected.display_label(), Some("Alpha"));
        assert!(!selected.clearable);
        assert_eq!(select.resolve_selection(""), Some(""));
        assert_eq!(select.resolve_selection("a"), Some("a"));
        assert_eq!(select.resolve_selection("missing"), None);
        assert_eq!(selected.resolve_selection(""), None);
        assert!(!select.can_clear());
        let clearable_selected = SelectView::new(
            "a",
            [
                SelectOption::new("a", "Alpha"),
                SelectOption::new("b", "Beta").disabled(true),
            ],
        )
        .clearable(true);
        assert!(clearable_selected.can_clear());
        assert_eq!(clearable_selected.enabled_options().len(), 1);
        assert_eq!(select.state_description(), Some("Choose an option"));
        let disabled_selected =
            SelectView::new("b", [SelectOption::new("b", "Beta").disabled(true)]);
        assert_eq!(
            disabled_selected.state_description(),
            Some("Selected option unavailable")
        );
        let mut mutable = SelectView::new(
            "a",
            [
                SelectOption::new("a", "Alpha"),
                SelectOption::new("b", "Beta").disabled(true),
            ],
        )
        .clearable(true);
        assert!(!mutable.select_option("b"));
        assert!(mutable.clear_selection());
        assert!(mutable.is_empty_selection());
        assert!(mutable.select_option("a"));
        assert_eq!(mutable.selected, "a");
    }
}

impl SelectView {
    /// Moves selection forward to the next enabled option, wrapping around.
    pub fn select_next_enabled(&mut self) -> bool {
        if self.disabled || self.options.is_empty() {
            return false;
        }
        let len = self.options.len();
        let start = self
            .options
            .iter()
            .position(|opt| opt.id == self.selected)
            .map_or(0, |i| (i + 1) % len);
        for offset in 0..len {
            let idx = (start + offset) % len;
            if !self.options[idx].disabled {
                self.selected = self.options[idx].id.clone();
                return true;
            }
        }
        false
    }

    /// Moves selection backward to the previous enabled option, wrapping around.
    pub fn select_prev_enabled(&mut self) -> bool {
        if self.disabled || self.options.is_empty() {
            return false;
        }
        let len = self.options.len();
        let start = self
            .options
            .iter()
            .position(|opt| opt.id == self.selected)
            .map_or(len - 1, |i| (i + len - 1) % len);
        for offset in 0..len {
            let idx = (start + len - offset) % len;
            if !self.options[idx].disabled {
                self.selected = self.options[idx].id.clone();
                return true;
            }
        }
        false
    }

    /// Selects the first enabled option (Home key behavior).
    pub fn select_first_enabled(&mut self) -> bool {
        if self.disabled {
            return false;
        }
        let Some(opt) = self.options.iter().find(|opt| !opt.disabled) else {
            return false;
        };
        self.selected = opt.id.clone();
        true
    }

    /// Selects the last enabled option (End key behavior).
    pub fn select_last_enabled(&mut self) -> bool {
        if self.disabled {
            return false;
        }
        let Some(opt) = self.options.iter().rev().find(|opt| !opt.disabled) else {
            return false;
        };
        self.selected = opt.id.clone();
        true
    }

    /// Returns the index of the currently selected option, if present.
    #[must_use]
    pub fn selected_index(&self) -> Option<usize> {
        self.options.iter().position(|opt| opt.id == self.selected)
    }

    /// Selects the first enabled option whose label starts with `prefix` (case-insensitive).
    pub fn select_by_prefix(&mut self, prefix: &str) -> bool {
        if self.disabled {
            return false;
        }
        let needle = prefix.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        let Some(opt) = self
            .options
            .iter()
            .find(|opt| !opt.disabled && opt.label.to_ascii_lowercase().starts_with(&needle))
        else {
            return false;
        };
        self.selected = opt.id.clone();
        true
    }

    /// Cycles to the next enabled option matching `prefix` after the current selection.
    pub fn select_by_prefix_from_current(&mut self, prefix: &str) -> bool {
        if self.disabled || self.options.is_empty() {
            return false;
        }
        let needle = prefix.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return false;
        }
        let len = self.options.len();
        let start = self.selected_index().map_or(0, |i| (i + 1) % len);
        for offset in 0..len {
            let idx = (start + offset) % len;
            let opt = &self.options[idx];
            if !opt.disabled && opt.label.to_ascii_lowercase().starts_with(&needle) {
                self.selected = opt.id.clone();
                return true;
            }
        }
        false
    }

    /// Replaces the dynamic option list without silently falling back to the first option.
    ///
    /// When `clearable` is true and the previously selected ID is no longer present,
    /// `selected` is cleared to `""`; otherwise the existing ID is preserved so callers
    /// can surface an unavailable-selection state explicitly.
    pub fn replace_options(&mut self, options: impl IntoIterator<Item = SelectOption>) {
        self.options = options.into_iter().collect();
        if !self.selected.is_empty()
            && self.clearable
            && !self.options.iter().any(|opt| opt.id == self.selected)
        {
            self.selected.clear();
        }
    }
}

#[cfg(test)]
mod select_nav_enabled_tests {
    use super::*;

    #[test]
    fn select_next_and_prev_skip_disabled_options() {
        let mut view = SelectView::new(
            "",
            vec![
                SelectOption {
                    id: "a".into(),
                    label: "A".into(),
                    disabled: false,
                },
                SelectOption {
                    id: "b".into(),
                    label: "B".into(),
                    disabled: true,
                },
                SelectOption {
                    id: "c".into(),
                    label: "C".into(),
                    disabled: false,
                },
            ],
        );
        assert!(view.select_next_enabled());
        assert_eq!(view.selected, "a");
        assert!(view.select_next_enabled());
        assert_eq!(view.selected, "c");
        assert!(view.select_prev_enabled());
        assert_eq!(view.selected, "a");
    }

    #[test]
    fn select_first_and_last_skip_disabled_edges() {
        let mut view = SelectView::new(
            "",
            vec![
                SelectOption::new("d1", "Disabled 1").disabled(true),
                SelectOption::new("a", "Alpha"),
                SelectOption::new("b", "Beta"),
                SelectOption::new("d2", "Disabled 2").disabled(true),
            ],
        );
        assert!(view.select_first_enabled());
        assert_eq!(view.selected, "a");
        assert!(view.select_last_enabled());
        assert_eq!(view.selected, "b");
    }

    #[test]
    fn select_by_prefix_and_selected_index_respect_disabled_state() {
        let mut view = SelectView::new(
            "",
            vec![
                SelectOption::new("ap_off", "Apple").disabled(true),
                SelectOption::new("ap_on", "Apricot"),
                SelectOption::new("ba", "Banana"),
            ],
        );
        assert_eq!(view.selected_index(), None);
        assert!(!view.select_by_prefix("   "));
        assert!(!view.select_by_prefix("zz"));
        assert!(view.select_by_prefix("ap"));
        assert_eq!(view.selected, "ap_on");
        assert_eq!(view.selected_index(), Some(1));
        let mut disabled_view = view.disabled(true);
        assert!(!disabled_view.select_by_prefix("ba"));
        assert_eq!(disabled_view.selected, "ap_on");
    }

    #[test]
    fn select_by_prefix_from_current_cycles_enabled_matches() {
        let mut view = SelectView::new(
            "a1",
            vec![
                SelectOption::new("a1", "Alpha One"),
                SelectOption::new("a_off", "Alpha Disabled").disabled(true),
                SelectOption::new("a2", "Alpha Two"),
                SelectOption::new("b1", "Beta"),
            ],
        );
        assert!(view.select_by_prefix_from_current("al"));
        assert_eq!(view.selected, "a2");
        assert!(view.select_by_prefix_from_current("AL"));
        assert_eq!(view.selected, "a1");
        assert!(!view.select_by_prefix_from_current("zz"));
    }

    #[test]
    fn dynamic_option_updates_handle_empty_and_clearable_vs_required() {
        let mut optional = SelectView::new("a", vec![SelectOption::new("a", "Alpha")])
            .placeholder("Choose an option")
            .clearable(true);
        optional.replace_options(vec![]);
        assert!(optional.is_empty_selection());
        assert_eq!(optional.display_label(), Some("Choose an option"));
        assert!(!optional.select_next_enabled());
        assert!(!optional.select_first_enabled());

        let mut required = SelectView::new("a", vec![SelectOption::new("a", "Alpha")]);
        required.replace_options(vec![SelectOption::new("b", "Beta")]);
        // Required select does not silently fall back to "b".
        assert_eq!(required.selected, "a");
        assert!(!required.can_clear());
    }
}
