use super::{App, UiTestHarness};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct A11yNodeSummary {
    pub id: u64,
    pub role: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub description: Option<String>,
    pub interactive: bool,
    pub has_label: bool,
    pub disabled: bool,
    pub hidden: bool,
    pub focusable: bool,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub level: Option<u32>,
    pub row_index: Option<u32>,
    pub column_index: Option<u32>,
    pub row_count: Option<u32>,
    pub column_count: Option<u32>,
    pub live: Option<String>,
    pub actions: Vec<String>,
    pub custom_actions: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct A11yAuditReport {
    pub total_nodes: usize,
    pub interactive_nodes: usize,
    pub unlabeled_interactive_count: usize,
    pub disabled_or_hidden_count: usize,
    pub unlabeled_roles: Vec<String>,
    pub focus: Option<u64>,
    pub nodes: Vec<A11yNodeSummary>,
}

fn is_interactive_role(role: accesskit::Role) -> bool {
    matches!(
        role,
        accesskit::Role::Button
            | accesskit::Role::CheckBox
            | accesskit::Role::Switch
            | accesskit::Role::TextInput
            | accesskit::Role::MultilineTextInput
            | accesskit::Role::PasswordInput
            | accesskit::Role::Slider
            | accesskit::Role::ComboBox
            | accesskit::Role::ListItem
            | accesskit::Role::ListBoxOption
            | accesskit::Role::Tab
            | accesskit::Role::RadioButton
            | accesskit::Role::MenuItem
            | accesskit::Role::MenuItemCheckBox
            | accesskit::Role::MenuItemRadio
            | accesskit::Role::Link
            | accesskit::Role::SpinButton
            | accesskit::Role::TreeItem
            | accesskit::Role::DisclosureTriangle
    )
}

fn action_name(action: accesskit::Action) -> &'static str {
    match action {
        accesskit::Action::Click => "click",
        accesskit::Action::Focus => "focus",
        accesskit::Action::Blur => "blur",
        accesskit::Action::Collapse => "collapse",
        accesskit::Action::Expand => "expand",
        accesskit::Action::CustomAction => "custom_action",
        accesskit::Action::Decrement => "decrement",
        accesskit::Action::Increment => "increment",
        accesskit::Action::ShowTooltip => "show_tooltip",
        accesskit::Action::HideTooltip => "hide_tooltip",
        accesskit::Action::ReplaceSelectedText => "replace_selected_text",
        accesskit::Action::ScrollDown => "scroll_down",
        accesskit::Action::ScrollLeft => "scroll_left",
        accesskit::Action::ScrollRight => "scroll_right",
        accesskit::Action::ScrollUp => "scroll_up",
        accesskit::Action::ScrollIntoView => "scroll_into_view",
        accesskit::Action::ScrollToPoint => "scroll_to_point",
        accesskit::Action::SetScrollOffset => "set_scroll_offset",
        accesskit::Action::SetTextSelection => "set_text_selection",
        accesskit::Action::SetSequentialFocusNavigationStartingPoint => {
            "set_sequential_focus_navigation_starting_point"
        }
        accesskit::Action::SetValue => "set_value",
        accesskit::Action::ShowContextMenu => "show_context_menu",
    }
}

const ACTION_PROBES: &[accesskit::Action] = &[
    accesskit::Action::Click,
    accesskit::Action::Focus,
    accesskit::Action::Blur,
    accesskit::Action::Collapse,
    accesskit::Action::Expand,
    accesskit::Action::CustomAction,
    accesskit::Action::Decrement,
    accesskit::Action::Increment,
    accesskit::Action::ShowTooltip,
    accesskit::Action::HideTooltip,
    accesskit::Action::ReplaceSelectedText,
    accesskit::Action::ScrollDown,
    accesskit::Action::ScrollLeft,
    accesskit::Action::ScrollRight,
    accesskit::Action::ScrollUp,
    accesskit::Action::ScrollIntoView,
    accesskit::Action::ScrollToPoint,
    accesskit::Action::SetScrollOffset,
    accesskit::Action::SetTextSelection,
    accesskit::Action::SetSequentialFocusNavigationStartingPoint,
    accesskit::Action::SetValue,
    accesskit::Action::ShowContextMenu,
];

impl<A: App> UiTestHarness<A> {
    /// Builds the current real AccessKit [`TreeUpdate`] for this harness,
    /// enabling accessibility capture for the duration of the call.
    pub fn accessibility_tree_update(&mut self) -> accesskit::TreeUpdate {
        let was_enabled = self.renderer.is_accessibility_enabled();
        if !was_enabled {
            self.renderer.set_accessibility_enabled(true);
            let _ = self.draw_current();
        }
        let mut canvas_items = std::collections::HashMap::new();
        for (canvas_id, _) in self.renderer.canvas_slots() {
            canvas_items.insert(
                canvas_id.clone(),
                self.app.canvas_accessibility_items(canvas_id),
            );
        }
        let update =
            self.renderer
                .accessibility_tree_update(&self.tree, "AmeUI Audit", &canvas_items);
        if !was_enabled {
            self.renderer.set_accessibility_enabled(false);
            let _ = self.draw_current();
        }
        update
    }

    /// Drains live-region announcements produced by the latest accessibility
    /// tree updates.
    pub fn take_a11y_announcements(
        &mut self,
    ) -> Vec<(crate::view::ViewId, crate::a11y_bridge::Announcement)> {
        self.renderer.take_a11y_announcements()
    }

    /// Inspects the AccessKit accessibility tree for this harness, verifying
    /// that every interactive node exposes a non-empty accessible label.
    pub fn audit_accessibility(&mut self) -> A11yAuditReport {
        let update = self.accessibility_tree_update();
        let mut nodes = Vec::with_capacity(update.nodes.len());
        let mut interactive_nodes = 0usize;
        let mut disabled_or_hidden_count = 0usize;
        let mut unlabeled_roles = Vec::new();
        for (id, node) in &update.nodes {
            let role = node.role();
            let interactive = is_interactive_role(role);
            let label = node.label().map(str::to_owned);
            let has_label = label.as_deref().is_some_and(|s| !s.trim().is_empty());
            let disabled = node.is_disabled();
            let hidden = node.is_hidden();
            let actions = ACTION_PROBES
                .iter()
                .copied()
                .filter(|action| node.supports_action(*action))
                .map(|action| action_name(action).to_owned())
                .collect::<Vec<_>>();
            if interactive {
                if disabled || hidden {
                    disabled_or_hidden_count += 1;
                } else {
                    interactive_nodes += 1;
                    if !has_label {
                        unlabeled_roles.push(format!("{role:?}"));
                    }
                }
            }
            nodes.push(A11yNodeSummary {
                id: id.0,
                role: format!("{role:?}"),
                label,
                value: node.value().map(str::to_owned),
                description: node.description().map(str::to_owned),
                interactive,
                has_label,
                disabled,
                hidden,
                focusable: node.supports_action(accesskit::Action::Focus),
                selected: node.is_selected(),
                expanded: node.is_expanded(),
                level: node.level().map(|v| v as u32),
                row_index: node.row_index().map(|v| v as u32),
                column_index: node.column_index().map(|v| v as u32),
                row_count: node.row_count().map(|v| v as u32),
                column_count: node.column_count().map(|v| v as u32),
                live: node.live().map(|live| match live {
                    accesskit::Live::Off => "off".to_owned(),
                    accesskit::Live::Polite => "polite".to_owned(),
                    accesskit::Live::Assertive => "assertive".to_owned(),
                }),
                actions,
                custom_actions: node
                    .custom_actions()
                    .iter()
                    .map(|action| action.description.clone())
                    .collect(),
            });
        }
        A11yAuditReport {
            total_nodes: nodes.len(),
            interactive_nodes,
            disabled_or_hidden_count,
            unlabeled_interactive_count: unlabeled_roles.len(),
            unlabeled_roles,
            focus: Some(update.focus.0).filter(|id| *id != 0),
            nodes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Viewport;
    use crate::view::View;

    #[test]
    fn a11y_audit_detects_labeled_and_unlabeled_interactive_controls() {
        let mut labeled = UiTestHarness::from_view_factory(
            || {
                View::VStack(vec![
                    View::Button(crate::view::ButtonView::new("Save").action_id("save")),
                    View::Text("Hello".to_owned()),
                ])
            },
            Viewport {
                width: 320,
                height: 200,
            },
            1.0,
        )
        .expect("harness");
        let report = labeled.audit_accessibility();
        assert!(report.interactive_nodes >= 1);
        assert_eq!(report.unlabeled_interactive_count, 0);
        let save = report
            .nodes
            .iter()
            .find(|node| node.label.as_deref() == Some("Save"))
            .expect("save button node");
        assert!(save.actions.iter().any(|action| action == "click"));
        assert!(save.actions.iter().any(|action| action == "focus"));
        assert!(save.focusable);

        let mut unlabeled = UiTestHarness::from_view_factory(
            || View::Button(crate::view::ButtonView::new("   ").action_id("blank")),
            Viewport {
                width: 320,
                height: 200,
            },
            1.0,
        )
        .expect("harness");
        let bad_report = unlabeled.audit_accessibility();
        assert_eq!(bad_report.unlabeled_interactive_count, 1);
    }
}
