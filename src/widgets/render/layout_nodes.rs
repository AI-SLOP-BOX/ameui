#[path = "layout_nodes/controls.rs"]
mod controls;
#[path = "layout_nodes/scroll_and_frames.rs"]
mod scroll_and_frames;
#[path = "layout_nodes/upsert.rs"]
mod upsert;

use super::*;

impl WidgetRenderer {
    pub fn create_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<taffy::NodeId, String> {
        self.create_layout_node_in_parent(layout, node, false)
    }

    pub(super) fn create_layout_node_in_parent(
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
                if let Some(node_id) =
                    self.create_scroll_or_frame_layout_node(layout, node, parent_is_horizontal)?
                {
                    return Ok(node_id);
                }
                false
            } =>
            {
                unreachable!()
            }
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
            | ViewKind::AnimatedVisibility => {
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
                let (width, height) = if matches!(node.kind, ViewKind::SelectableText(_)) {
                    self.measure_text(text, font_size)
                } else {
                    self.measure_text_wrapped_weighted(
                        text,
                        font_size,
                        self.text_wrap_width,
                        text_weight(&node.kind),
                    )
                };
                let flex_shrink = if parent_is_horizontal { 0.0 } else { 1.0 };
                let min_width = if parent_is_horizontal {
                    length(width)
                } else {
                    length(0.0)
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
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

    pub(crate) fn create_horizontal_virtual_list_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        total_count: usize,
        start_index: usize,
        width: u32,
        height: u32,
        item_width: Option<u32>,
        _overscan: u32,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let range = self
            .virtual_ranges
            .get(&node.identity)
            .cloned()
            .unwrap_or(0..node.children.len().min(1));
        let default_item_width = item_width.unwrap_or(128) as f32;
        let item_width = default_item_width;
        let global_start = start_index.saturating_add(range.start).min(total_count);
        let global_end = start_index
            .saturating_add(range.end)
            .min(total_count)
            .max(global_start);
        // Variable item widths (REQ-354 Phase 2): the scroll extent is the
        // sum of each mounted row's measured width (nodes whose width was
        // never measured fall back to the default). Until the first measure
        // pass lands, the fallback estimate drives the layout.
        let variable_width = matches!(
            &node.kind,
            ViewKind::HorizontalVirtualList {
                variable_width: true,
                ..
            }
        );
        let (leading_width, trailing_width) = if variable_width {
            let mut leading = 0.0_f32;
            let mut trailing = 0.0_f32;
            for index in 0..global_start {
                let measured = self
                    .virtual_item_widths
                    .get(&(node.identity.clone(), index))
                    .copied()
                    .unwrap_or(default_item_width);
                leading += measured;
            }
            for index in global_end..total_count {
                let measured = self
                    .virtual_item_widths
                    .get(&(node.identity.clone(), index))
                    .copied()
                    .unwrap_or(default_item_width);
                trailing += measured;
            }
            (leading, trailing)
        } else {
            (
                global_start as f32 * item_width,
                total_count.saturating_sub(global_end) as f32 * item_width,
            )
        };

        let leading_style = FlexStyle {
            size: LayoutSize {
                width: length(leading_width),
                height: taffy::style::Dimension::percent(1.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        };
        let leading = layout.upsert(
            self.virtual_leading_nodes.get(&node.identity).copied(),
            leading_style,
            &[],
        )?;
        self.virtual_leading_nodes
            .insert(node.identity.clone(), leading);

        let trailing_style = FlexStyle {
            size: LayoutSize {
                width: length(trailing_width),
                height: taffy::style::Dimension::percent(1.0),
            },
            flex_shrink: 0.0,
            ..Default::default()
        };
        let trailing = layout.upsert(
            self.virtual_trailing_nodes.get(&node.identity).copied(),
            trailing_style,
            &[],
        )?;
        self.virtual_trailing_nodes
            .insert(node.identity.clone(), trailing);

        // Horizontal virtual list rows scroll outward instead of shrinking to
        // fit the viewport, so children keep their natural or declared width.
        let body_children = node
            .children
            .iter()
            .skip(range.start)
            .take(range.end.saturating_sub(range.start))
            .map(|child| self.create_layout_node_in_parent(layout, child, false))
            .collect::<Result<Vec<_>, _>>()?;
        let mut children = Vec::with_capacity(body_children.len() + 2);
        if leading_width > 0.0 {
            children.push(leading);
        }
        children.extend(body_children);
        if trailing_width > 0.0 {
            children.push(trailing);
        }

        let style = FlexStyle {
            flex_direction: taffy::FlexDirection::Row,
            size: LayoutSize {
                width: length(width as f32),
                height: length(height as f32),
            },
            min_size: LayoutSize {
                width: length(width as f32),
                height: length(height as f32),
            },
            max_size: LayoutSize {
                width: length(width as f32),
                height: length(height as f32),
            },
            flex_shrink: 0.0,
            align_items: taffy::AlignItems::STRETCH,
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_virtual_list_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        height: u32,
        row_height: u32,
        grid: Option<&crate::view::AdaptiveGridSpec>,
        variable_height: bool,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let range = self
            .virtual_ranges
            .get(&node.identity)
            .cloned()
            .unwrap_or(0..node.children.len().min(1));
        let row_height_f = row_height as f32;
        let (total_count, start_index) = match node.kind {
            ViewKind::VirtualList {
                total_count,
                start_index,
                ..
            } => (total_count, start_index),
            _ => (node.children.len(), 0),
        };
        let global_start = start_index.saturating_add(range.start).min(total_count);
        let global_end = start_index.saturating_add(range.end).min(total_count);
        // Grid virtualization wraps the window into resolved columns; the
        // scroll extent is rows-of-grid × estimated item height.
        let columns = grid.map_or(1, |spec| {
            crate::layout::AdaptiveGridMetrics::resolve(
                1200.0,
                spec.min_item_width,
                spec.max_item_width,
                spec.max_columns,
                spec.spacing,
                1,
            )
            .map_or(1, |metrics| metrics.columns)
        });
        let (content_height, leading_height, trailing_height) = if variable_height && grid.is_none()
        {
            let mut content = 0.0_f32;
            let mut leading = 0.0_f32;
            let mut trailing = 0.0_f32;
            for index in 0..total_count {
                let row_height = self
                    .virtual_row_heights
                    .get(&(node.identity.clone(), index))
                    .copied()
                    .unwrap_or(row_height_f);
                content += row_height;
                if index < global_start {
                    leading += row_height;
                }
                if index >= global_end {
                    trailing += row_height;
                }
            }
            (content, leading, trailing)
        } else {
            (
                (total_count as f32 / columns.max(1) as f32).ceil() * row_height_f,
                global_start as f32 * row_height_f,
                total_count.saturating_sub(global_end) as f32 * row_height_f,
            )
        };

        let leading_style = FlexStyle {
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(leading_height),
            },
            flex_shrink: 0.0,
            ..Default::default()
        };
        let leading = layout.upsert(
            self.virtual_leading_nodes.get(&node.identity).copied(),
            leading_style,
            &[],
        )?;
        self.virtual_leading_nodes
            .insert(node.identity.clone(), leading);

        let mut content_children = Vec::with_capacity(range.len() + 2);
        content_children.push(leading);
        for child in &node.children[range.clone()] {
            let child_layout = self.create_layout_node_in_parent(layout, child, false)?;
            if grid.is_none() && !variable_height {
                layout.set_fixed_height(child_layout, row_height_f)?;
            }
            content_children.push(child_layout);
        }

        let trailing_style = FlexStyle {
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(trailing_height),
            },
            flex_shrink: 0.0,
            ..Default::default()
        };
        let trailing = layout.upsert(
            self.virtual_trailing_nodes.get(&node.identity).copied(),
            trailing_style,
            &[],
        )?;
        self.virtual_trailing_nodes
            .insert(node.identity.clone(), trailing);
        content_children.push(trailing);

        let content_style = if grid.is_some() {
            let track = match grid.and_then(|spec| spec.max_item_width) {
                Some(maximum) => taffy::prelude::minmax(
                    taffy::prelude::length(grid.map_or(0.0, |spec| spec.min_item_width as f32)),
                    taffy::prelude::length(maximum as f32),
                ),
                None => taffy::prelude::fr(1.0),
            };
            FlexStyle {
                display: taffy::Display::Grid,
                grid_template_columns: vec![track; columns],
                grid_auto_flow: taffy::style::GridAutoFlow::Row,
                grid_auto_rows: vec![taffy::prelude::auto()],
                gap: taffy::geometry::Size {
                    width: taffy::style::LengthPercentage::length(
                        grid.map_or(0.0, |spec| spec.spacing as f32),
                    ),
                    height: taffy::style::LengthPercentage::length(
                        grid.map_or(0.0, |spec| spec.spacing as f32),
                    ),
                },
                align_items: taffy::AlignItems::STRETCH,
                size: LayoutSize {
                    width: taffy::style::Dimension::percent(1.0),
                    height: length(content_height),
                },
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::length(content_height),
                },
                flex_shrink: 0.0,
                ..Default::default()
            }
        } else {
            FlexStyle {
                flex_direction: taffy::FlexDirection::Column,
                align_items: taffy::AlignItems::STRETCH,
                size: LayoutSize {
                    width: taffy::style::Dimension::percent(1.0),
                    height: length(content_height),
                },
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::length(content_height),
                },
                flex_shrink: 0.0,
                ..Default::default()
            }
        };
        let content = layout.upsert(
            self.virtual_content_nodes.get(&node.identity).copied(),
            content_style,
            &content_children,
        )?;
        self.virtual_content_nodes
            .insert(node.identity.clone(), content);

        let style = FlexStyle {
            flex_direction: taffy::FlexDirection::Column,
            align_items: taffy::AlignItems::STRETCH,
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(height.max(1) as f32),
            },
            min_size: LayoutSize {
                width: length(0.0),
                height: taffy::style::LengthPercentageAuto::length(1.0),
            },
            overflow: taffy::geometry::Point {
                x: taffy::style::Overflow::Hidden,
                y: taffy::style::Overflow::Hidden,
            },
            flex_shrink: 1.0,
            ..Default::default()
        };
        self.upsert_layout_node(layout, node, style, &[content], parent_is_horizontal)
    }
}
