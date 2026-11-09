//! Accessibility tree construction for native assistive technologies.

use super::*;
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn accesskit_id(id: ViewId) -> accesskit::NodeId {
    accesskit::NodeId(id.0.saturating_add(1))
}

pub(super) fn append_accessibility_nodes(
    view: &crate::view::ViewNode,
    scale: f32,
    bounds: &HashMap<ViewId, &InspectorNodeBounds>,
    focused_text_selection: Option<(ViewId, usize, usize)>,
    output: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
) {
    append_accessibility_nodes_with_tooltip(
        view,
        scale,
        bounds,
        focused_text_selection,
        output,
        None,
    );
}

fn append_accessibility_nodes_with_tooltip(
    view: &crate::view::ViewNode,
    scale: f32,
    bounds: &HashMap<ViewId, &InspectorNodeBounds>,
    focused_text_selection: Option<(ViewId, usize, usize)>,
    output: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
    inherited_tooltip: Option<&str>,
) {
    use crate::view::{AccessibilityRole, ViewKind};
    use accesskit::{Action, Node, Rect, Role, TextPosition, TextSelection, Toggled};

    if accessibility_subtree_excluded(view) {
        return;
    }

    let tooltip_description = match &view.kind {
        ViewKind::Tooltip { text, .. } => Some(text.as_str()),
        _ => inherited_tooltip,
    };

    let declared_role = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.role);
    let role = declared_role.map_or_else(
        || match &view.kind {
            ViewKind::Text(_)
            | ViewKind::SelectableText(_)
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
            | ViewKind::TextSized { .. }
            | ViewKind::StyledText { .. }
            | ViewKind::Markdown { .. } => Role::Label,
            ViewKind::Button { .. } | ViewKind::ActionCard { .. } | ViewKind::ActionArea { .. } => {
                Role::Button
            }
            ViewKind::Checkbox { .. } => Role::CheckBox,
            ViewKind::RadioButton { .. } => Role::RadioButton,
            ViewKind::Switch { .. } => Role::Switch,
            ViewKind::TextField { password: true, .. } => Role::PasswordInput,
            ViewKind::TextField { .. } => Role::TextInput,
            ViewKind::TextArea { .. } => Role::MultilineTextInput,
            ViewKind::Slider { .. } => Role::Slider,
            ViewKind::Select { .. } => Role::ComboBox,
            ViewKind::ProgressBar { .. } | ViewKind::Spinner { .. } => Role::ProgressIndicator,
            ViewKind::NotificationToast { .. } => Role::Status,
            ViewKind::Svg { .. } | ViewKind::Image { .. } | ViewKind::AssetImage { .. } => {
                Role::Image
            }
            _ => Role::GenericContainer,
        },
        |role| match role {
            AccessibilityRole::Group => Role::GenericContainer,
            AccessibilityRole::Heading => Role::Heading,
            AccessibilityRole::Button => Role::Button,
            AccessibilityRole::Table => Role::Table,
            AccessibilityRole::RowGroup => Role::RowGroup,
            AccessibilityRole::Row => Role::Row,
            AccessibilityRole::ColumnHeader => Role::ColumnHeader,
            AccessibilityRole::Cell => Role::Cell,
            AccessibilityRole::Tree => Role::Tree,
            AccessibilityRole::TreeItem => Role::TreeItem,
            AccessibilityRole::Checkbox => Role::CheckBox,
            AccessibilityRole::RadioButton => Role::RadioButton,
            AccessibilityRole::TextField => Role::TextInput,
            AccessibilityRole::TextArea => Role::MultilineTextInput,
            AccessibilityRole::Slider => Role::Slider,
            AccessibilityRole::Select => Role::ComboBox,
            AccessibilityRole::Image => Role::Image,
            AccessibilityRole::Status => Role::Status,
        },
    );
    let mut node = Node::new(role);
    let declared_live = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.live)
        .map(|live| match live {
            crate::view::AccessibilityLive::Off => accesskit::Live::Off,
            crate::view::AccessibilityLive::Polite => accesskit::Live::Polite,
            crate::view::AccessibilityLive::Assertive => accesskit::Live::Assertive,
        });
    if let Some(live) = declared_live.or_else(|| {
        // A status role is a non-interruptive announcement surface. Without
        // the live-region property, dynamic status text can remain silent.
        (role == Role::Status).then_some(accesskit::Live::Polite)
    }) {
        node.set_live(live);
    }
    if let Some(properties) = &view.accessibility {
        if let Some(expanded) = properties.expanded {
            node.set_expanded(expanded);
        }
        if let Some(selected) = properties.selected {
            node.set_selected(selected);
        }
        if let Some(level) = properties.level {
            node.set_level(level as usize);
        }
        if role == Role::TreeItem
            && let Some(expanded) = properties.expanded
        {
            node.add_action(if expanded {
                Action::Collapse
            } else {
                Action::Expand
            });
        }
    }
    let position = bounds.get(&view.id).copied();
    let logical_rect = position.map_or((0.0, 0.0, 0.0, 0.0), |position| {
        if position.is_clipped {
            (
                position.clip_x,
                position.clip_y,
                position.clip_width,
                position.clip_height,
            )
        } else {
            (position.x, position.y, position.width, position.height)
        }
    });
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (x, y, width, height) = logical_rect;
    let physical = |value: f32| {
        let value = value * scale;
        if value.is_finite() {
            f64::from(value)
        } else {
            0.0
        }
    };
    node.set_bounds(Rect {
        x0: physical(x),
        y0: physical(y),
        x1: physical(x + width),
        y1: physical(y + height),
    });
    let accessible_children = accessibility_children(view, bounds);
    node.set_children(
        accessible_children
            .iter()
            .filter(|child| !accessibility_subtree_excluded(child))
            .map(|child| accesskit_id(child.id))
            .collect::<Vec<_>>(),
    );

    let explicit_name = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.name.clone());
    let label = match &view.kind {
        ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::StyledText { text, .. } => Some(text.clone()),
        ViewKind::Markdown { spans } => Some(markdown_plain_text(spans)),
        ViewKind::Button { label, .. }
        | ViewKind::Checkbox { label, .. }
        | ViewKind::RadioButton { label, .. } => Some(label.clone()),
        ViewKind::ActionCard { label, .. } => Some(label.clone()),
        ViewKind::ActionArea { label, .. } => Some(label.clone()),
        ViewKind::TextField { placeholder, .. } | ViewKind::TextArea { placeholder, .. } => {
            Some(placeholder.clone())
        }
        ViewKind::Select {
            selected, options, ..
        } => options
            .iter()
            .find(|option| &option.id == selected)
            .map(|option| option.label.clone()),
        ViewKind::NotificationToast { message, .. } => message.clone(),
        ViewKind::SelectionItem { key, .. } => Some(key.clone()),
        _ => None,
    };
    if let Some(label) = explicit_name.or(label) {
        node.set_label(label);
    }
    let explicit_description = view
        .accessibility
        .as_ref()
        .and_then(|properties| properties.description.as_deref());
    let node_tooltip_description =
        tooltip_description.filter(|_| accessibility_kind_is_focusable(&view.kind));
    let description = match (explicit_description, node_tooltip_description) {
        (Some(explicit), Some(tooltip)) if explicit != tooltip => {
            Some(format!("{explicit}. {tooltip}"))
        }
        (Some(explicit), _) => Some(explicit.to_owned()),
        (None, Some(tooltip)) => Some(tooltip.to_owned()),
        (None, None) => None,
    };
    if let Some(description) = description {
        node.set_description(description);
    }

    match &view.kind {
        ViewKind::Button {
            disabled,
            loading,
            selected,
            ..
        } => {
            // Busy controls must expose the same non-interactive state to
            // assistive technology as they do to pointer and keyboard input.
            if *disabled || *loading {
                node.set_disabled();
            }
            if *selected {
                node.set_selected(true);
            }
            if !disabled && !loading {
                node.add_action(Action::Click);
                node.add_action(Action::Focus);
            }
        }
        ViewKind::ActionCard { .. } => {
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
        }
        ViewKind::ActionArea { disabled, .. } => {
            if *disabled {
                node.set_disabled();
            } else {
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
        ViewKind::TextField { value, .. } | ViewKind::TextArea { value, .. } => {
            let is_password = matches!(&view.kind, ViewKind::TextField { password: true, .. });
            let accessible_value = if is_password {
                mask_password_text(value)
            } else {
                value.clone()
            };
            node.set_value(accessible_value.clone());
            node.add_action(Action::Focus);
            node.add_action(Action::SetValue);
            node.add_action(Action::SetTextSelection);
            let text_run_id = accesskit_text_run_id(view.id);
            let mut text_run = Node::new(Role::TextRun);
            text_run.set_value(accessible_value.clone());
            let character_lengths = accesskit_character_lengths(&accessible_value);
            text_run.set_character_lengths(character_lengths.clone());
            text_run.set_bounds(Rect {
                x0: physical(x),
                y0: physical(y),
                x1: physical(x + width),
                y1: physical(y + height),
            });
            if let Some((focused_id, anchor, focus)) = focused_text_selection
                && focused_id == view.id
            {
                node.set_text_selection(TextSelection {
                    anchor: TextPosition {
                        node: text_run_id,
                        character_index: byte_offset_to_accesskit_character_index(
                            &character_lengths,
                            if is_password {
                                mask_password_offset(value, anchor)
                            } else {
                                anchor
                            },
                        ),
                    },
                    focus: TextPosition {
                        node: text_run_id,
                        character_index: byte_offset_to_accesskit_character_index(
                            &character_lengths,
                            if is_password {
                                mask_password_offset(value, focus)
                            } else {
                                focus
                            },
                        ),
                    },
                });
            }
            let mut children = vec![text_run_id];
            children.extend(
                view.children
                    .iter()
                    .filter(|child| !accessibility_subtree_excluded(child))
                    .map(|child| accesskit_id(child.id)),
            );
            node.set_children(children);
            output.push((accesskit_id(view.id), node));
            output.push((text_run_id, text_run));
            for child in &view.children {
                if !accessibility_subtree_excluded(child) {
                    append_accessibility_nodes_with_tooltip(
                        child,
                        scale,
                        bounds,
                        focused_text_selection,
                        output,
                        tooltip_description,
                    );
                }
            }
            return;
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
            selected, disabled, ..
        } => {
            node.set_value(selected.clone());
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
        ViewKind::RadioButton {
            selected, disabled, ..
        } => {
            node.set_selected(*selected);
            if *disabled {
                node.set_disabled();
            } else {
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

    output.push((accesskit_id(view.id), node));
    for child in accessible_children {
        if !accessibility_subtree_excluded(child) {
            append_accessibility_nodes_with_tooltip(
                child,
                scale,
                bounds,
                focused_text_selection,
                output,
                tooltip_description,
            );
        }
    }
}

fn accessibility_children<'a>(
    view: &'a crate::view::ViewNode,
    bounds: &HashMap<ViewId, &InspectorNodeBounds>,
) -> Vec<&'a crate::view::ViewNode> {
    if let crate::view::ViewKind::Responsive {
        breakpoint,
        regular_breakpoint,
        has_compact,
        has_regular,
    } = view.kind
    {
        // Accessibility must expose the same branch users can see. If layout
        // metrics are unavailable (for example in a minimal headless caller),
        // use the wide/default branch instead of announcing hidden variants.
        let width = bounds
            .get(&view.id)
            .map_or(f32::INFINITY, |node| node.width);
        let index = crate::view::responsive_selected_child_index(
            breakpoint,
            regular_breakpoint,
            has_compact,
            has_regular,
            view.children.len(),
            width,
        );
        return view.children.get(index).into_iter().collect();
    }
    view.children.iter().collect()
}

fn accessibility_kind_is_focusable(kind: &crate::view::ViewKind) -> bool {
    use crate::view::ViewKind;

    matches!(
        kind,
        ViewKind::Button { .. }
            | ViewKind::ActionCard { .. }
            | ViewKind::ActionArea { .. }
            | ViewKind::Checkbox { .. }
            | ViewKind::RadioButton { .. }
            | ViewKind::Switch { .. }
            | ViewKind::TextField { .. }
            | ViewKind::TextArea { .. }
            | ViewKind::Slider { .. }
            | ViewKind::Select { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::SplitPane { .. }
            | ViewKind::DragSource { .. }
    )
}

pub(super) fn accesskit_text_run_id(id: ViewId) -> accesskit::NodeId {
    accesskit::NodeId(u64::MAX - id.0)
}

pub(super) fn accesskit_character_lengths(value: &str) -> Vec<u8> {
    let mut lengths = Vec::new();
    for grapheme in value.graphemes(true) {
        if grapheme.len() <= u8::MAX as usize {
            lengths.push(grapheme.len() as u8);
        } else {
            // AccessKit stores each selectable character length in one byte.
            // Extremely long combining sequences are split by scalar value;
            // inbound selections are snapped back to Ame's grapheme boundary.
            lengths.extend(grapheme.chars().map(|character| character.len_utf8() as u8));
        }
    }
    lengths
}

pub(super) fn byte_offset_to_accesskit_character_index(lengths: &[u8], offset: usize) -> usize {
    let mut byte_end = 0usize;
    for (index, length) in lengths.iter().enumerate() {
        byte_end = byte_end.saturating_add(usize::from(*length));
        if byte_end > offset {
            return index;
        }
    }
    lengths.len()
}

pub(super) fn accesskit_character_index_to_byte_offset(
    lengths: &[u8],
    character_index: usize,
) -> usize {
    lengths
        .iter()
        .take(character_index)
        .map(|length| usize::from(*length))
        .sum()
}

pub(super) fn accessibility_subtree_excluded(view: &crate::view::ViewNode) -> bool {
    matches!(
        &view.kind,
        crate::view::ViewKind::IgnorePointer { ignoring: true }
    )
}

impl WidgetRenderer {
    pub(crate) fn accessibility_text_run_id(id: ViewId) -> accesskit::NodeId {
        accesskit_text_run_id(id)
    }

    pub(crate) fn set_accessibility_text_selection(
        &mut self,
        id: ViewId,
        anchor_character: usize,
        focus_character: usize,
    ) -> bool {
        let Some(field) = self
            .text_field_bounds
            .iter()
            .find(|field| field.id == id && field.editable)
            .cloned()
        else {
            return false;
        };
        let lengths = accesskit_character_lengths(&field.value);
        let anchor = clamp_boundary(
            &field.value,
            accesskit_character_index_to_byte_offset(&lengths, anchor_character),
        );
        let focus = clamp_boundary(
            &field.value,
            accesskit_character_index_to_byte_offset(&lengths, focus_character),
        );
        field.editor.update(|editor| {
            editor.preedit.clear();
            editor.preedit_cursor = None;
            editor.anchor = anchor;
            editor.cursor = focus;
            editor.preferred_x = None;
        });
        self.focused_text_field = Some(field.identity.clone());
        self.ensure_focus_visible(&field.identity);
        true
    }
}
