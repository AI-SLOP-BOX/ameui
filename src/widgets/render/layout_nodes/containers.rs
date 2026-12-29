use super::*;

/// Returns true when a child is an inactive conditional branch (including the
/// empty `VStack` sentinel emitted by constant-folded `If(false)` with no else)
/// so it consumes no spacing slot in its parent Stack, Grid, or Wrap.
fn is_invisible_layout_child(child: &ViewNode) -> bool {
    match &child.kind {
        ViewKind::Conditional { branch } => {
            (child.children.is_empty() && *branch == crate::view::ConditionalBranch::Else)
                || (!child.children.is_empty()
                    && child.children.iter().all(is_invisible_layout_child))
        }
        ViewKind::VStack => child.children.is_empty(),
        _ => false,
    }
}

impl WidgetRenderer {
    pub(super) fn create_zstack_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        if node.children.is_empty() {
            return Err("ZStack requires at least one child".to_owned());
        }
        let children = node
            .children
            .iter()
            .map(|child| self.create_layout_node_in_parent(layout, child, false))
            .collect::<Result<Vec<_>, _>>()?;
        for (child_view, child_node) in node.children.iter().skip(1).zip(children.iter().skip(1)) {
            if !matches!(child_view.kind, ViewKind::Positioned { .. }) {
                layout.set_absolute_fill(*child_node)?;
                // REQ-712: the aligned wrapper is now edge-to-edge, so
                // `.align(center)` has to move its own content too.
                // Doing this here (and only here) keeps ordinary stacks
                // on their original stretch behaviour.
                if let ViewKind::Aligned { alignment } = child_view.kind {
                    let (justify_content, align_items) = match alignment {
                        crate::view::CrossAlignment::Start => (
                            taffy::JustifyContent::FLEX_START,
                            taffy::AlignItems::FLEX_START,
                        ),
                        crate::view::CrossAlignment::Center => {
                            (taffy::JustifyContent::CENTER, taffy::AlignItems::CENTER)
                        }
                        crate::view::CrossAlignment::End => {
                            (taffy::JustifyContent::FLEX_END, taffy::AlignItems::FLEX_END)
                        }
                        crate::view::CrossAlignment::Stretch
                        | crate::view::CrossAlignment::Baseline => (
                            taffy::JustifyContent::FLEX_START,
                            taffy::AlignItems::STRETCH,
                        ),
                    };
                    layout.set_content_alignment(*child_node, justify_content, align_items)?;
                }
            }
        }
        let style = FlexStyle {
            flex_direction: taffy::FlexDirection::Column,
            position: taffy::style::Position::Relative,
            min_size: LayoutSize {
                width: length(0.0),
                height: length(0.0),
            },
            align_items: taffy::AlignItems::STRETCH,
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    pub(super) fn create_overlay_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        if node.children.len() != 2 {
            return Err("overlay requires exactly a base and foreground child".to_owned());
        }
        let children = node
            .children
            .iter()
            .map(|child| self.create_layout_node_in_parent(layout, child, false))
            .collect::<Result<Vec<_>, _>>()?;
        if let (Some(foreground), Some(content)) = (
            node.children.get(1),
            node.children
                .get(1)
                .and_then(|center| center.children.first()),
        ) && matches!(foreground.kind, ViewKind::Center)
            && let Some(content_layout) = self.layout_nodes.get(&content.id)
        {
            // Overlay constructors insert an auto-sized scroll viewport here.
            // It stays compact for short dialogs and becomes scrollable at the cap.
            layout.constrain_to_parent_fraction(*content_layout, 0.92, 0.88)?;
        }
        // Base child flows normally so it carries the overlay's
        // intrinsic height; the dialog/foreground child floats
        // absolutely on top. `align_items: Stretch` gives the base
        // the overlay's width.
        if let Some(base) = children.first() {
            layout.constrain_overlay_base(*base)?;
        }
        if let Some(foreground) = children.get(1) {
            layout.set_absolute_fill(*foreground)?;
        }
        let style = FlexStyle {
            flex_direction: taffy::FlexDirection::Column,
            position: taffy::style::Position::Relative,
            size: LayoutSize {
                width: taffy::style::Dimension::auto(),
                height: taffy::style::Dimension::auto(),
            },
            flex_grow: 1.0,
            min_size: LayoutSize {
                width: length(0.0),
                height: length(0.0),
            },
            align_items: taffy::AlignItems::STRETCH,
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    pub(super) fn create_responsive_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        if node.children.is_empty() {
            return Err("Responsive requires a wide branch".to_owned());
        }
        let children = node
            .children
            .iter()
            .map(|child| self.create_layout_node_in_parent(layout, child, false))
            .collect::<Result<Vec<_>, _>>()?;
        for (index, child_layout) in children.iter().enumerate() {
            layout.set_display(
                *child_layout,
                if index + 1 == children.len() {
                    taffy::style::Display::Flex
                } else {
                    taffy::style::Display::None
                },
            )?;
        }
        let style = self.branch_switch_container_style(node, parent_is_horizontal);
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    pub(super) fn create_zoom_lod_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        min_scale: f32,
        max_scale: f32,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        // Both branches stay laid out (state retention), but only the
        // branch selected by the current zoom scale takes part in
        // layout so hidden detail has no hit geometry.
        let children = node
            .children
            .iter()
            .map(|child| self.create_layout_node_in_parent(layout, child, false))
            .collect::<Result<Vec<_>, _>>()?;
        let show_detail =
            crate::widgets::zoom_lod::lod_allows(min_scale, max_scale, self.zoom_lod_scale);
        for (index, child_layout) in children.iter().enumerate() {
            let visible = (index == 0) == show_detail;
            layout.set_display(
                *child_layout,
                if visible {
                    taffy::style::Display::Flex
                } else {
                    taffy::style::Display::None
                },
            )?;
        }
        let style = self.branch_switch_container_style(node, parent_is_horizontal);
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    fn branch_switch_container_style(
        &self,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> FlexStyle {
        FlexStyle {
            flex_direction: taffy::FlexDirection::Column,
            align_items: taffy::AlignItems::STRETCH,
            justify_content: taffy::JustifyContent::FLEX_START,
            size: LayoutSize {
                width: if parent_is_horizontal {
                    taffy::style::Dimension::auto()
                } else {
                    taffy::style::Dimension::percent(1.0)
                },
                height: taffy::style::Dimension::auto(),
            },
            min_size: LayoutSize {
                width: length(0.0),
                height: length(0.0),
            },
            // A responsive child must see the width the parent offers,
            // not just the intrinsic width of its widest branch.
            flex_grow: if parent_is_horizontal {
                1.0
            } else {
                vertical_flex_grow_weight(node)
            },
            flex_shrink: 1.0,
            ..Default::default()
        }
    }

    pub(super) fn create_adaptive_grid_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        spec: &crate::view::AdaptiveGridSpec,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let children = node
            .children
            .iter()
            .map(|child| self.create_layout_node_in_parent(layout, child, false))
            .collect::<Result<Vec<_>, _>>()?;
        let track = match spec.max_item_width {
            Some(maximum) => taffy::prelude::minmax(
                taffy::prelude::length(spec.min_item_width as f32),
                taffy::prelude::length(maximum as f32),
            ),
            None => taffy::prelude::fr(1.0),
        };
        let style = FlexStyle {
            display: taffy::Display::Grid,
            grid_template_columns: vec![track; spec.max_columns as usize],
            grid_auto_flow: taffy::style::GridAutoFlow::Row,
            grid_auto_rows: vec![taffy::prelude::auto()],
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: taffy::style::Dimension::auto(),
            },
            gap: taffy::geometry::Size {
                width: taffy::style::LengthPercentage::length(spec.spacing as f32),
                height: taffy::style::LengthPercentage::length(spec.spacing as f32),
            },
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    pub(super) fn create_stack_or_card_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let is_wrap = matches!(node.kind, ViewKind::Wrap { .. });
        let horizontal = matches!(&node.kind, ViewKind::HStack | ViewKind::Wrap { .. })
            || matches!(
                &node.kind,
                ViewKind::Stack {
                    axis: StackAxis::Horizontal,
                    ..
                } | ViewKind::AlignedStack {
                    axis: StackAxis::Horizontal,
                    ..
                }
            );
        let (grid_columns, grid_rows) = match &node.kind {
            ViewKind::Grid { columns, .. } => {
                let rows = node
                    .children
                    .iter()
                    .filter_map(|child| match &child.kind {
                        ViewKind::GridSpan { row, rows, .. } => {
                            let start = row.unwrap_or(1).saturating_sub(1);
                            Some(start.saturating_add(*rows) as usize)
                        }
                        _ => None,
                    })
                    .max();
                (Some(*columns as usize), rows)
            }
            _ => (None, None),
        };
        // REQ-398: a zero-child Conditional (the Lowering of
        // `If(false)` with no else) has nothing to paint or measure and
        // would still consume a Taffy `gap` slot, shifting siblings by
        // one spacing unit. Drop it from the layout child list instead.
        // Materialize layout nodes for every child (paint/hit walk),
        // then keep only the visible ones as Taffy siblings so the
        // invisible branch consumes no gap in the parent Stack.
        let is_invisible_conditional = is_invisible_layout_child;
        let mut all_children = Vec::with_capacity(node.children.len());
        let mut wrap_taffy_children = Vec::new();
        for child in &node.children {
            if is_wrap && matches!(child.kind, ViewKind::ForEach) {
                let child_id =
                    self.collect_wrap_foreach_children(layout, child, &mut wrap_taffy_children)?;
                all_children.push(child_id);
            } else {
                let child_id = self.create_layout_node_in_parent(
                    layout,
                    child,
                    horizontal || grid_columns.is_some(),
                )?;
                all_children.push(child_id);
                if is_wrap && !is_invisible_conditional(child) {
                    wrap_taffy_children.push(child_id);
                }
            }
        }
        let filtered_node_children: Vec<&ViewNode> = node
            .children
            .iter()
            .filter(|child| !is_invisible_conditional(child))
            .collect();
        let children: Vec<taffy::NodeId> = if is_wrap {
            wrap_taffy_children
        } else {
            node.children
                .iter()
                .zip(all_children.iter())
                .filter(|(child, _)| !is_invisible_conditional(child))
                .map(|(_, id)| *id)
                .collect()
        };
        // REQ-442: Taffy bottom-aligns row leaves for `align-items: baseline`.
        // Record a corrective paint Y shift that lifts smaller runs onto the largest line.
        if horizontal
            && matches!(
                &node.kind,
                ViewKind::AlignedStack {
                    align_items: crate::view::CrossAlignment::Baseline,
                    ..
                }
            )
        {
            let metrics: Vec<(f32, f32, f32)> = filtered_node_children
                .iter()
                .zip(children.iter())
                .map(|(child, id)| -> Result<(f32, f32, f32), String> {
                    let (font_size, line_height) =
                        crate::widgets::baseline::text_layout_metrics(&child.kind)
                            .unwrap_or((0.0, 0.0));
                    let layout_height = layout.layout(*id)?.size.height;
                    Ok((font_size, line_height, layout_height))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let offsets = crate::widgets::baseline::baseline_paint_offsets_with_heights(&metrics);
            for (child, offset) in filtered_node_children.iter().zip(offsets) {
                if offset != 0.0 {
                    self.baseline_offsets.insert(child.id, offset);
                }
            }
        }
        // An overlay anywhere in a condition's surviving branch needs
        // the ancestor's free space (REQ-375).
        let is_overlay = |view: &ViewNode| -> bool {
            matches!(view.kind, ViewKind::Overlay { .. })
                || (matches!(&view.kind, ViewKind::Stack { .. })
                    && view
                        .children
                        .first()
                        .is_some_and(|inner| matches!(inner.kind, ViewKind::Overlay { .. })))
        };
        let conditional_overlay = matches!(node.kind, ViewKind::Conditional { .. })
            && node.children.iter().any(is_overlay);
        if conditional_overlay {
            for (child, view) in children.iter().zip(filtered_node_children.iter()) {
                if is_overlay(view) {
                    layout.fill_frame_child(*child, true, true)?;
                }
            }
        }
        let centered = matches!(&node.kind, ViewKind::Center);
        let card = matches!(&node.kind, ViewKind::Card | ViewKind::CardStyled { .. });
        let vertical_grow_weight = if !parent_is_horizontal && !horizontal {
            node.children.iter().map(vertical_flex_grow_weight).sum()
        } else if !parent_is_horizontal && horizontal && !is_wrap {
            node.children
                .iter()
                .map(horizontal_child_vertical_fill_weight)
                .fold(0.0_f32, f32::max)
        } else {
            0.0
        };
        let card_spacing = match &node.kind {
            ViewKind::CardStyled { spacing, .. } => spacing.unwrap_or(8) as f32,
            _ => 8.0,
        };
        let stack_spacing = match &node.kind {
            ViewKind::Stack { spacing, .. } | ViewKind::AlignedStack { spacing, .. } => {
                *spacing as f32
            }
            ViewKind::Grid { spacing, .. } => *spacing as f32,
            ViewKind::Wrap { item_spacing, .. } => *item_spacing as f32,
            _ if horizontal => 10.0,
            _ => 12.0,
        };
        let style = FlexStyle {
            display: if grid_columns.is_some() {
                taffy::Display::Grid
            } else {
                taffy::Display::Flex
            },
            flex_direction: if horizontal {
                taffy::FlexDirection::Row
            } else {
                taffy::FlexDirection::Column
            },
            flex_wrap: if is_wrap {
                taffy::FlexWrap::Wrap
            } else {
                taffy::FlexWrap::NoWrap
            },
            size: LayoutSize {
                width: if is_wrap {
                    taffy::style::Dimension::percent(1.0)
                } else {
                    taffy::style::Dimension::auto()
                },
                height: if grid_rows.is_some() {
                    taffy::style::Dimension::percent(1.0)
                } else {
                    taffy::style::Dimension::auto()
                },
            },
            align_items: match &node.kind {
                ViewKind::AlignedStack {
                    align_items: alignment,
                    ..
                } => match alignment {
                    crate::view::CrossAlignment::Start => taffy::AlignItems::FLEX_START,
                    crate::view::CrossAlignment::Center => taffy::AlignItems::CENTER,
                    crate::view::CrossAlignment::End => taffy::AlignItems::FLEX_END,
                    crate::view::CrossAlignment::Stretch => taffy::AlignItems::STRETCH,
                    crate::view::CrossAlignment::Baseline => taffy::AlignItems::BASELINE,
                },
                _ if centered => taffy::AlignItems::CENTER,
                _ if card => taffy::AlignItems::STRETCH,
                _ if horizontal => taffy::AlignItems::FLEX_START,
                _ => taffy::AlignItems::STRETCH,
            },
            justify_content: if centered {
                taffy::JustifyContent::CENTER
            } else {
                taffy::JustifyContent::FLEX_START
            },
            gap: LayoutSize {
                width: length(if let ViewKind::Wrap { item_spacing, .. } = &node.kind {
                    *item_spacing as f32
                } else if horizontal || grid_columns.is_some() {
                    stack_spacing
                } else {
                    0.0
                }),
                height: length(if let ViewKind::Wrap { line_spacing, .. } = &node.kind {
                    *line_spacing as f32
                } else if grid_columns.is_some() {
                    stack_spacing
                } else if horizontal || centered {
                    0.0
                } else if card {
                    card_spacing
                } else {
                    stack_spacing
                }),
            },
            min_size: LayoutSize {
                width: length(0.0),
                height: length(0.0),
            },
            flex_shrink: if is_wrap || vertical_grow_weight > 0.0 {
                1.0
            } else {
                0.0
            },
            padding: if card {
                let panel_padding_x = match &node.kind {
                    ViewKind::CardStyled {
                        padding: Some(padding),
                        ..
                    } => *padding as f32,
                    _ => self.theme.panel_padding_x as f32,
                };
                let panel_padding_y = match &node.kind {
                    ViewKind::CardStyled {
                        padding: Some(padding),
                        ..
                    } => *padding as f32,
                    _ => self.theme.panel_padding_y as f32,
                };
                taffy::geometry::Rect {
                    left: taffy::style::LengthPercentage::length(panel_padding_x),
                    right: taffy::style::LengthPercentage::length(panel_padding_x),
                    top: taffy::style::LengthPercentage::length(panel_padding_y),
                    bottom: taffy::style::LengthPercentage::length(panel_padding_y),
                }
            } else {
                taffy::geometry::Rect {
                    left: taffy::style::LengthPercentage::length(0.0),
                    right: taffy::style::LengthPercentage::length(0.0),
                    top: taffy::style::LengthPercentage::length(0.0),
                    bottom: taffy::style::LengthPercentage::length(0.0),
                }
            },
            flex_grow: if centered || conditional_overlay {
                1.0
            } else {
                vertical_grow_weight
            },
            grid_template_columns: grid_columns
                .map(|columns| vec![taffy::prelude::fr(1.0); columns])
                .unwrap_or_default(),
            grid_template_rows: grid_rows
                .map(|rows| vec![taffy::prelude::fr(1.0); rows])
                .unwrap_or_default(),
            grid_auto_rows: if grid_columns.is_some() && grid_rows.is_none() {
                vec![taffy::prelude::auto()]
            } else {
                Vec::new()
            },
            grid_auto_flow: taffy::style::GridAutoFlow::Row,
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    fn collect_wrap_foreach_children(
        &mut self,
        layout: &mut LayoutTree,
        foreach_node: &ViewNode,
        out_taffy_children: &mut Vec<taffy::NodeId>,
    ) -> Result<taffy::NodeId, String> {
        let is_invisible_conditional = is_invisible_layout_child;
        for child in &foreach_node.children {
            if matches!(child.kind, ViewKind::ForEach) {
                self.collect_wrap_foreach_children(layout, child, out_taffy_children)?;
            } else {
                let child_id = self.create_layout_node_in_parent(layout, child, true)?;
                if !is_invisible_conditional(child) {
                    out_taffy_children.push(child_id);
                }
            }
        }
        let layout_node =
            self.upsert_layout_node(layout, foreach_node, FlexStyle::default(), &[], true)?;
        self.layout_nodes.insert(foreach_node.id, layout_node);
        Ok(layout_node)
    }
}

#[cfg(test)]
mod wrap_foreach_tests {
    use crate::app::Viewport;
    use crate::lang::compile;
    use crate::testing::UiTestHarness;

    #[test]
    fn wrap_flows_children_generated_by_foreach() {
        let source = r#"
app WrapForEachRepro {
  window { title: "Wrap ForEach" size: 640, 300 min_size: 320, 200 }
  theme dark;
  record Item { id: String; label: String; }
  bind items: List<Item> = [
    { id: "a", label: "Alpha" },
    { id: "b", label: "Beta" },
    { id: "c", label: "Gamma" },
    { id: "d", label: "Delta" }
  ];
  action noop;
  view {
    VStack(spacing: 8) {
      Wrap(item_spacing: 6, line_spacing: 6) {
        ForEach(items, item, key: id) {
          Button("{item.label}", action: noop, tone: secondary, size: small)
        }
      }
    }
  }
}
"#;
        let runtime = compile("wrap_foreach.ame", source).expect("compile");
        let harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 640,
                height: 300,
            },
        )
        .expect("harness");
        let bounds_for = |label: &str| {
            let id = harness
                .find_button(label)
                .unwrap_or_else(|| panic!("missing button `{label}`"));
            harness.layout_metrics(id).unwrap().bounds
        };

        let a = bounds_for("Alpha");
        let b = bounds_for("Beta");
        let c = bounds_for("Gamma");
        let d = bounds_for("Delta");

        // All 4 small buttons fit easily on a single 640px row, so they must share the same y
        // and advance monotonically along x (with item_spacing: 6).
        assert!(
            (a[1] - b[1]).abs() < 0.5 && (b[1] - c[1]).abs() < 0.5 && (c[1] - d[1]).abs() < 0.5,
            "ForEach children inside Wrap stacked vertically instead of flowing horizontally: a={a:?}, b={b:?}, c={c:?}, d={d:?}"
        );
        assert!(
            a[0] + a[2] <= b[0] + 0.5 && b[0] + b[2] <= c[0] + 0.5 && c[0] + c[2] <= d[0] + 0.5,
            "ForEach children inside Wrap did not advance left-to-right: a={a:?}, b={b:?}, c={c:?}, d={d:?}"
        );
    }

    #[test]
    fn false_if_branches_consume_no_vstack_spacing() {
        let source = r#"
app FalseIfSpacingRepro {
  window { title: "Probe" size: 400, 400 min_size: 320, 200 }
  view {
    VStack(spacing: 8) {
      Caption("BEFORE")
      If(false) { Caption("a") }
      If(false) { Caption("b") }
      If(false) { Caption("c") }
      If(false) { Caption("d") }
      If(false) { Caption("e") }
      If(false) { Caption("f") }
      Caption("AFTER")
    }
  }
}
"#;
        let runtime = compile("false_if_spacing.ame", source).expect("compile");
        let mut harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 400,
                height: 400,
            },
        )
        .expect("harness");
        let report = harness.measurement_report().expect("report");
        let bounds_for = |label: &str| {
            report
                .nodes
                .iter()
                .find(|node| node.label.as_deref() == Some(label))
                .and_then(|node| node.geometry.as_ref())
                .unwrap_or_else(|| panic!("missing caption `{label}`"))
                .bounds
        };
        let before = bounds_for("BEFORE");
        let after = bounds_for("AFTER");
        let gap = after[1] - (before[1] + before[3]);
        assert!(
            (gap - 8.0).abs() < 0.5,
            "expected a single 8px spacing gap between BEFORE and AFTER, got {gap} (before={before:?}, after={after:?})"
        );
    }
}
