use super::*;

impl WidgetRenderer {
    pub(crate) fn create_layout_node_in_parent(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let layout_node = match &node.kind {
            ViewKind::ZStack => {
                if node.children.is_empty() {
                    return Err("ZStack requires at least one child".to_owned());
                }
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                for (child_view, child_node) in
                    node.children.iter().skip(1).zip(children.iter().skip(1))
                {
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
                                | crate::view::CrossAlignment::Baseline => {
                                    (taffy::JustifyContent::FLEX_START, taffy::AlignItems::STRETCH)
                                }
                            };
                            layout.set_content_alignment(
                                *child_node,
                                justify_content,
                                align_items,
                            )?;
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
            ViewKind::Overlay { .. } => {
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
            _ if {
                if let Some(node_id) = self.create_scroll_or_frame_layout_node(layout, node, parent_is_horizontal)? {
                    return Ok(node_id);
                }
                false
            } => unreachable!(),
            ViewKind::Ledger { .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    padding: taffy::geometry::Rect {
                        left: taffy::style::LengthPercentage::length(12.0),
                        right: taffy::style::LengthPercentage::length(12.0),
                        top: taffy::style::LengthPercentage::length(34.0),
                        bottom: taffy::style::LengthPercentage::length(8.0),
                    },
                    gap: taffy::geometry::Size {
                        width: taffy::style::LengthPercentage::length(10.0),
                        height: taffy::style::LengthPercentage::length(10.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Padding { insets } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    padding: taffy::geometry::Rect {
                        left: taffy::style::LengthPercentage::length(insets.left as f32),
                        right: taffy::style::LengthPercentage::length(insets.right as f32),
                        top: taffy::style::LengthPercentage::length(insets.top as f32),
                        bottom: taffy::style::LengthPercentage::length(insets.bottom as f32),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: 0.0,
                    flex_grow: if parent_is_horizontal {
                        0.0
                    } else {
                        node.children.first().map_or(0.0, vertical_flex_grow_weight)
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::SplitPane {
                axis,
                ratio,
                animation,
                ..
            } => {
                let horizontal = *axis == StackAxis::Horizontal;
                let ratio = self.sample_split_pane_ratio(&node.identity, *ratio, animation.clone());
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, horizontal))
                    .collect::<Result<Vec<_>, _>>()?;
                layout.set_flex_basis_percent(children[0], ratio)?;
                layout.set_flex_basis_percent(children[1], 1.0 - ratio)?;
                let style = FlexStyle {
                    flex_direction: if horizontal {
                        taffy::FlexDirection::Row
                    } else {
                        taffy::FlexDirection::Column
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    // REQ-405: never let a tall scroll/frame descendant
                    // inflate the split past the parent's constraints.
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::percent(1.0),
                        height: taffy::style::LengthPercentageAuto::percent(1.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Opacity { .. }
            | ViewKind::Cursor { .. }
            | ViewKind::Tooltip { .. }
            | ViewKind::Scale { .. }
            | ViewKind::Magnify { .. }
            | ViewKind::Liquid { .. }
            | ViewKind::Pendulum { .. }
            | ViewKind::BorderTracer { .. }
            | ViewKind::MotionBlur { .. }
            | ViewKind::PageCurl { .. }
            | ViewKind::Chain { .. }
            | ViewKind::Collision { .. }
            | ViewKind::Flocking { .. }
            | ViewKind::HeightReveal { .. }
            | ViewKind::Minimize { .. }
            | ViewKind::RollingNumber { .. }
            | ViewKind::ChartLine { .. }
            | ViewKind::ProgressMorph { .. }
            | ViewKind::Haze { .. }
            | ViewKind::Glow { .. }
            | ViewKind::Float { .. }
            | ViewKind::Tilt { .. }
            | ViewKind::Orbit { .. }
            | ViewKind::Radiate { .. }
            | ViewKind::Typewriter { .. }
            | ViewKind::Reveal { .. }
            | ViewKind::Material { .. }
            | ViewKind::PointerLighting { .. }
            | ViewKind::BackdropBlur { .. }
            | ViewKind::PaintEffect { .. }
            | ViewKind::Lottie { .. }
            | ViewKind::LevelMeter { .. }
            | ViewKind::HoverAction { .. }
            | ViewKind::AccessibleHitArea { .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_grow: if parent_is_horizontal {
                        0.0
                    } else {
                        node.children.first().map_or(0.0, vertical_flex_grow_weight)
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::GridSpan {
                column,
                row,
                columns,
                rows,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    display: taffy::Display::Flex,
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    grid_column: grid_item_placement(*column, *columns),
                    grid_row: grid_item_placement(*row, *rows),
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Responsive { .. } => {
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
                let style = FlexStyle {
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
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::ZoomLod {
                min_scale,
                max_scale,
            } => {
                // Both branches stay laid out (state retention), but only the
                // branch selected by the current zoom scale takes part in
                // layout so hidden detail has no hit geometry.
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let show_detail = crate::widgets::zoom_lod::lod_allows(
                    *min_scale,
                    *max_scale,
                    self.zoom_lod_scale,
                );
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
                let style = FlexStyle {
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
                    flex_grow: if parent_is_horizontal {
                        1.0
                    } else {
                        vertical_flex_grow_weight(node)
                    },
                    flex_shrink: 1.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::AdaptiveGrid { spec } => {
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
            // REQ-398: runtime-dependent `If(false) { ... }` with no else
            // lowers to an invisible Conditional node with zero children. Keeping
            // it would force Taffy to count a 0x0 child toward `gap`, pushing
            // subsequent siblings down. Drop it from the layout child list entirely.
            ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::Wrap { .. }
            | ViewKind::Grid { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::Conditional { .. }
            | ViewKind::AnimatedVisibility
            | ViewKind::Static => {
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
                let grid_columns = match &node.kind {
                    ViewKind::Grid { columns, .. } => Some(*columns as usize),
                    _ => None,
                };
                // REQ-398: a zero-child Conditional (the Lowering of
                // `If(false)` with no else) has nothing to paint or measure and
                // would still consume a Taffy `gap` slot, shifting siblings by
                // one spacing unit. Drop it from the layout child list instead.
                // Materialize layout nodes for every child (paint/hit walk),
                // then keep only the visible ones as Taffy siblings so the
                // invisible branch consumes no gap in the parent Stack.
                let is_invisible_conditional = |child: &ViewNode| {
                    matches!(&child.kind, ViewKind::Conditional { branch }
                        if child.children.is_empty()
                            && *branch == crate::view::ConditionalBranch::Else)
                };
                let all_children = node
                    .children
                    .iter()
                    .map(|child| {
                        self.create_layout_node_in_parent(
                            layout,
                            child,
                            horizontal || grid_columns.is_some(),
                        )
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let filtered_node_children: Vec<&ViewNode> = node
                    .children
                    .iter()
                    .filter(|child| !is_invisible_conditional(child))
                    .collect();
                let children: Vec<taffy::NodeId> = node
                    .children
                    .iter()
                    .zip(all_children.iter())
                    .filter(|(child, _)| !is_invisible_conditional(child))
                    .map(|(_, id)| *id)
                    .collect();
                // REQ-442: Taffy bottom-aligns row leaves for
                // `align-items: baseline` (a leaf reports its own height as
                // its baseline). Text glyph baselines sit above that edge by a
                // size-dependent amount, so record a corrective paint Y shift
                // that lifts every smaller run onto the largest one's line.
                if horizontal
                    && matches!(
                        &node.kind,
                        ViewKind::AlignedStack {
                            align_items: crate::view::CrossAlignment::Baseline,
                            ..
                        }
                    )
                {
                    // REQ-442: use the *measured* Taffy layout heights, not the
                    // modelled line height. Taffy's text measure function can
                    // produce a different box height, which otherwise leaves
                    // the smaller run's glyph baseline short of the largest.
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
                    let offsets =
                        crate::widgets::baseline::baseline_paint_offsets_with_heights(&metrics);
                    for (child, offset) in filtered_node_children.iter().zip(offsets) {
                        if offset != 0.0 {
                            self.baseline_offsets.insert(child.id, offset);
                        }
                    }
                }
                // Overlays inside condition branches appear wrapped in a
                // Stack (Widget::If lowering); search one wrapper level deep
                // for the overlay so `fill_frame_child` applies there too.
                // An overlay anywhere in the condition's surviving branch needs
                // the ancestor's free space (REQ-375). The branch may be the
                // overlay directly or wrapped in a stack by the lowering.
                let is_overlay = |view: &ViewNode| -> bool {
                    matches!(view.kind, ViewKind::Overlay { .. })
                        || (matches!(&view.kind, ViewKind::Stack { .. })
                            && view.children.first().is_some_and(|inner| {
                                matches!(inner.kind, ViewKind::Overlay { .. })
                            }))
                };

                let conditional_overlay = matches!(node.kind, ViewKind::Conditional { .. })
                    && node.children.iter().any(is_overlay);
                if conditional_overlay {
                    for (child, view) in children.iter().zip(filtered_node_children.iter()) {
                        if is_overlay(view) {
                            // fill_frame_child walks single-child wrappers,
                            // so a Stack wrapper around the Overlay is
                            // filled first and the Overlay inherits it.
                            layout.fill_frame_child(*child, true, true)?;
                        }
                    }
                }
                let centered = matches!(&node.kind, ViewKind::Center);
                let card = matches!(&node.kind, ViewKind::Card | ViewKind::CardStyled { .. });
                let vertical_grow_weight = if !parent_is_horizontal && !horizontal {
                    node.children.iter().map(vertical_flex_grow_weight).sum()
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
                        height: taffy::style::Dimension::auto(),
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
                        // Match the primary container path: callers opt into
                        // centered mixed-height rows through align_items.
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
                    // Containers must be allowed to honor a parent's available
                    // width. Intrinsic min-content widths on nested cards and
                    // stacks otherwise make desktop columns overflow when the
                    // window is resized smaller.
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_shrink: if is_wrap { 1.0 } else { 0.0 },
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
                    // A vertical stack that contains Grow must itself receive
                    // its share of a vertical parent's free space; otherwise
                    // the inner Grow sees only the stack's intrinsic height.
                    flex_grow: if centered || conditional_overlay {
                        1.0
                    } else {
                        vertical_grow_weight
                    },
                    grid_template_columns: grid_columns
                        .map(|columns| vec![taffy::prelude::fr(1.0); columns])
                        .unwrap_or_default(),
                    grid_auto_rows: if grid_columns.is_some() {
                        vec![taffy::prelude::auto()]
                    } else {
                        Vec::new()
                    },
                    grid_auto_flow: taffy::style::GridAutoFlow::Row,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::TextWeighted { text, .. } => {
                let font_size = match &node.kind {
                    ViewKind::Title(_) => self.theme.title_font_size,
                    ViewKind::Caption(_) => self.theme.caption_font_size,
                    ViewKind::TextSized { size, .. } => *size as f32,
                    ViewKind::TextWeighted { size, .. } => *size as f32,
                    _ => self.theme.body_font_size,
                };
                // REQ-478: a Table cell is a grid item whose track is sized by
                // the available panel width. Measure it as a single line (the
                // paint path ellipsizes to the track), instead of the wrapped
                // height that would push the row past its fixed height.
                let line_height = match &node.kind {
                    ViewKind::TextSized { line_height, .. } | ViewKind::TextWeighted { line_height, .. } => line_height.map(|lh| lh as f32),
                    _ => None,
                };
                let table_cell = self.table_cell_paths.contains(&node.identity);
                let (width, height) =
                    if table_cell || matches!(node.kind, ViewKind::SelectableText(_)) {
                        self.measure_text(text, font_size)
                    } else {
                        self.measure_text_wrapped_weighted_with_line_height(
                            text,
                            font_size,
                            self.text_wrap_width,
                            text_weight(&node.kind),
                            line_height,
                        )
                    };
                let flex_shrink = if table_cell || !parent_is_horizontal {
                    1.0
                } else {
                    0.0
                };
                let min_width = if parent_is_horizontal && !table_cell {
                    length(width)
                } else {
                    length(0.0)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            // Table cells stretch to their grid track instead
                            // of carrying the intrinsic text width.
                            width: if table_cell {
                                taffy::style::Dimension::auto()
                            } else {
                                length(width)
                            },
                            height: length(height),
                        },
                        min_size: LayoutSize {
                            width: min_width,
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            _ => {
                if let Some(node_id) =
                    self.create_control_layout_node(layout, node, parent_is_horizontal)?
                {
                    Ok(node_id)
                } else {
                    let children = node
                        .children
                        .iter()
                        .map(|child| self.create_layout_node_in_parent(layout, child, false))
                        .collect::<Result<Vec<_>, _>>()?;
                    let style = FlexStyle {
                        flex_direction: taffy::FlexDirection::Column,
                        align_items: taffy::AlignItems::STRETCH,
                        ..Default::default()
                    };
                    self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
                }
            }
        }?;
        self.layout_nodes.insert(node.id, layout_node);
        Ok(layout_node)
    }
}
