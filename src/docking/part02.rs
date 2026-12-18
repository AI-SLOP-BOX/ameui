pub use super::*;

pub fn find_panel_group<'a>(node: &'a DockNode, panel: &str) -> Option<&'a str> {
    match node {
        DockNode::Tabs { id, panels, .. } if panels.iter().any(|candidate| candidate == panel) => {
            Some(id)
        }
        DockNode::Split { first, second, .. } => {
            find_panel_group(first, panel).or_else(|| find_panel_group(second, panel))
        }
        _ => None,
    }
}

pub fn remove_panel(node: DockNode, panel: &str) -> Option<DockNode> {
    match node {
        DockNode::Tabs {
            id,
            mut panels,
            mut active,
        } => {
            panels.retain(|candidate| candidate != panel);
            if panels.is_empty() {
                None
            } else {
                if active == panel {
                    active.clone_from(&panels[0]);
                }
                Some(DockNode::Tabs { id, panels, active })
            }
        }
        DockNode::Split {
            id,
            axis,
            ratio,
            first,
            second,
        } => {
            let first = remove_panel(*first, panel);
            let second = remove_panel(*second, panel);
            match (first, second) {
                (Some(first), Some(second)) => Some(DockNode::Split {
                    id,
                    axis,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                }),
                (Some(node), None) | (None, Some(node)) => Some(node),
                (None, None) => None,
            }
        }
    }
}

pub fn split_target_group(
    node: DockNode,
    target_group: &str,
    new_group: DockNode,
    split_axis: StackAxis,
    side: DockSide,
    split_id: String,
) -> Option<DockNode> {
    match node {
        DockNode::Tabs { id, panels, active } => {
            let target = DockNode::Tabs {
                id: id.clone(),
                panels,
                active,
            };
            if id != target_group {
                return Some(target);
            }
            let (first, second) = match side {
                DockSide::Before => (new_group, target),
                DockSide::After => (target, new_group),
            };
            Some(DockNode::Split {
                id: split_id,
                axis: split_axis,
                ratio: 0.5,
                first: Box::new(first),
                second: Box::new(second),
            })
        }
        DockNode::Split {
            id,
            axis: parent_axis,
            ratio,
            first,
            second,
        } => {
            if find_tab_group(&first, target_group).is_some() {
                Some(DockNode::Split {
                    id,
                    axis: parent_axis,
                    ratio,
                    first: Box::new(split_target_group(
                        *first,
                        target_group,
                        new_group,
                        split_axis,
                        side,
                        split_id,
                    )?),
                    second,
                })
            } else if find_tab_group(&second, target_group).is_some() {
                Some(DockNode::Split {
                    id,
                    axis: parent_axis,
                    ratio,
                    first,
                    second: Box::new(split_target_group(
                        *second,
                        target_group,
                        new_group,
                        split_axis,
                        side,
                        split_id,
                    )?),
                })
            } else {
                Some(DockNode::Split {
                    id,
                    axis: parent_axis,
                    ratio,
                    first,
                    second,
                })
            }
        }
    }
}

pub fn panel_ids(node: &DockNode) -> HashSet<String> {
    pub fn visit(node: &DockNode, ids: &mut HashSet<String>) {
        match node {
            DockNode::Tabs { panels, .. } => ids.extend(panels.iter().cloned()),
            DockNode::Split { first, second, .. } => {
                visit(first, ids);
                visit(second, ids);
            }
        }
    }
    let mut ids = HashSet::new();
    visit(node, &mut ids);
    ids
}

/// Parse the action-view token emitted by a declarative dock view
/// (`__ame_dock__<binding>|<action>|<kind>|<node>`). This is the same wire
/// format the `DockWorkspace::to_action_view` path produces and the same
/// one `.ame` `DockSpace` emits; hosts can call this directly to route the
/// action through the workspace.
///
/// Returns `(binding, action, kind, node, optional_value)`, or `None` if the
/// token is not a dock action id.
pub(crate) fn parse_host_action_id(action_id: &str) -> Option<(String, String, String, String)> {
    let rest = action_id.strip_prefix("__ame_dock__")?;
    let mut parts = rest.splitn(4, '|');
    let binding = parts.next()?.to_owned();
    let action = parts.next()?.to_owned();
    let kind = parts.next()?.to_owned();
    let node = parts.next()?.to_owned();
    if binding.is_empty() || action.is_empty() || kind.is_empty() || node.is_empty() {
        return None;
    }
    Some((binding, action, kind, node))
}

/// Applies a host action encoded in the `payload` to `layout`. Returns the
/// action ID variant decoded, or `None` when `action_id` is not a dock
/// action after all. The returned value retains the caller's binding so
/// the host can persist the string back to the right `String` binding.
pub(crate) fn apply_host_action(
    layout: &mut DockLayout,
    action_id: &str,
    value: Option<&ActionValue>,
) -> Option<DockAction> {
    let (_binding, _action, kind, node) = parse_host_action_id(action_id)?;
    match kind.as_str() {
        "activate" => {
            let panel = value.and_then(|v| match v {
                ActionValue::Text(s) => Some(s.clone()),
                _ => None,
            })?;
            let action = DockAction::ActivatePanel {
                tab_group: node,
                panel,
            };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "close" => {
            let panel = value.and_then(|v| match v {
                ActionValue::Text(s) => Some(s.clone()),
                _ => None,
            })?;
            let action = DockAction::ClosePanel { panel };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "maximize" => {
            let panel = value.and_then(|v| match v {
                ActionValue::Text(s) => Some(s.clone()),
                _ => None,
            })?;
            let action = DockAction::ToggleMaximizePanel { panel };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "open" => {
            let panel = value.and_then(|v| match v {
                ActionValue::Text(s) => Some(s.clone()),
                _ => None,
            })?;
            // Reject only the synthetic Select sentinel generated by
            // `open_panel_sentinel` (`__ame_open_panel__` plus zero or more
            // trailing `_`), allowing real panels that merely share the prefix.
            if panel
                .strip_prefix("__ame_open_panel__")
                .is_some_and(|rest| rest.bytes().all(|byte| byte == b'_'))
            {
                return None;
            }
            let action = DockAction::OpenPanel {
                tab_group: node,
                panel,
            };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "resize" => {
            let ratio = value.and_then(|v| match v {
                ActionValue::Number(n) => Some(*n as f32),
                _ => None,
            })?;
            let action = DockAction::ResizeSplit { split: node, ratio };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        "drop" => {
            let ActionValue::Drop { payload, position } = value? else {
                return None;
            };
            let panel = payload.strip_prefix("ame.dock.panel.")?;
            if panel.is_empty() {
                return None;
            }
            let action = DockAction::DropPanel {
                tab_group: node,
                panel: panel.to_owned(),
                position: *position,
            };
            layout.apply_action(action.clone()).ok()?;
            Some(action)
        }
        _ => None,
    }
}

pub fn next_generated_node_id(root: &DockNode, prefix: &str) -> String {
    pub fn collect(node: &DockNode, ids: &mut HashSet<String>) {
        match node {
            DockNode::Tabs { id, .. } | DockNode::Split { id, .. } => {
                ids.insert(id.clone());
            }
        }
        if let DockNode::Split { first, second, .. } = node {
            collect(first, ids);
            collect(second, ids);
        }
    }
    let mut ids = HashSet::new();
    collect(root, &mut ids);
    let mut ordinal = 1u32;
    loop {
        let candidate = format!("{prefix}_{ordinal}");
        if !ids.contains(&candidate) {
            return candidate;
        }
        ordinal = ordinal.saturating_add(1);
    }
}
