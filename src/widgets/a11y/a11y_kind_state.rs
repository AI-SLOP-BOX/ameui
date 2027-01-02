use super::super::*;
use super::a11y_nodes::collect_descendant_text;
use crate::view::{ViewKind, ViewNode};
use accesskit::{Action, Node, Toggled};

pub(super) fn resolve_accessibility_label(
    view: &ViewNode,
    explicit_name: Option<&str>,
    fallback_name: Option<&str>,
    inherited_name: Option<&str>,
) -> Option<String> {
    let kind_label = match &view.kind {
        ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::TextWeighted { text, .. } => Some(text.clone()),
        ViewKind::Markdown { spans } => Some(markdown_plain_text(spans)),
        ViewKind::Button {
            label,
            tooltip,
            icon_name,
            ..
        } => {
            if !label.trim().is_empty() {
                Some(label.clone())
            } else {
                collect_descendant_text(&view.children)
                    .or_else(|| tooltip.clone().filter(|s| !s.trim().is_empty()))
                    .or_else(|| icon_name.clone().filter(|s| !s.trim().is_empty()))
            }
        }
        ViewKind::Checkbox { label, .. } | ViewKind::Switch { label, .. } => Some(label.clone()),
        ViewKind::Knob { name, .. } => Some(name.clone()),
        ViewKind::PieMenu { items, .. } => {
            items.first().map(|first| format!("Pie menu: {first}"))
        }
        ViewKind::TextField { placeholder, .. } | ViewKind::TextArea { placeholder, .. } => {
            Some(placeholder.clone())
        }
        ViewKind::Select {
            selected, options, ..
        } => options
            .iter()
            .find(|option| &option.id == selected)
            .map(|option| option.label.clone()),
        ViewKind::SelectionItem { key, .. } => Some(key.clone()),
        ViewKind::CommandPalette { placeholder, .. } => placeholder
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| Some("Command palette".to_owned())),
        _ => None,
    }
    .filter(|s| !s.trim().is_empty());

    explicit_name
        .map(str::to_owned)
        .or(kind_label)
        .or_else(|| inherited_name.map(str::to_owned))
        .or_else(|| fallback_name.map(str::to_owned))
        .or_else(|| fallback_control_name(&view.kind).map(str::to_owned))
}

pub(super) fn apply_kind_accessibility_state(kind: &ViewKind, node: &mut Node) {
    match kind {
        ViewKind::Button {
            disabled, selected, ..
        } => {
            if *disabled {
                node.set_disabled();
            }
            if *selected {
                node.set_selected(true);
            }
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::Switch {
            checked, disabled, ..
        } => {
            if *disabled {
                node.set_disabled();
            }
            node.set_toggled(Toggled::from(*checked));
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::Checkbox {
            checked,
            indeterminate,
            disabled,
            ..
        } => {
            if *disabled {
                node.set_disabled();
            }
            node.set_toggled(if *indeterminate {
                Toggled::Mixed
            } else {
                Toggled::from(*checked)
            });
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::TextField {
            value,
            password,
            disabled,
            read_only,
            ..
        } => {
            node.set_value(if *password {
                mask_password_value(value)
            } else {
                value.clone()
            });
            if *disabled {
                node.set_disabled();
            }
            if *read_only {
                node.set_read_only();
                node.set_description("Read-only".to_owned());
            }
            if !*disabled {
                node.add_action(Action::Focus);
                if text_editor_allows_set_value(*disabled, *read_only) {
                    node.add_action(Action::SetValue);
                }
            }
        }
        ViewKind::TextArea {
            value, read_only, ..
        } => {
            node.set_value(value.clone());
            if *read_only {
                node.set_read_only();
                node.set_description("Read-only".to_owned());
            }
            node.add_action(Action::Focus);
            if text_editor_allows_set_value(false, *read_only) {
                node.add_action(Action::SetValue);
            }
        }
        ViewKind::ColorPicker { color, .. } => {
            node.set_value(color.as_str());
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::Stepper {
            value,
            min,
            max,
            disabled,
            ..
        } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(f64::from(*min));
            node.set_max_numeric_value(f64::from(*max));
            if *disabled {
                node.set_disabled();
            } else {
                node.add_action(Action::Focus);
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
            }
        }
        ViewKind::Knob {
            value,
            min,
            max,
            disabled,
            ..
        } => {
            if value.is_finite() && min.is_finite() && max.is_finite() {
                let (lo, hi) = ((*min).min(*max), (*min).max(*max));
                node.set_numeric_value(value.clamp(lo, hi));
                node.set_min_numeric_value(lo);
                node.set_max_numeric_value(hi);
            }
            if *disabled {
                node.set_disabled();
            } else {
                node.add_action(Action::Focus);
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
            }
        }
        ViewKind::Timeline {
            playhead,
            duration,
            disabled,
            ..
        } => {
            let duration = if duration.is_finite() {
                duration.max(0.0)
            } else {
                0.0
            };
            let playhead = if playhead.is_finite() {
                playhead.clamp(0.0, duration)
            } else {
                0.0
            };
            node.set_numeric_value(playhead);
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(duration);
            if *disabled {
                node.set_disabled();
            } else {
                node.add_action(Action::Focus);
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
            }
        }
        ViewKind::SplitPane { ratio, .. } => {
            let ratio = if ratio.is_finite() {
                f64::from(*ratio).clamp(0.0, 1.0)
            } else {
                0.0
            };
            node.set_numeric_value(ratio);
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(1.0);
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::Pagination {
            page, total_pages, ..
        } => {
            node.set_value(format!("{page} / {total_pages}"));
            node.set_numeric_value(*page as f64);
            node.set_min_numeric_value(1.0);
            node.set_max_numeric_value((*total_pages).max(1) as f64);
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::GradientPicker { angle, stops, .. } => {
            node.set_value(format!("{angle}°, {} stops", stops.len()));
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::CurveEditor { points, .. } => {
            let summary = points
                .iter()
                .map(|p| format!("({:.2},{:.2})", p.x, p.y))
                .collect::<Vec<_>>()
                .join(", ");
            node.set_value(summary);
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::FontPicker { selected, .. } => {
            node.set_value(selected.as_str());
            node.add_action(Action::Focus);
            node.add_action(Action::Increment);
            node.add_action(Action::Decrement);
        }
        ViewKind::Slider {
            value,
            min,
            max,
            disabled,
            ..
        } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(f64::from(*min));
            node.set_max_numeric_value(f64::from(*max));
            if *disabled {
                node.set_disabled();
            }
            if !disabled {
                node.add_action(Action::Focus);
                node.add_action(Action::Increment);
                node.add_action(Action::Decrement);
            }
        }
        ViewKind::Select {
            selected,
            options,
            disabled,
            ..
        } => {
            let selected_option = options.iter().find(|option| &option.id == selected);
            if let Some(option) = selected_option {
                node.set_value(option.label.clone());
            }
            let selected_option_disabled = selected_option.is_some_and(|option| option.disabled);
            if selected_option_disabled {
                node.set_description("Selected option unavailable".to_owned());
            } else if !options.is_empty() && options.iter().all(|option| option.disabled) {
                node.set_description("No options available".to_owned());
            } else if selected.is_empty() {
                node.set_description("No selection".to_owned());
            }
            if *disabled {
                node.set_disabled();
            }
            if !disabled {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::SelectionItem { selected, .. } => {
            node.set_selected(*selected);
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        }
        ViewKind::AccessibleHitArea { action_id } => {
            if action_id.is_some() {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::ProgressBar { value } => {
            node.set_numeric_value(f64::from(*value));
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(100.0);
        }
        _ => {}
    }
}

fn fallback_control_name(kind: &ViewKind) -> Option<&'static str> {
    match kind {
        ViewKind::Stepper { .. } => Some("Stepper"),
        ViewKind::Timeline { .. } => Some("Timeline"),
        ViewKind::SplitPane { .. } => Some("Split pane"),
        ViewKind::Pagination { .. } => Some("Pagination"),
        ViewKind::GradientPicker { .. } => Some("Gradient Picker"),
        ViewKind::CurveEditor { .. } => Some("Curve Editor"),
        ViewKind::Select { .. } => Some("Select"),
        ViewKind::FontPicker { .. } => Some("Font Picker"),
        _ => None,
    }
}

pub(crate) const fn text_editor_allows_set_value(disabled: bool, read_only: bool) -> bool {
    !disabled && !read_only
}

#[cfg(test)]
mod text_editor_policy_tests {
    use super::text_editor_allows_set_value;

    #[test]
    fn set_value_requires_enabled_and_writable_editor() {
        assert!(text_editor_allows_set_value(false, false));
        assert!(!text_editor_allows_set_value(true, false));
        assert!(!text_editor_allows_set_value(false, true));
        assert!(!text_editor_allows_set_value(true, true));
    }
}

#[cfg(test)]
mod color_picker_a11y_tests {
    use super::*;

    #[test]
    fn color_picker_a11y_node_offers_focus_and_step_actions_without_action_id() {
        // A Rust-API ColorPicker with only `on_change` still joins the Tab
        // order and arrow-key handler, so its a11y node must be focusable and
        // adjustable even without an `action_id`.
        let kind = crate::view::ViewKind::ColorPicker {
            color: "#336699".to_owned(),
            action_id: None,
        };
        let mut node = accesskit::Node::new(accesskit::Role::Slider);
        apply_kind_accessibility_state(&kind, &mut node);
        assert!(node.supports_action(accesskit::Action::Focus));
        assert!(node.supports_action(accesskit::Action::Increment));
        assert!(node.supports_action(accesskit::Action::Decrement));
        assert_eq!(node.value(), Some("#336699"));
    }

    #[test]
    fn color_picker_step_changes_value_channel_and_clamps() {
        let brighter = crate::widgets::WidgetRenderer::step_color_picker_color("#336699", true)
            .expect("increment changes brightness");
        assert_ne!(brighter, "#336699");
        let darker = crate::widgets::WidgetRenderer::step_color_picker_color("#336699", false)
            .expect("decrement changes brightness");
        assert_ne!(darker, "#336699");
        assert!(
            crate::widgets::WidgetRenderer::step_color_picker_color("#000000", false).is_none()
        );
    }
}
