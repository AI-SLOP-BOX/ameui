use super::*;

impl WidgetRenderer {
    /// Returns the cell labels of the focused semantic table row as TSV.
    /// This keeps row-copy behavior scoped to actual table rows instead of
    /// treating every selectable list item as tabular data.
    pub(crate) fn focused_table_row_text(&self, tree: &crate::view::ViewTree) -> Option<String> {
        let identity = self.focused_identity()?;
        // The current shared tree encodes Table as a named Group and rows as
        // SelectionItems; don't mistake an arbitrary selected Grid for a row.
        let row = find_table_selection_for_identity(&tree.root, identity, false)?;
        let mut cells = Vec::new();
        collect_table_cell_text(row, &mut cells);
        (!cells.is_empty()).then(|| {
            cells
                .iter()
                .map(|cell| escape_tsv_cell(cell))
                .collect::<Vec<_>>()
                .join("\t")
        })
    }

    /// Builds a portable selection intent for a selectable button at a point.
    pub fn selection_action_at(
        &mut self,
        x: f64,
        y: f64,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        if let Some(bounds) = self
            .selection_bounds
            .iter()
            .rev()
            .find(|bounds| !bounds.disabled && contains_selection(bounds, x, y))
        {
            let id = bounds.id;
            let group = bounds.group.clone();
            let key = bounds.key.clone();
            let exclusive = self
                .selection_bounds
                .iter()
                .find(|bounds| bounds.id == id)
                .is_some_and(|bounds| bounds.exclusive);
            return self
                .selection_action_for_data_mode(id, group, key, modifiers, platform, exclusive);
        }
        let id = self
            .button_bounds
            .iter()
            .rev()
            .find(|bounds| {
                !bounds.disabled
                    && bounds.selection_group.is_some()
                    && bounds.selection_key.is_some()
                    && contains(bounds, x, y)
            })?
            .id;
        self.selection_action_for(id, modifiers, platform)
    }

    pub fn selection_action_for(
        &mut self,
        id: ViewId,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let bounds = self.button_bounds.iter().find(|bounds| {
            bounds.id == id && !bounds.disabled && bounds.selection_group.is_some()
        })?;
        let group = bounds.selection_group.clone()?;
        let key = bounds.selection_key.clone()?;
        self.selection_action_for_data(id, group, key, modifiers, platform)
    }

    pub(crate) fn selection_action_for_data(
        &mut self,
        id: ViewId,
        group: String,
        key: String,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        self.selection_action_for_data_mode(id, group, key, modifiers, platform, false)
    }

    pub(crate) fn selection_action_for_data_mode(
        &mut self,
        id: ViewId,
        group: String,
        key: String,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
        exclusive: bool,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        let identity = self
            .selection_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .map(|bounds| bounds.identity.clone())
            .or_else(|| {
                self.button_bounds
                    .iter()
                    .find(|bounds| {
                        bounds.id == id && bounds.selection_group.as_deref() == Some(group.as_str())
                    })
                    .map(|bounds| bounds.identity.clone())
            });
        if let Some(identity) = identity {
            self.focused_button = Some(identity.clone());
            self.update_focus_actions();
            self.ensure_focus_visible(&identity);
        }
        // A radio option is never toggled off: modifier keys must not turn its
        // activation into the multi-select Toggle/Range behavior used by lists.
        let (mode, anchor_key) = if exclusive {
            (crate::event::SelectionMode::Replace, None)
        } else if modifiers.shift {
            (
                crate::event::SelectionMode::Extend,
                self.selection_anchors
                    .get(&group)
                    .cloned()
                    .or_else(|| Some(key.clone())),
            )
        } else if platform.is_primary_modifier(modifiers) {
            self.selection_anchors.insert(group.clone(), key.clone());
            (crate::event::SelectionMode::Toggle, None)
        } else {
            self.selection_anchors.insert(group.clone(), key.clone());
            (crate::event::SelectionMode::Replace, None)
        };
        Some((
            id,
            crate::event::ActionValue::Selection {
                group,
                key,
                mode,
                anchor_key,
            },
        ))
    }

    /// Moves keyboard focus to the adjacent selectable item in the same group
    /// and returns the host-owned selection request for that item.
    pub fn move_focused_selection(
        &mut self,
        direction: i32,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        if direction == 0 {
            return None;
        }
        let current_identity = self.focused_identity()?.clone();
        let current_group = self
            .selection_bounds
            .iter()
            .find(|bounds| bounds.identity == current_identity)
            .map(|bounds| bounds.group.clone())
            .or_else(|| {
                self.button_bounds
                    .iter()
                    .find(|bounds| bounds.identity == current_identity)
                    .and_then(|bounds| bounds.selection_group.clone())
            })?;
        let targets = self
            .focus_order
            .iter()
            .filter_map(|target| {
                if let Some(bounds) = self
                    .selection_bounds
                    .iter()
                    .find(|bounds| bounds.identity == target.identity)
                {
                    return Some((
                        bounds.id,
                        bounds.identity.clone(),
                        bounds.group.clone(),
                        bounds.key.clone(),
                    ));
                }
                let bounds = self
                    .button_bounds
                    .iter()
                    .find(|bounds| bounds.identity == target.identity)?;
                Some((
                    bounds.id,
                    bounds.identity.clone(),
                    bounds.selection_group.clone()?,
                    bounds.selection_key.clone()?,
                ))
            })
            .filter(|(_, _, group, _)| group == &current_group)
            .collect::<Vec<_>>();
        let index = targets
            .iter()
            .position(|(_, identity, _, _)| identity == &current_identity)?;
        let next_index = if direction < 0 {
            index.checked_sub(1)?
        } else {
            index.checked_add(1).filter(|next| *next < targets.len())?
        };
        let (id, identity, group, key) = targets.get(next_index)?.clone();

        self.focused_button = Some(identity.clone());
        self.update_focus_actions();
        self.update_focused_tooltip();
        self.ensure_focus_visible(&identity);
        let exclusive = self
            .selection_bounds
            .iter()
            .find(|bounds| bounds.id == id)
            .is_some_and(|bounds| bounds.exclusive);
        self.selection_action_for_data_mode(id, group, key, modifiers, platform, exclusive)
    }
}

fn find_table_selection_for_identity<'a>(
    node: &'a crate::view::ViewNode,
    identity: &crate::view::NodePath,
    inside_table: bool,
) -> Option<&'a crate::view::ViewNode> {
    let inside_table = inside_table
        || (node.accessibility.as_ref().and_then(|props| props.role)
            == Some(crate::view::AccessibilityRole::Group)
            && node
                .accessibility
                .as_ref()
                .and_then(|props| props.name.as_deref())
                == Some("Table"));
    if &node.identity == identity {
        return (inside_table
            && matches!(&node.kind, crate::view::ViewKind::SelectionItem { .. }))
            .then_some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_table_selection_for_identity(child, identity, inside_table))
}

fn escape_tsv_cell(value: &str) -> String {
    if value
        .chars()
        .any(|character| matches!(character, '\t' | '\n' | '\r' | '"'))
    {
        // Quoting keeps embedded tabs and line breaks inside one copied cell;
        // doubling quotes follows the convention understood by spreadsheet paste.
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

fn collect_table_cell_text(node: &crate::view::ViewNode, cells: &mut Vec<String>) {
    let text = match &node.kind {
        crate::view::ViewKind::Text(text)
        | crate::view::ViewKind::SelectableText(text)
        | crate::view::ViewKind::Title(text)
        | crate::view::ViewKind::Caption(text)
        | crate::view::ViewKind::TextSized { text, .. }
        | crate::view::ViewKind::TextWeighted { text, .. } => Some(text),
        _ => None,
    };
    if let Some(text) = text {
        cells.push(text.clone());
        return;
    }
    for child in &node.children {
        collect_table_cell_text(child, cells);
    }
}
