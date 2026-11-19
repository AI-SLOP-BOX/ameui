use super::leaves::build_leaves;
use super::*;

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
    while let View::Accessible { child, .. } | View::Tracked { view: child, .. } = unwrapped {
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
        View::Accessible { child, properties } => {
            let mut node = build_node(*child, next_id, actions, identity)?;
            node.accessibility = Some(properties);
            return Ok(node);
        }
        View::Tracked { view, dependencies } => {
            let mut node = build_node(*view, next_id, actions, identity)?;
            node.dependencies = dependencies;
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
                    description: None,
                    live: None,
                    reading_order: None,
                },
            };
            let child = build_node(accessible_view, next_id, actions, &identity.child_slot(0))?;
            (ViewKind::AccessibleHitArea { action_id }, vec![child])
        }
        View::DragSource {
            action_id,
            payload,
            child,
        } => {
            if action_id.is_empty() || payload.len() > 4096 {
                return Err(ViewBuildError::InvalidTree(
                    "drag source needs a non-empty action ID and payload up to 4096 bytes"
                        .to_owned(),
                ));
            }
            (
                ViewKind::DragSource { action_id, payload },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::DropTarget {
            action_id,
            accepts,
            preview,
            child,
        } => {
            if action_id.is_empty() {
                return Err(ViewBuildError::InvalidTree(
                    "drop target action ID must not be empty".to_owned(),
                ));
            }
            (
                ViewKind::DropTarget {
                    action_id,
                    accepts,
                    preview,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::BackdropBlur { radius, child } => {
            let radius = radius.clamp(1, 128);
            (
                ViewKind::BackdropBlur { radius },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::GestureSurface {
            pinch,
            pan_x,
            pan_y,
            child,
        } => {
            if pinch.is_none() && pan_x.is_none() && pan_y.is_none() {
                return Err(ViewBuildError::InvalidTree(
                    "gesture surface requires at least one binding (pinch, pan_x or pan_y)"
                        .to_owned(),
                ));
            }
            if pinch
                .iter()
                .chain(pan_x.iter())
                .chain(pan_y.iter())
                .any(|name| name.trim().is_empty())
            {
                return Err(ViewBuildError::InvalidTree(
                    "gesture surface binding names must not be empty".to_owned(),
                ));
            }
            (
                ViewKind::GestureSurface {
                    pinch,
                    pan_x,
                    pan_y,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::ContextMenu { items, child } => (
            ViewKind::ContextMenu { items },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::SelectionItem {
            group,
            key,
            action_id,
            selected,
            child,
        } => {
            if group.is_empty()
                || group.chars().count() > 128
                || key.is_empty()
                || key.chars().count() > 1024
                || action_id.is_empty()
            {
                return Err(ViewBuildError::InvalidTree(
                    "selection item requires a valid group, key, and action ID".to_owned(),
                ));
            }
            (
                ViewKind::SelectionItem {
                    group,
                    key,
                    action_id,
                    selected,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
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
        View::SplitPane {
            axis,
            ratio,
            animation,
            action_id,
            mut on_change,
            first,
            second,
        } => {
            if !ratio.is_finite() || !(0.05..=0.95).contains(&ratio) {
                return Err(ViewBuildError::InvalidTree(
                    "split pane ratio must be finite and between 0.05 and 0.95".to_owned(),
                ));
            }
            if action_id.as_ref().is_some_and(String::is_empty) {
                return Err(ViewBuildError::InvalidTree(
                    "split pane action ID must not be empty".to_owned(),
                ));
            }
            if let Some(action) = on_change.take() {
                actions.split_pane_changes.insert(id, action);
            }
            let children = vec![
                build_node(*first, next_id, actions, &identity.child_slot(0))?,
                build_node(*second, next_id, actions, &identity.child_slot(1))?,
            ];
            (
                ViewKind::SplitPane {
                    axis,
                    ratio,
                    animation,
                    action_id,
                },
                children,
            )
        }
        View::Opacity {
            opacity,
            animation,
            child,
        } => {
            if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
                return Err(ViewBuildError::InvalidTree(
                    "opacity must be finite and between 0 and 1".to_owned(),
                ));
            }
            (
                ViewKind::Opacity { opacity, animation },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::KeepAlive { selected, children } => {
            if children.is_empty() {
                return Err(ViewBuildError::InvalidTree(
                    "keep-alive container requires at least one child".to_owned(),
                ));
            }
            if (selected as usize) >= children.len() {
                return Err(ViewBuildError::InvalidTree(format!(
                    "keep-alive selected index {selected} out of range ({} children)",
                    children.len()
                )));
            }
            (
                ViewKind::KeepAlive { selected },
                children
                    .into_iter()
                    .enumerate()
                    .map(|(slot, child)| {
                        build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        View::Cursor { name, child } => {
            if name.is_empty()
                || name.chars().count() > 64
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(ViewBuildError::InvalidTree(
                    "cursor name must be 1-64 chars of [a-zA-Z0-9_-]".to_owned(),
                ));
            }
            (
                ViewKind::Cursor { name },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Offset { x, y, child } => (
            ViewKind::Offset { x, y },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::HoverAction {
            enter_action_id,
            exit_action_id,
            exit_delay_ms,
            hover_group_id,
            child,
        } => (
            ViewKind::HoverAction {
                enter_action_id,
                exit_action_id,
                exit_delay_ms,
                hover_group_id,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Material { spec, child } => {
            if !spec.is_valid() {
                return Err(ViewBuildError::InvalidTree(
                    "material parameters are outside the supported ranges".to_owned(),
                ));
            }
            if !spec.is_render_supported() {
                return Err(ViewBuildError::InvalidTree(
                    "material requests effects the renderer does not implement yet".to_owned(),
                ));
            }
            (
                ViewKind::Material { spec },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::PointerLighting { enabled, child } => (
            ViewKind::PointerLighting { enabled },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Shimmer { duration_ms, child } => (
            ViewKind::Shimmer { duration_ms },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Liquid { child } => (
            ViewKind::Liquid {},
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::MotionBlur { spread, child } => (
            ViewKind::MotionBlur { spread },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::PageCurl { peel_deg, child } => {
            if !peel_deg.is_finite() || !(0.0..=80.0).contains(&peel_deg) {
                return Err(ViewBuildError::InvalidTree(
                    "page curl peel_deg must be in [0, 80]".to_owned(),
                ));
            }
            (
                ViewKind::PageCurl { peel_deg },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Chain {
            frequency_hz,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.1..=8.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "chain frequency must be finite and in [0.1, 8] Hz".to_owned(),
                ));
            }
            (
                ViewKind::Chain { frequency_hz },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Collision {
            frequency_hz,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.05..=8.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "collision frequency must be finite and in [0.05, 8] Hz".to_owned(),
                ));
            }
            (
                ViewKind::Collision { frequency_hz },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Flocking { child } => (
            ViewKind::Flocking {},
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::HeightReveal { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "height reveal must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::HeightReveal { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Minimize { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "minimize duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::Minimize { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::RollingNumber {
            value,
            duration_ms,
            child,
        } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "rolling number duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::RollingNumber { value, duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::ChartLine { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "chart line duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::ChartLine { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::ProgressMorph { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "progress morph duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::ProgressMorph { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Haze {
            amplitude_rad,
            frequency_hz,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.6).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "haze amplitude must be finite and in [0, 0.6] radians".to_owned(),
                ));
            }
            if !frequency_hz.is_finite() || !(0.02..=4.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "haze frequency must be finite and in [0.02, 4] Hz".to_owned(),
                ));
            }
            (
                ViewKind::Haze {
                    amplitude_rad,
                    frequency_hz,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Glow { child } => (
            ViewKind::Glow {},
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Float { amplitude, child } => {
            if !amplitude.is_finite() || !(0.0..=4.0).contains(&amplitude) {
                return Err(ViewBuildError::InvalidTree(
                    "float amplitude must be finite and in [0, 4]".to_owned(),
                ));
            }
            (
                ViewKind::Float { amplitude },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Tilt {
            amplitude_rad,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.3).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "tilt amplitude must be finite and in [0, 0.3] radians".to_owned(),
                ));
            }
            (
                ViewKind::Tilt { amplitude_rad },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Orbit {
            revolutions_per_second,
            child,
        } => {
            if !revolutions_per_second.is_finite()
                || !(0.02..=4.0).contains(&revolutions_per_second)
            {
                return Err(ViewBuildError::InvalidTree(
                    "orbit rate must be finite and in [0.02, 4] rev/s".to_owned(),
                ));
            }
            (
                ViewKind::Orbit {
                    revolutions_per_second,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Radiate { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "radiate duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::Radiate { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Typewriter {
            chars_per_second,
            child,
        } => {
            if !chars_per_second.is_finite() || !(0.1..=400.0).contains(&chars_per_second) {
                return Err(ViewBuildError::InvalidTree(
                    "typewriter speed must be finite and in [0.1, 400] chars/s".to_owned(),
                ));
            }
            (
                ViewKind::Typewriter { chars_per_second },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Reveal { duration_ms, child } => (
            ViewKind::Reveal { duration_ms },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::BorderTracer { speed, child } => (
            ViewKind::BorderTracer { speed },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Pendulum {
            frequency_hz,
            amplitude_rad,
            damping_seconds,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.02..=8.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum frequency must be finite and between 0.02 and 8 Hz".to_owned(),
                ));
            }
            if !amplitude_rad.is_finite() || !(0.0..=1.2).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum amplitude must be finite and between 0 and 1.2 radians".to_owned(),
                ));
            }
            if !damping_seconds.is_finite() || damping_seconds <= 0.0 {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum damping must be finite and greater than zero".to_owned(),
                ));
            }
            (
                ViewKind::Pendulum {
                    frequency_hz,
                    amplitude_rad,
                    damping_seconds,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::AdaptiveGrid { spec, children } => {
            if !spec.is_valid() {
                return Err(ViewBuildError::InvalidTree(
                    "adaptive grid parameters are outside the supported ranges".to_owned(),
                ));
            }
            (
                ViewKind::AdaptiveGrid { spec },
                children
                    .into_iter()
                    .enumerate()
                    .map(|(slot, child)| {
                        build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        View::Grid {
            columns,
            spacing,
            children,
        } => (
            ViewKind::Grid { columns, spacing },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Responsive {
            breakpoint,
            regular_breakpoint,
            compact,
            regular,
            wide,
        } => {
            let has_compact = compact.is_some();
            let has_regular = regular.is_some();
            if breakpoint == 0 || regular_breakpoint.is_some_and(|regular| regular <= breakpoint) {
                return Err(ViewBuildError::InvalidTree(
                    "responsive breakpoints must be positive and strictly increasing".to_owned(),
                ));
            }
            let mut children =
                Vec::with_capacity(1 + usize::from(has_compact) + usize::from(has_regular));
            if let Some(compact) = compact {
                children.push(build_node(
                    *compact,
                    next_id,
                    actions,
                    &identity.child_slot(children.len() as u32),
                )?);
            }
            if let Some(regular) = regular {
                children.push(build_node(
                    *regular,
                    next_id,
                    actions,
                    &identity.child_slot(children.len() as u32),
                )?);
            }
            children.push(build_node(
                *wide,
                next_id,
                actions,
                &identity.child_slot(children.len() as u32),
            )?);
            (
                ViewKind::Responsive {
                    breakpoint,
                    regular_breakpoint,
                    has_compact,
                    has_regular,
                },
                children,
            )
        }
        View::GridSpan {
            column,
            row,
            columns,
            rows,
            child,
        } => (
            ViewKind::GridSpan {
                column,
                row,
                columns,
                rows,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::HorizontalVirtualList {
            width,
            height,
            item_width,
            variable_width,
            overscan,
            total_count,
            start_index,
            source_id,
            children,
        } => {
            let mut seen = HashSet::new();
            let mut nodes = Vec::with_capacity(children.len());
            for (key, child) in children {
                let safe_integer = match &key {
                    StableKey::Integer(value) => value.unsigned_abs() <= MAX_SAFE_JSON_INTEGER,
                    StableKey::Unsigned(value) => *value <= MAX_SAFE_JSON_INTEGER,
                    StableKey::String(_) => true,
                };
                if !safe_integer {
                    return Err(ViewBuildError::UnsafeIntegerKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                if !seen.insert(key.clone()) {
                    return Err(ViewBuildError::DuplicateKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                nodes.push(build_node(
                    child,
                    next_id,
                    actions,
                    &identity.child_key(key),
                )?);
            }
            (
                ViewKind::HorizontalVirtualList {
                    width,
                    height,
                    item_width,
                    variable_width,
                    overscan,
                    total_count,
                    start_index,
                    source_id,
                },
                nodes,
            )
        }
        View::VirtualList {
            height,
            row_height,
            overscan,
            total_count,
            start_index,
            source_id,
            grid,
            variable_height,
            children,
        } => {
            let mut seen = HashSet::new();
            let mut nodes = Vec::with_capacity(children.len());
            for (key, child) in children {
                let safe_integer = match &key {
                    StableKey::Integer(value) => value.unsigned_abs() <= MAX_SAFE_JSON_INTEGER,
                    StableKey::Unsigned(value) => *value <= MAX_SAFE_JSON_INTEGER,
                    StableKey::String(_) => true,
                };
                if !safe_integer {
                    return Err(ViewBuildError::UnsafeIntegerKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                if !seen.insert(key.clone()) {
                    return Err(ViewBuildError::DuplicateKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                nodes.push(build_node(
                    child,
                    next_id,
                    actions,
                    &identity.child_key(key),
                )?);
            }
            (
                ViewKind::VirtualList {
                    height,
                    row_height,
                    overscan,
                    total_count,
                    start_index,
                    source_id,
                    grid,
                    variable_height,
                },
                nodes,
            )
        }
        View::Center(children) => (
            ViewKind::Center,
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Overlay {
            base,
            foreground,
            dismiss_action_id,
        } => (
            ViewKind::Overlay { dismiss_action_id },
            vec![
                build_node(*base, next_id, actions, &identity.child_slot(0))?,
                build_node(*foreground, next_id, actions, &identity.child_slot(1))?,
            ],
        ),
        View::Card(children) => (
            ViewKind::Card,
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::CardStyled {
            children,
            padding,
            spacing,
            hover_color,
            hover_border_color,
            hover_duration_ms,
            hover_easing,
            hover_elevation,
            hover_strength,
            hover_scale,
            background_color,
            border_color,
            radius,
            border,
        } => (
            ViewKind::CardStyled {
                padding,
                spacing,
                hover_color,
                hover_border_color,
                hover_duration_ms,
                hover_easing,
                hover_elevation,
                hover_strength,
                hover_scale,
                background_color,
                border_color,
                radius,
                border,
            },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Spacer => (ViewKind::Spacer, Vec::new()),
        View::ScrollView {
            height,
            follow_bottom,
            scroll_to,
            children,
        } => (
            ViewKind::ScrollView {
                height: if height == u32::MAX { 1 } else { height },
                auto_height: height == u32::MAX,
                follow_bottom,
                scroll_to,
            },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::HorizontalScrollView { width, children } => (
            ViewKind::HorizontalScrollView { width, id: None },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::HorizontalScrollViewSynced {
            width,
            id,
            children,
        } => (
            ViewKind::HorizontalScrollView {
                width,
                id: Some(id),
            },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::SyncScroll {
            views,
            proportional,
            child,
        } => (
            ViewKind::SyncScroll {
                views,
                proportional,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::TableColumnTrack {
            index,
            width,
            header,
            child,
        } => (
            ViewKind::TableColumnTrack {
                index,
                width,
                header,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Frame {
            width,
            height,
            animation,
            child,
        } => (
            ViewKind::Frame {
                width,
                height,
                animation,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::AnimatedVisibility { child } => (
            ViewKind::AnimatedVisibility,
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::RelativeWidth {
            width,
            min_width,
            max_width,
            child,
        } => (
            ViewKind::RelativeWidth {
                width,
                min_width,
                max_width,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::RelativeFrame {
            height,
            min_height,
            max_height,
            child,
        } => (
            ViewKind::RelativeFrame {
                height,
                min_height,
                max_height,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Grow { weight, child } => (
            ViewKind::Grow { weight },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Aligned { alignment, child } => (
            ViewKind::Aligned { alignment },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        view => build_leaves(view, id, next_id, actions, identity)?,
    };
    Ok(ViewNode {
        id,
        identity: identity.clone(),
        dependencies: Vec::new(),
        kind,
        accessibility: None,
        children,
    })
}
