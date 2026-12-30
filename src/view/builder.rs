use super::builder_tail::build_node_tail;
use super::leaves::build_leaves;
use super::*;
#[path = "builder/named_grid.rs"]
mod named_grid;
#[path = "builder/wrappers.rs"]
mod wrappers;

fn rebase_embedded_node(
    node: &mut ViewNode,
    next_id: &mut u64,
    parent_path: &NodePath,
    skip: usize,
) -> Result<(), ViewBuildError> {
    if *next_id >= super::MAX_VIEW_TREE_NODES as u64 {
        return Err(ViewBuildError::InvalidTree(format!(
            "view tree exceeds the {}-node limit",
            super::MAX_VIEW_TREE_NODES
        )));
    }
    // Embedded frontends stamp absolute identities from their own root; the
    // rebased path extends the host parent with only the segments past the
    // parent's original prefix instead of re-appending the absolute path.
    let relative: Vec<NodePathSegment> =
        node.identity.segments.iter().skip(skip).cloned().collect();
    if parent_path.segments.len().saturating_add(relative.len()) > super::MAX_VIEW_TREE_DEPTH {
        return Err(ViewBuildError::InvalidTree(format!(
            "embedded view tree exceeds the {}-level nesting limit",
            super::MAX_VIEW_TREE_DEPTH
        )));
    }
    let id = *next_id;
    *next_id = next_id
        .checked_add(1)
        .ok_or_else(|| ViewBuildError::InvalidTree("node ID space exhausted".to_owned()))?;
    node.id = ViewId(id);
    let original_len = node.identity.segments.len();
    let mut identity = parent_path.clone();
    identity.segments.extend(relative);
    node.identity = identity;
    for child in &mut node.children {
        rebase_embedded_node(child, next_id, &node.identity, original_len)?;
    }
    Ok(())
}

pub(crate) fn build_node(
    view: View,
    next_id: &mut u64,
    actions: &mut ActionRegistry,
    identity: &NodePath,
) -> Result<ViewNode, ViewBuildError> {
    let mut wrapper_depth = 0usize;
    let mut unwrapped = &view;
    while let View::Accessible { child, .. }
    | View::Tracked { view: child, .. }
    | View::WithModifiers { child, .. } = unwrapped
    {
        wrapper_depth += 1;
        if identity.segments.len().saturating_add(wrapper_depth) > super::MAX_VIEW_TREE_DEPTH {
            return Err(ViewBuildError::InvalidTree(format!(
                "view exceeds the {}-level nesting limit",
                super::MAX_VIEW_TREE_DEPTH
            )));
        }
        unwrapped = child;
    }
    if identity.segments.len().saturating_add(wrapper_depth) > super::MAX_VIEW_TREE_DEPTH {
        return Err(ViewBuildError::InvalidTree(format!(
            "view exceeds the {}-level nesting limit",
            super::MAX_VIEW_TREE_DEPTH
        )));
    }
    let view = match view {
        View::Accessible {
            child,
            mut properties,
        } => {
            let mut node = build_node(*child, next_id, actions, identity)?;
            if matches!(node.kind, ViewKind::AccessibleHitArea { .. })
                && let Some(override_name) = properties.name.take()
                && let Some(hit_child) = node.children.first_mut()
            {
                let child_props = hit_child.accessibility.get_or_insert_with(Default::default);
                child_props.name = Some(override_name);
                if properties.role.is_some()
                    || properties.description.is_some()
                    || properties.fallback_name.is_some()
                    || properties.reading_order.is_some()
                    || properties.live.is_some()
                {
                    node.accessibility = Some(properties);
                }
            } else {
                node.accessibility = Some(properties);
            }
            return Ok(node);
        }
        View::Tracked { view, dependencies } => {
            let mut node = build_node(*view, next_id, actions, identity)?;
            node.dependencies = dependencies;
            return Ok(node);
        }
        View::WithModifiers { child, modifiers } => {
            let mut node = build_node(*child, next_id, actions, identity)?;
            let mut merged = node.modifiers.as_deref().cloned().unwrap_or_default();
            merged.merge_from(modifiers);
            node.modifiers = Some(std::sync::Arc::new(merged));
            return Ok(node);
        }
        View::EmbeddedTree(mut tree) => {
            tree.validate().map_err(ViewBuildError::InvalidTree)?;
            if !tree.root.identity.segments.is_empty() {
                return Err(ViewBuildError::InvalidTree(
                    "embedded tree root identity must be empty".to_owned(),
                ));
            }
            rebase_embedded_node(&mut tree.root, next_id, identity, 0)?;
            return Ok(tree.root);
        }
        View::EmbeddedArc(arc) => {
            // A node built before this compile. Its identity is arbitrary
            // (its former root); rebase re-roots the whole subtree, so no
            // validation re-run is needed — it passed at insertion time.
            let mut root = std::sync::Arc::unwrap_or_clone(arc);
            rebase_embedded_node(&mut root, next_id, identity, 0)?;
            return Ok(root);
        }
        view => view,
    };
    const MAX_SAFE_JSON_INTEGER: u64 = 9_007_199_254_740_991;
    if *next_id > MAX_SAFE_JSON_INTEGER {
        return Err(ViewBuildError::InvalidTree(
            "node ID exceeds the safe JSON integer range".to_owned(),
        ));
    }
    if *next_id >= super::MAX_VIEW_TREE_NODES as u64 {
        return Err(ViewBuildError::InvalidTree(format!(
            "view tree exceeds the {}-node limit",
            super::MAX_VIEW_TREE_NODES
        )));
    }
    let id = ViewId(*next_id);
    *next_id = next_id
        .checked_add(1)
        .ok_or_else(|| ViewBuildError::InvalidTree("node ID space exhausted".to_owned()))?;
    let (kind, children) = match view {
        View::Ledger {
            kind,
            title,
            children,
        } => {
            let child_views = children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?;
            (ViewKind::Ledger { kind, title }, child_views)
        }
        View::DeckSwitcher {
            config,
            header,
            dots,
            dismiss_action,
            change_action,
            children,
        } => {
            let child_views = children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?;
            (
                ViewKind::DeckSwitcher {
                    config,
                    header,
                    dots,
                    dismiss_action,
                    change_action,
                },
                child_views,
            )
        }
        View::AccessibleHitArea {
            child,
            role,
            name,
            action_id,
        } => {
            let accessible_view = View::Accessible {
                child,
                properties: AccessibilityProperties {
                    role: Some(role),
                    name: Some(name),
                    ..Default::default()
                },
            };
            let child = build_node(accessible_view, next_id, actions, &identity.child_slot(0))?;
            (ViewKind::AccessibleHitArea { action_id }, vec![child])
        }
        View::Tracked { .. } => {
            return Err(ViewBuildError::InvalidTree(
                "tracked view wrapper was not unwrapped before node construction".to_owned(),
            ));
        }
        View::Accessible { .. } => {
            return Err(ViewBuildError::InvalidTree(
                "accessibility wrapper was not unwrapped before node construction".to_owned(),
            ));
        }
        View::WithModifiers { .. } => {
            return Err(ViewBuildError::InvalidTree(
                "modifier wrapper was not unwrapped before node construction".to_owned(),
            ));
        }
        View::EmbeddedTree(_) | View::EmbeddedArc(_) => {
            return Err(ViewBuildError::InvalidTree(
                "embedded subtree was not spliced before node construction".to_owned(),
            ));
        }
        View::VStack(children) => (
            ViewKind::VStack,
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::HStack(children) => (
            ViewKind::HStack,
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Stack {
            axis,
            spacing,
            children,
        } => (
            ViewKind::Stack { axis, spacing },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::AlignedStack {
            axis,
            spacing,
            align_items,
            children,
        } => (
            ViewKind::AlignedStack {
                axis,
                spacing,
                align_items,
            },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Wrap {
            item_spacing,
            line_spacing,
            children,
        } => (
            ViewKind::Wrap {
                item_spacing,
                line_spacing,
            },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::ZStack(children) => (
            ViewKind::ZStack,
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Positioned {
            top,
            right,
            bottom,
            left,
            child,
        } => (
            ViewKind::Positioned {
                top,
                right,
                bottom,
                left,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        view => match wrappers::try_build_wrapper(view, id, next_id, actions, identity)? {
            Ok(result) => result,
            Err(view) => match build_node_tail(view, id, next_id, actions, identity)? {
                Ok(result) => result,
                Err(view) => build_leaves(view, id, next_id, actions, identity)?,
            },
        },
    };
    Ok(ViewNode {
        id,
        identity: identity.clone(),
        dependencies: Vec::new(),
        kind,
        accessibility: None,
        modifiers: None,
        children,
    })
}
