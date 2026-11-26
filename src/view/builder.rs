use super::builder_tail::build_node_tail;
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
        View::PaintEffect { spec, child } => {
            spec.validate().map_err(ViewBuildError::InvalidTree)?;
            (
                ViewKind::PaintEffect { spec },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Lottie { spec, child } => {
            spec.validate().map_err(ViewBuildError::InvalidTree)?;
            (
                ViewKind::Lottie { spec },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::LevelMeter { spec, child } => {
            spec.validate().map_err(ViewBuildError::InvalidTree)?;
            (
                ViewKind::LevelMeter { spec },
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
        View::Tooltip {
            text,
            shortcut,
            delay_ms,
            child,
        } => (
            ViewKind::Tooltip {
                text,
                shortcut,
                delay_ms,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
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
        View::Skeleton {
            width,
            height,
            radius,
        } => (
            ViewKind::Skeleton {
                width,
                height,
                radius,
            },
            Vec::new(),
        ),
        view => match build_node_tail(view, id, next_id, actions, identity)? {
            Ok(result) => result,
            Err(view) => build_leaves(view, id, next_id, actions, identity)?,
        },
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

impl View {
    /// Lowers a *named* grid into the regular `Grid` / `GridSpan` kinds used by
    /// the renderer, so named areas participate in the same real layout path as
    /// an ordinary `.ame` grid.
    ///
    /// `rows` / `columns` are `(track name, fr weight)` pairs; `areas` are
    /// `(name, first row, last row, first column, last column)` using the track
    /// names; `children` are `(area name, view)` pairs. The names, weights and
    /// spans are resolved by [`crate::grid_named`] (via
    /// [`crate::layout::named_grid`]); only the final integer cell placement is
    /// handed to Taffy. The resulting grid keeps the default `Grid` semantics.
    pub fn named_grid(
        rows: &[(&str, f64)],
        columns: &[(&str, f64)],
        areas: &[(&str, &str, &str, &str, &str)],
        children: Vec<(&str, View)>,
    ) -> Result<Self, String> {
        use crate::layout::named_grid::NamedGridLayout;

        let mut grid = NamedGridLayout::new(rows, columns)?;
        for (name, row_first, row_last, col_first, col_last) in areas {
            grid.define_area(name, row_first, row_last, col_first, col_last)
                .map_err(|error| error.to_string())?;
        }
        let widgets: Vec<String> = (0..children.len())
            .map(|index| format!("cell{index}"))
            .collect();
        for (widget, (area, _)) in widgets.iter().zip(&children) {
            grid.place(widget.clone(), area)
                .map_err(|error| error.to_string())?;
        }
        let cells = grid.cell_placements();
        if grid.columns() > 16 || grid.rows() > 256 {
            return Err("named grid exceeds the supported grid dimensions".to_owned());
        }
        let lowered = children
            .into_iter()
            .zip(widgets)
            .map(|((_, view), widget)| {
                let cell = cells
                    .iter()
                    .find(|(name, _)| *name == widget)
                    .map(|(_, cell)| *cell)
                    .ok_or_else(|| "named area placement went missing".to_owned())?;
                if cell.column_start.saturating_add(cell.columns) > 17
                    || cell.row_start.saturating_add(cell.rows) > 257
                {
                    return Err("named area is outside the grid".to_owned());
                }
                Ok(View::GridSpan {
                    column: Some(cell.column_start),
                    row: Some(cell.row_start),
                    columns: cell.columns,
                    rows: cell.rows,
                    child: Box::new(view),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(View::Grid {
            columns: grid.columns(),
            spacing: 0,
            children: lowered,
        })
    }
}

#[cfg(test)]
mod named_grid_lowering_tests {
    use super::*;

    #[test]
    fn named_grid_lowers_to_real_grid_span_cells() {
        let view = View::named_grid(
            &[("gutter", 1.0), ("content", 4.0), ("footer", 1.0)],
            &[("nav", 1.0), ("main", 3.0), ("aside", 1.0)],
            &[
                ("content", "content", "content", "main", "main"),
                ("header", "gutter", "gutter", "nav", "aside"),
            ],
            vec![
                ("content", View::Text("chart".to_owned())),
                ("header", View::Text("toolbar".to_owned())),
            ],
        )
        .expect("named grid lowers");
        let built = view.build().expect("named grid builds a valid tree");
        let root = &built.tree.root;
        match &root.kind {
            ViewKind::Grid { columns, spacing } => {
                assert_eq!(*columns, 5);
                assert_eq!(*spacing, 0);
            }
            other => panic!("expected Grid, got {other:?}"),
        }
        match &root.children[0].kind {
            ViewKind::GridSpan {
                column,
                row,
                columns,
                rows,
            } => assert_eq!((*column, *row, *columns, *rows), (Some(2), Some(2), 3, 4)),
            other => panic!("expected GridSpan, got {other:?}"),
        }
        match &root.children[1].kind {
            ViewKind::GridSpan {
                column,
                row,
                columns,
                rows,
            } => assert_eq!((*column, *row, *columns, *rows), (Some(1), Some(1), 5, 1)),
            other => panic!("expected GridSpan, got {other:?}"),
        }
    }
}
