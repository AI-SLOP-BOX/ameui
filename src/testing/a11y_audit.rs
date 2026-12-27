use super::{App, UiTestHarness};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct A11yNodeSummary {
    pub role: String,
    pub label: Option<String>,
    pub value: Option<String>,
    pub interactive: bool,
    pub has_label: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct A11yAuditReport {
    pub total_nodes: usize,
    pub interactive_nodes: usize,
    pub unlabeled_interactive_count: usize,
    pub disabled_or_hidden_count: usize,
    pub unlabeled_roles: Vec<String>,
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

impl<A: App> UiTestHarness<A> {
    /// Inspects the AccessKit accessibility tree for this harness, verifying
    /// that every interactive node exposes a non-empty accessible label.
    pub fn audit_accessibility(&mut self) -> A11yAuditReport {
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
        let mut nodes = Vec::with_capacity(update.nodes.len());
        let mut interactive_nodes = 0usize;
        let mut disabled_or_hidden_count = 0usize;
        let mut unlabeled_roles = Vec::new();
        for (_, node) in &update.nodes {
            let role = node.role();
            let interactive = is_interactive_role(role);
            let label = node.label().map(str::to_owned);
            let has_label = label.as_deref().is_some_and(|s| !s.trim().is_empty());
            if interactive {
                if node.is_disabled() || node.is_hidden() {
                    disabled_or_hidden_count += 1;
                } else {
                    interactive_nodes += 1;
                    if !has_label {
                        unlabeled_roles.push(format!("{role:?}"));
                    }
                }
            }
            nodes.push(A11yNodeSummary {
                role: format!("{role:?}"),
                label,
                value: node.value().map(str::to_owned),
                interactive,
                has_label,
            });
        }
        A11yAuditReport {
            total_nodes: nodes.len(),
            interactive_nodes,
            disabled_or_hidden_count,
            unlabeled_interactive_count: unlabeled_roles.len(),
            unlabeled_roles,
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
