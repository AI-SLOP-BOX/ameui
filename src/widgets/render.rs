use super::*;

fn text_weight(kind: &ViewKind) -> TextWeight {
    match kind {
        ViewKind::TextWeighted { weight, .. } => *weight,
        _ => TextWeight::Regular,
    }
}

fn cosmic_weight(weight: TextWeight) -> Weight {
    match weight {
        TextWeight::Regular => Weight::NORMAL,
        TextWeight::Medium => Weight::MEDIUM,
        TextWeight::Semibold => Weight::SEMIBOLD,
        TextWeight::Bold => Weight::BOLD,
    }
}

impl WidgetRenderer {
    pub(super) fn draw_pointer_drag_ghost(&mut self, scene: &mut Scene, viewport: Viewport) {
        let Some((source_width, source_height, current_x, current_y, payload)) = self
            .pending_pointer_drag
            .as_ref()
            .filter(|drag| drag.active)
            .map(|drag| {
                (
                    drag.source_width,
                    drag.source_height,
                    drag.current_x,
                    drag.current_y,
                    drag.payload.clone(),
                )
            })
        else {
            return;
        };

        // Keep the preview compact even when the source is a large panel. The
        // payload gives applications a stable, useful label without retaining
        // and re-rendering an arbitrary subtree during pointer movement.
        let width = if source_width.is_finite() {
            source_width.clamp(144.0, 280.0)
        } else {
            200.0
        };
        let height = if source_height.is_finite() {
            source_height.clamp(40.0, 64.0)
        } else {
            48.0
        };
        let max_x = (viewport.width as f32 - width - 8.0).max(8.0);
        let max_y = (viewport.height as f32 - height - 8.0).max(8.0);
        let x = (current_x as f32 + 14.0).clamp(8.0, max_x);
        let y = (current_y as f32 + 14.0).clamp(8.0, max_y);
        let shadow = RoundedRect::new(
            f64::from(x + 2.0),
            f64::from(y + 4.0),
            f64::from(x + width + 2.0),
            f64::from(y + height + 4.0),
            9.0,
        );
        let card = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            9.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(0, 0, 0, 110),
            None,
            &shadow,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(35, 38, 45, 224),
            None,
            &card,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.5),
            Affine::IDENTITY,
            Color::from_rgba8(255, 255, 255, 150),
            None,
            &card,
        );
        self.draw_text(
            scene,
            &payload,
            x + 13.0,
            y + 7.0,
            (width - 26.0).max(1.0),
            (height - 14.0).max(1.0),
            self.theme.body_font_size,
            self.theme.text,
            Wrap::WordOrGlyph,
        );
    }

    pub(super) fn create_layout_node(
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
            ViewKind::Positioned {
                top,
                right,
                bottom,
                left,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    position: taffy::style::Position::Absolute,
                    inset: taffy::geometry::Rect {
                        top: top.map_or_else(taffy::style::LengthPercentageAuto::auto, |v| {
                            taffy::style::LengthPercentageAuto::length(v as f32)
                        }),
                        right: right.map_or_else(taffy::style::LengthPercentageAuto::auto, |v| {
                            taffy::style::LengthPercentageAuto::length(v as f32)
                        }),
                        bottom: bottom.map_or_else(taffy::style::LengthPercentageAuto::auto, |v| {
                            taffy::style::LengthPercentageAuto::length(v as f32)
                        }),
                        left: left.map_or_else(taffy::style::LengthPercentageAuto::auto, |v| {
                            taffy::style::LengthPercentageAuto::length(v as f32)
                        }),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_shrink: 0.0,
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
                for child in &children {
                    layout.set_absolute_fill(*child)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    position: taffy::style::Position::Relative,
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::percent(1.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::ScrollView { height, .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    size: LayoutSize {
                        // A vertical scroll region occupies its parent's width;
                        // leaving this intrinsic makes long descendants widen
                        // the scroll content and get clipped instead of wrap.
                        width: taffy::style::Dimension::percent(1.0),
                        height: length((*height).max(1) as f32),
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
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::HorizontalScrollView { width } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, true))
                    .collect::<Result<Vec<_>, _>>()?;
                for child in &children {
                    layout.set_flex_shrink(*child, 0.0)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Row,
                    align_items: taffy::AlignItems::STRETCH,
                    size: LayoutSize {
                        width: length((*width).max(1) as f32),
                        height: taffy::style::Dimension::percent(1.0),
                    },
                    min_size: LayoutSize {
                        width: length(1.0),
                        height: length(0.0),
                    },
                    overflow: taffy::geometry::Point {
                        x: taffy::style::Overflow::Hidden,
                        y: taffy::style::Overflow::Hidden,
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::VirtualList {
                height, row_height, ..
            } => self.create_virtual_list_layout(
                layout,
                node,
                *height,
                *row_height,
                parent_is_horizontal,
            ),
            ViewKind::Frame { width, height } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first()
                    && (width.is_some() || height.is_some())
                {
                    layout.fill_frame_child(*child, width.is_some(), height.is_some())?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    size: LayoutSize {
                        width: width.map_or_else(taffy::style::Dimension::auto, |value| {
                            length(value as f32)
                        }),
                        height: height.map_or_else(taffy::style::Dimension::auto, |value| {
                            length(value as f32)
                        }),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    justify_content: taffy::JustifyContent::FLEX_START,
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Grow { weight } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| {
                        self.create_layout_node_in_parent(layout, child, parent_is_horizontal)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.set_grow_item(*child, 1.0, parent_is_horizontal)?;
                    layout.fill_frame_child(*child, parent_is_horizontal, !parent_is_horizontal)?;
                }
                let style = FlexStyle {
                    flex_direction: if parent_is_horizontal {
                        taffy::FlexDirection::Row
                    } else {
                        taffy::FlexDirection::Column
                    },
                    flex_basis: length(0.0),
                    flex_grow: *weight as f32,
                    flex_shrink: 1.0,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Aligned { alignment } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let align_self = match alignment {
                    crate::view::CrossAlignment::Start => taffy::AlignSelf::START,
                    crate::view::CrossAlignment::Center => taffy::AlignSelf::CENTER,
                    crate::view::CrossAlignment::End => taffy::AlignSelf::END,
                    crate::view::CrossAlignment::Stretch => taffy::AlignSelf::STRETCH,
                    crate::view::CrossAlignment::Baseline => taffy::AlignSelf::BASELINE,
                };
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_self: Some(align_self),
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::MaxWidth { width } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::auto(),
                    },
                    max_size: LayoutSize {
                        width: length((*width).max(1) as f32),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::LayoutLimits {
                min_width,
                max_width,
                min_height,
                max_height,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let dimension = |value: Option<u32>| {
                    value.map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                        taffy::style::LengthPercentageAuto::length(value as f32)
                    })
                };
                let style = FlexStyle {
                    min_size: LayoutSize {
                        width: min_width.map_or(length(0.0), |value| length(value as f32)),
                        height: dimension(*min_height),
                    },
                    max_size: LayoutSize {
                        width: dimension(*max_width),
                        height: dimension(*max_height),
                    },
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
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
                let ratio = self.sample_split_pane_ratio(&node.identity, *ratio, *animation);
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
                    flex_grow: 1.0,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::Opacity { .. } => {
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
            ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::Wrap { .. }
            | ViewKind::Grid { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::Conditional { .. } => {
                let is_wrap = matches!(node.kind, ViewKind::Wrap { .. });
                let horizontal = matches!(&node.kind, ViewKind::HStack | ViewKind::Wrap { .. })
                    || matches!(
                        &node.kind,
                        ViewKind::Stack {
                            axis: StackAxis::Horizontal,
                            ..
                        }
                        | ViewKind::AlignedStack {
                            axis: StackAxis::Horizontal,
                            ..
                        }
                    );
                let grid_columns = match &node.kind {
                    ViewKind::Grid { columns, .. } => Some(*columns as usize),
                    _ => None,
                };
                let children = node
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
                let conditional_overlay = matches!(node.kind, ViewKind::Conditional { .. })
                    && node
                        .children
                        .first()
                        .is_some_and(|child| matches!(child.kind, ViewKind::Overlay { .. }));
                if conditional_overlay && let Some(child) = children.first() {
                    layout.fill_frame_child(*child, true, true)?;
                }
                let centered = matches!(&node.kind, ViewKind::Center);
                let card = matches!(&node.kind, ViewKind::Card);
                let stack_spacing = match &node.kind {
                    ViewKind::Stack { spacing, .. }
                    | ViewKind::AlignedStack { spacing, .. } => *spacing as f32,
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
                        ViewKind::AlignedStack { align_items: alignment, .. } => match alignment {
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
                            12.0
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
                        let panel_padding_x = self.theme.panel_padding_x as f32;
                        let panel_padding_y = self.theme.panel_padding_y as f32;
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
                        0.0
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
                    self.measure_text_wrapped_weighted(text, font_size, self.text_wrap_width, text_weight(&node.kind))
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Markdown { spans } => {
                let text = markdown_plain_text(spans);
                let (width, height) = self.measure_text_wrapped(&text, self.theme.body_font_size, self.text_wrap_width);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::ProgressBar { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(8.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Canvas { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: taffy::style::Dimension::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(96.0),
                        height: length(72.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Slider { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(32.0),
                    },
                    min_size: LayoutSize {
                        width: length(96.0),
                        height: length(32.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Select { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length((self.theme.body_font_size * 1.35 + 12.0).max(36.0)),
                    },
                    min_size: LayoutSize {
                        width: length(144.0),
                        height: length((self.theme.body_font_size * 1.35 + 12.0).max(36.0)),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Spacer => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: taffy::style::Dimension::auto(),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Svg { width, height, .. }
            | ViewKind::Image { width, height, .. }
            | ViewKind::AssetImage { width, height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(*width as f32),
                        height: length(*height as f32),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Button { label, size, .. } => {
                // These size ratios preserve the built-in scale at the default
                // 16px body token while letting custom themes scale button text.
                let (font_scale, horizontal_padding, min_height, vertical_padding):
                    (f32, f32, f32, f32) = match size {
                    ButtonSize::Small => (0.75, 20.0, 28.0, 8.0),
                    ButtonSize::Regular => (0.875, 28.0, 36.0, 12.0),
                    ButtonSize::Large => (1.0, 36.0, 44.0, 16.0),
                };
                let font_size = self.theme.body_font_size * font_scale;
                let height = min_height.max(font_size * 1.35 + vertical_padding);
                let (text_width, _) = self.measure_text(label, font_size);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + horizontal_padding),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Checkbox { label, .. } => {
                let font_size = self.theme.body_font_size;
                let (text_width, _) = self.measure_text(label, font_size);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 42.0),
                            height: length((font_size * 1.35 + 8.0).max(32.0)),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::TextField { .. } => {
                // Keep the editable line box plus its insets intact when an app
                // selects a larger body size in its theme block.
                let min_height = (self.theme.body_font_size * 1.35 + 24.0).max(44.0);
                self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(min_height),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(min_height),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            )
            }
            ViewKind::TextArea { height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(*height as f32),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length((self.theme.body_font_size * 1.35 + 24.0).max(48.0)),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
        }?;
        self.layout_nodes.insert(node.id, layout_node);
        Ok(layout_node)
    }

    pub(super) fn create_virtual_list_layout(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        height: u32,
        row_height: u32,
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
        let content_height = total_count as f32 * row_height_f;

        let leading_style = FlexStyle {
            size: LayoutSize {
                width: taffy::style::Dimension::percent(1.0),
                height: length(global_start as f32 * row_height_f),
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
            layout.set_fixed_height(child_layout, row_height_f)?;
            content_children.push(child_layout);
        }

        let trailing_height = total_count.saturating_sub(global_end) as f32 * row_height_f;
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

        let content_style = FlexStyle {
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

    pub(super) fn upsert_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        style: FlexStyle,
        children: &[taffy::NodeId],
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let mut style = style;
        if parent_is_horizontal {
            style.flex_shrink = 1.0;
            if !matches!(
                node.kind,
                ViewKind::LayoutLimits {
                    min_width: Some(_),
                    ..
                }
            ) {
                style.min_size.width = length(0.0);
            }
        }
        let identity = node.identity.clone();
        let existing = self.retained_layout_nodes.get(&identity).copied();
        let layout_node = layout.upsert(existing, style, children)?;
        self.retained_layout_nodes
            .insert(identity.clone(), layout_node);
        self.active_layout_paths.insert(identity);
        Ok(layout_node)
    }

    pub(super) fn map_retained_layout_nodes(&mut self, node: &ViewNode) -> Result<(), String> {
        let layout_node = self
            .retained_layout_nodes
            .get(&node.identity)
            .copied()
            .ok_or_else(|| format!("missing retained layout node for {:?}", node.identity))?;
        self.layout_nodes.insert(node.id, layout_node);
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for child in &node.children[range] {
                self.map_retained_layout_nodes(child)?;
            }
        } else {
            for child in &node.children {
                self.map_retained_layout_nodes(child)?;
            }
        }
        Ok(())
    }

    pub(super) fn refresh_text_measurements(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<(), String> {
        if let ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::TextWeighted { text, .. } = &node.kind
        {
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
                self.measure_text_wrapped_weighted(text, font_size, self.text_wrap_width, text_weight(&node.kind))
            };
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing retained layout node for {:?}", node.id))?;
            layout.upsert(
                Some(layout_node),
                FlexStyle {
                    size: LayoutSize {
                        width: length(width),
                        height: length(height),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::percent(1.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
            )?;
        }
        if let ViewKind::Markdown { spans } = &node.kind {
            let text = markdown_plain_text(spans);
            let (width, height) = self.measure_text_wrapped(&text, self.theme.body_font_size, self.text_wrap_width);
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing retained layout node for {:?}", node.id))?;
            layout.upsert(
                Some(layout_node),
                FlexStyle {
                    size: LayoutSize {
                        width: length(width),
                        height: length(height),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::percent(1.0),
                        height: taffy::style::LengthPercentageAuto::auto(),
                    },
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
            )?;
        }
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for child in &node.children[range] {
                self.refresh_text_measurements(layout, child)?;
            }
        } else {
            for child in &node.children {
                self.refresh_text_measurements(layout, child)?;
            }
        }
        Ok(())
    }

    /// Re-shapes text after Flexbox resolves its actual parent-constrained width.
    /// Intrinsic measurement happens before parent layout, so a row or nested
    /// padded card may later make the text narrower and increase its height.
    pub(super) fn remeasure_constrained_text(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<bool, String> {
        let mut changed = false;
        if let ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::TextWeighted { text, .. } = &node.kind
        {
            let font_size = match &node.kind {
                ViewKind::Title(_) => self.theme.title_font_size,
                ViewKind::Caption(_) => self.theme.caption_font_size,
                ViewKind::TextSized { size, .. } => *size as f32,
                ViewKind::TextWeighted { size, .. } => *size as f32,
                _ => self.theme.body_font_size,
            };
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing text layout node for {:?}", node.id))?;
            let available_width = layout.layout(layout_node)?.size.width.max(1.0);
            let weight = text_weight(&node.kind);
            let intrinsic_width = self.measure_text_weighted(text, font_size, weight).0;
            if !matches!(node.kind, ViewKind::SelectableText(_))
                && available_width + 0.5 < intrinsic_width
            {
                let (width, height) = self.measure_text_wrapped_weighted(text, font_size, available_width, weight);
                layout.upsert(
                    Some(layout_node),
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                )?;
                changed = true;
            }
        }
        if let ViewKind::Markdown { spans } = &node.kind {
            let text = markdown_plain_text(spans);
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing text layout node for {:?}", node.id))?;
            let available_width = layout.layout(layout_node)?.size.width.max(1.0);
            let intrinsic_width = self.measure_text(&text, self.theme.body_font_size).0;
            if available_width + 0.5 < intrinsic_width {
                let (width, height) = self.measure_text_wrapped(&text, self.theme.body_font_size, available_width);
                layout.upsert(
                    Some(layout_node),
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        max_size: LayoutSize {
                            width: taffy::style::LengthPercentageAuto::percent(1.0),
                            height: taffy::style::LengthPercentageAuto::auto(),
                        },
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                )?;
                changed = true;
            }
        }
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for child in &node.children[range] {
                changed |= self.remeasure_constrained_text(layout, child)?;
            }
        } else {
            for child in &node.children {
                changed |= self.remeasure_constrained_text(layout, child)?;
            }
        }
        Ok(changed)
    }

    pub(super) fn measure_text(&mut self, text: &str, font_size: f32) -> (f32, f32) {
        self.measure_text_weighted(text, font_size, TextWeight::Regular)
    }

    fn measure_text_weighted(
        &mut self,
        text: &str,
        font_size: f32,
        weight: TextWeight,
    ) -> (f32, f32) {
        // The third cache-key field is zero for ordinary text and carries a
        // stable small discriminator here, keeping differently shaped weights
        // from reusing each other's intrinsic measurements.
        let weight_key = weight as u32;
        let key = (text.to_owned(), font_size.round() as u32, weight_key);
        if let Some(size) = self.text_measurements.get(&key) {
            return *size;
        }
        let font_family = self.font_family.clone();
        let attrs = ui_font_attrs_with(font_family.as_deref()).weight(cosmic_weight(weight));
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * 1.35),
        );
        buffer.set_size(None, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let (width, height) = {
            let mut buffer = buffer.borrow_with(&mut self.font_system);
            let width = buffer
                .layout_runs()
                .map(|run| run.line_w)
                .fold(0.0_f32, f32::max);
            let height = buffer
                .layout_runs()
                .map(|run| run.line_height)
                .sum::<f32>()
                .max(font_size * 1.35);
            (width, height)
        };
        // cosmic-text may report only the visible run width for a line that
        // ends in a break opportunity. Keep enough intrinsic width for the
        // complete string so Taffy does not clip the remainder (notably
        // headings such as "Ame Tasks").
        // cosmic-text line_w is exact for unbroken single words and short symbols/icons.
        // conservative_width is only needed for multi-word text with break opportunities
        // (such as "Ame Tasks") so Taffy does not clip trailing words.
        let is_short_symbol = text.chars().count() <= 2 && !text.chars().any(char::is_whitespace);
        let final_width = if is_short_symbol {
            width.max(1.0)
        } else {
            let conservative_width = text
                .chars()
                .map(|character| {
                    if character.is_whitespace() {
                        font_size * 0.35
                    } else if character.is_ascii() {
                        font_size * 0.62
                    } else {
                        font_size
                    }
                })
                .sum::<f32>();
            width.max(conservative_width).max(1.0)
        };
        let size = (final_width, height);
        self.cache_text_measurement(key, size);
        size
    }

    pub(super) fn measure_text_wrapped(
        &mut self,
        text: &str,
        font_size: f32,
        max_width: f32,
    ) -> (f32, f32) {
        self.measure_text_wrapped_weighted(text, font_size, max_width, TextWeight::Regular)
    }

    fn measure_text_wrapped_weighted(
        &mut self,
        text: &str,
        font_size: f32,
        max_width: f32,
        weight: TextWeight,
    ) -> (f32, f32) {
        let (intrinsic_width, intrinsic_height) = self.measure_text_weighted(text, font_size, weight);
        let width = intrinsic_width.min(max_width.max(1.0));
        if intrinsic_width <= width {
            return (width, intrinsic_height);
        }
        let width_key = (f64::from(width).ceil().clamp(1.0, f64::from(u32::MAX))) as u32;
        let width_key = width_key.saturating_mul(4).saturating_add(weight as u32);
        let key = (text.to_owned(), font_size.round() as u32, width_key);
        if let Some(size) = self.text_measurements.get(&key) {
            return *size;
        }
        let font_family = self.font_family.clone();
        let attrs = ui_font_attrs_with(font_family.as_deref()).weight(cosmic_weight(weight));
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * 1.35),
        );
        buffer.set_size(Some(width), None);
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let height = buffer
            .borrow_with(&mut self.font_system)
            .layout_runs()
            .map(|run| run.line_height)
            .sum::<f32>()
            .max(font_size * 1.35);
        let measured = (width, height);
        self.cache_text_measurement(key, measured);
        measured
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_node(
        &mut self,
        scene: &mut Scene,
        layout: &LayoutTree,
        node: &ViewNode,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        parent_x: f32,
        parent_y: f32,
        canvas_painter: &mut dyn FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
        if let ViewKind::Opacity { opacity, animation } = &node.kind {
            let child = node
                .children
                .first()
                .ok_or_else(|| "opacity view is missing its child".to_owned())?;
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
            let bounds = layout.layout(layout_node)?;
            let x = parent_x + bounds.location.x;
            let y = parent_y + bounds.location.y;
            let alpha = self.sample_opacity(&node.identity, *opacity, *animation);
            let clip = Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + bounds.size.width),
                f64::from(y + bounds.size.height),
            );
            scene.push_layer(
                Fill::NonZero,
                vello::peniko::BlendMode::default(),
                alpha,
                Affine::IDENTITY,
                &clip,
            );
            let result = self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x,
                y,
                canvas_painter,
            );
            scene.pop_layer();
            return result;
        }
        if self.inspector_enabled
            || self.accessibility_enabled
            || !self.cacheable_scene_paths.contains(&node.identity)
        {
            return self.paint_node_uncached(
                scene,
                layout,
                node,
                states,
                theme,
                assets,
                state_context,
                parent_x,
                parent_y,
                canvas_painter,
            );
        }
        let layout_node = *self
            .layout_nodes
            .get(&node.id)
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let bounds = layout.layout(layout_node)?;
        let entry_matches = self
            .node_scene_cache
            .get(&node.identity)
            .is_some_and(|entry| {
                entry.node == *node
                    && entry.parent_origin == (parent_x.to_bits(), parent_y.to_bits())
                    && entry.size == (bounds.size.width.to_bits(), bounds.size.height.to_bits())
                    && entry.theme == *theme
                    && entry.scale_bits == self.scale_factor.to_bits()
            });
        if entry_matches {
            #[cfg(test)]
            {
                self.retained_scene_hits += 1;
            }
            self.touch_node_scene_cache(&node.identity);
            scene.append(&self.node_scene_cache[&node.identity].scene, None);
            return Ok(());
        }
        let mut node_scene = Scene::new();
        self.paint_node_uncached(
            &mut node_scene,
            layout,
            node,
            states,
            theme,
            assets,
            state_context,
            parent_x,
            parent_y,
            canvas_painter,
        )?;
        scene.append(&node_scene, None);
        const MAX_RETAINED_NODE_SCENES: usize = 512;
        if self.node_scene_cache.len() >= MAX_RETAINED_NODE_SCENES
            && !self.node_scene_cache.contains_key(&node.identity)
            && let Some(oldest_path) = self
                .node_scene_recency
                .iter()
                .min_by_key(|(_, last_used)| *last_used)
                .map(|(path, _)| path.clone())
        {
            self.node_scene_cache.remove(&oldest_path);
            self.node_scene_recency.remove(&oldest_path);
        }
        self.touch_node_scene_cache(&node.identity);
        self.node_scene_cache.insert(
            node.identity.clone(),
            NodeSceneCacheEntry {
                node: node.clone(),
                parent_origin: (parent_x.to_bits(), parent_y.to_bits()),
                size: (bounds.size.width.to_bits(), bounds.size.height.to_bits()),
                theme: *theme,
                scale_bits: self.scale_factor.to_bits(),
                scene: node_scene,
            },
        );
        Ok(())
    }

    fn touch_node_scene_cache(&mut self, path: &crate::view::NodePath) {
        self.node_scene_clock = self.node_scene_clock.wrapping_add(1);
        if self.node_scene_clock == 0 {
            // A wrap is practically unreachable, but resetting timestamps
            // keeps ordering well-defined if the renderer lives that long.
            self.node_scene_recency.clear();
            self.node_scene_clock = 1;
        }
        self.node_scene_recency
            .insert(path.clone(), self.node_scene_clock);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_node_uncached(
        &mut self,
        scene: &mut Scene,
        layout: &LayoutTree,
        node: &ViewNode,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        parent_x: f32,
        parent_y: f32,
        canvas_painter: &mut dyn FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
        let layout_node = *self
            .layout_nodes
            .get(&node.id)
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let bounds = layout.layout(layout_node)?;
        // Taffy reports each node's location relative to its parent. Convert
        // once here so paint coordinates and pointer hit regions share the
        // same viewport-space origin.
        let x = parent_x + bounds.location.x;
        let y = parent_y + bounds.location.y;
        if self.inspector_enabled || self.accessibility_enabled {
            let (clip_left, clip_top, clip_right, clip_bottom) = self.active_clips.iter().fold(
                (x, y, x + bounds.size.width, y + bounds.size.height),
                |rect, clip| {
                    (
                        rect.0.max(clip.x),
                        rect.1.max(clip.y),
                        rect.2.min(clip.x + clip.width),
                        rect.3.min(clip.y + clip.height),
                    )
                },
            );
            let clip_width = (clip_right - clip_left).max(0.0);
            let clip_height = (clip_bottom - clip_top).max(0.0);
            self.inspector_nodes.push(super::InspectorNodeBounds {
                id: node.id,
                identity: node.identity.clone(),
                kind: inspector_kind_name(&node.kind),
                label: inspector_node_label(node),
                layout: inspector_layout_summary(&node.kind),
                accessibility: node.accessibility.as_ref().and_then(|properties| {
                    let values = [
                        properties.role.map(|role| format!("role: {role:?}")),
                        properties.name.as_ref().map(|name| format!("name: {name}")),
                        properties
                            .description
                            .as_ref()
                            .map(|description| format!("description: {description}")),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>();
                    (!values.is_empty()).then(|| values.join("  ·  "))
                }),
                depth: node.identity.segments.len().saturating_sub(1),
                x,
                y,
                width: bounds.size.width,
                height: bounds.size.height,
                clip_x: clip_left,
                clip_y: clip_top,
                clip_width,
                clip_height,
                is_clipped: clip_left > x
                    || clip_top > y
                    || clip_right < x + bounds.size.width
                    || clip_bottom < y + bounds.size.height,
                clips: self.active_clips.clone(),
            });
        }
        match &node.kind {
            ViewKind::Canvas { canvas_id } => {
                let (clip_x, clip_y, clip_width, clip_height) = self.active_clips.iter().fold(
                    (x, y, bounds.size.width, bounds.size.height),
                    |(left, top, width, height), clip| {
                        let right = (left + width).min(clip.x + clip.width);
                        let bottom = (top + height).min(clip.y + clip.height);
                        let next_left = left.max(clip.x);
                        let next_top = top.max(clip.y);
                        (
                            next_left,
                            next_top,
                            (right - next_left).max(0.0),
                            (bottom - next_top).max(0.0),
                        )
                    },
                );
                if clip_width > 0.0 && clip_height > 0.0 {
                    let canvas_bounds = crate::app::CanvasBounds {
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clip_x,
                        clip_y,
                        clip_width,
                        clip_height,
                        scale_factor: self.scale_factor,
                    };
                    self.canvas_bounds.push((canvas_id.clone(), canvas_bounds));
                    let clip_rect = Rect::new(
                        f64::from(clip_x),
                        f64::from(clip_y),
                        f64::from(clip_x + clip_width),
                        f64::from(clip_y + clip_height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    canvas_painter(canvas_id, scene, canvas_bounds);
                    scene.pop_layer();
                }
            }
            ViewKind::Overlay { dismiss_action_id } => {
                let [base, foreground] = node.children.as_slice() else {
                    return Err("overlay requires exactly a base and foreground child".to_owned());
                };
                self.paint_node(
                    scene,
                    layout,
                    base,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas_painter,
                )?;
                let scrim = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(0, 0, 0, 128),
                    None,
                    &scrim,
                );
                // A modal layer replaces the base layer's hit targets and tab
                // order, so clicks and keyboard navigation cannot pass behind it.
                if !self.preserve_interaction_metadata {
                    self.canvas_bounds.clear();
                    self.button_bounds.clear();
                    self.slider_bounds.clear();
                    self.select_bounds.clear();
                    self.open_select = None;
                    self.context_menu_bounds.clear();
                    self.open_context_menu = None;
                    self.text_field_bounds.clear();
                    self.focus_order.clear();
                    self.scroll_bounds.clear();
                    self.overlay_dismiss_bounds.clear();
                    if dismiss_action_id.is_some() {
                        let content = foreground.children.first().ok_or_else(|| {
                            "overlay foreground is missing its centered content".to_owned()
                        })?;
                        let content_node =
                            *self.layout_nodes.get(&content.id).ok_or_else(|| {
                                format!("missing overlay content layout node for {:?}", content.id)
                            })?;
                        let content_bounds = layout.layout(content_node)?;
                        self.overlay_dismiss_bounds.push(OverlayDismissBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            content_x: x + content_bounds.location.x,
                            content_y: y + content_bounds.location.y,
                            content_width: content_bounds.size.width,
                            content_height: content_bounds.size.height,
                        });
                    }
                }
                self.paint_node(
                    scene,
                    layout,
                    foreground,
                    states,
                    theme,
                    assets,
                    state_context,
                    x,
                    y,
                    canvas_painter,
                )?;
            }
            ViewKind::HorizontalScrollView { .. } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_width = node
                    .children
                    .iter()
                    .map(|child| self.content_right(layout, child, x))
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .fold(x, f32::max)
                    - x;
                let max_offset = (content_width - bounds.size.width).max(0.0);
                let current_motion = motion.get();
                let current_offset = finite_scroll_offset(current_motion.offset, max_offset);
                let paint_offset = current_offset + current_motion.overscroll;
                if current_offset != current_motion.offset {
                    motion.set(ScrollMotion {
                        offset: current_offset,
                        velocity: 0.0,
                        ..current_motion
                    });
                }
                let clip = ClipBounds {
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                };
                if !self.preserve_interaction_metadata {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        motion,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: true,
                        clips: self.active_clips.clone(),
                    });
                }
                let clip_rect = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                self.active_clips.push(clip);
                self.active_scroll_paths.push(node.identity.clone());
                for child in &node.children {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x - paint_offset,
                        y,
                        canvas_painter,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if max_offset > 0.0 && bounds.size.width > 32.0 {
                    let track_width = bounds.size.width - 10.0;
                    let thumb_width = (track_width * bounds.size.width / content_width)
                        .clamp(18.0_f32.min(track_width), track_width);
                    let thumb_left = x
                        + 5.0
                        + (track_width - thumb_width)
                            * (current_offset / max_offset).clamp(0.0, 1.0);
                    let thumb = RoundedRect::new(
                        f64::from(thumb_left),
                        f64::from(y + bounds.size.height - 5.0),
                        f64::from(thumb_left + thumb_width),
                        f64::from(y + bounds.size.height - 2.0),
                        1.5,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &thumb,
                    );
                }
            }
            ViewKind::ScrollView {
                follow_bottom,
                scroll_to,
                ..
            } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_height = node
                    .children
                    .iter()
                    .map(|child| self.content_bottom(layout, child, y))
                    .collect::<Result<Vec<_>, _>>()?
                    .into_iter()
                    .fold(y, f32::max)
                    - y;
                let max_offset = (content_height - bounds.size.height).max(0.0);
                let current_motion = motion.get();
                let was_at_bottom = current_motion.offset + 1.0 >= current_motion.last_max_offset;
                let command_changed =
                    scroll_to.is_some_and(|command| current_motion.last_command != Some(command));
                let requested_offset = if command_changed {
                    let command = scroll_to.unwrap_or_default();
                    if command == -1 {
                        max_offset
                    } else {
                        command as f32
                    }
                } else if *follow_bottom && was_at_bottom {
                    max_offset
                } else {
                    current_motion.offset
                };
                let current_offset = finite_scroll_offset(requested_offset, max_offset);
                let reset_motion = command_changed || current_offset != current_motion.offset;
                let next_motion = ScrollMotion {
                    offset: current_offset,
                    velocity: if reset_motion {
                        0.0
                    } else {
                        current_motion.velocity
                    },
                    overscroll: if reset_motion {
                        0.0
                    } else {
                        current_motion.overscroll
                    },
                    spring_velocity: if reset_motion {
                        0.0
                    } else {
                        current_motion.spring_velocity
                    },
                    overscroll_held: !reset_motion && current_motion.overscroll_held,
                    last_max_offset: max_offset,
                    last_command: scroll_to.or(current_motion.last_command),
                };
                if next_motion != current_motion {
                    motion.set(next_motion);
                }
                let paint_offset = current_offset + next_motion.overscroll;
                let clip = ClipBounds {
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                };
                if !self.preserve_interaction_metadata {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        motion,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: false,
                        clips: self.active_clips.clone(),
                    });
                }
                let clip_rect = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                self.active_clips.push(clip);
                self.active_scroll_paths.push(node.identity.clone());
                for child in &node.children {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y - paint_offset,
                        canvas_painter,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if max_offset > 0.0 && bounds.size.height > 32.0 {
                    let track_top = y + 5.0;
                    let track_height = bounds.size.height - 10.0;
                    let thumb_height = (track_height * bounds.size.height / content_height)
                        .clamp(18.0_f32.min(track_height), track_height);
                    let thumb_travel = (track_height - thumb_height).max(0.0);
                    let thumb_top =
                        track_top + thumb_travel * (current_offset / max_offset).clamp(0.0, 1.0);
                    let thumb = RoundedRect::new(
                        f64::from(x + bounds.size.width + 7.0),
                        f64::from(thumb_top),
                        f64::from(x + bounds.size.width + 10.0),
                        f64::from(thumb_top + thumb_height),
                        2.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &thumb,
                    );
                }
            }
            ViewKind::VirtualList {
                row_height,
                total_count,
                ..
            } => {
                let motion = states
                    .state_for(&node.identity, ScrollMotion::default())
                    .map_err(|error| error.to_string())?;
                let content_height = *total_count as f32 * *row_height as f32;
                let max_offset = (content_height - bounds.size.height).max(0.0);
                let current_motion = motion.get();
                let current_offset = finite_scroll_offset(current_motion.offset, max_offset);
                let paint_offset = current_offset + current_motion.overscroll;
                if current_offset != current_motion.offset {
                    motion.set(ScrollMotion {
                        offset: current_offset,
                        velocity: 0.0,
                        ..current_motion
                    });
                }
                let clip = ClipBounds {
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                };
                if !self.preserve_interaction_metadata {
                    self.scroll_bounds.push(ScrollBounds {
                        identity: node.identity.clone(),
                        motion,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        max_offset,
                        horizontal: false,
                        clips: self.active_clips.clone(),
                    });
                }
                let clip_rect = Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                self.active_clips.push(clip);
                self.active_scroll_paths.push(node.identity.clone());
                let range = self
                    .virtual_ranges
                    .get(&node.identity)
                    .cloned()
                    .unwrap_or(0..0);
                for child in &node.children[range] {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y - paint_offset,
                        canvas_painter,
                    )?;
                }
                self.active_scroll_paths.pop();
                self.active_clips.pop();
                scene.pop_layer();
                if max_offset > 0.0 && bounds.size.height > 32.0 {
                    let track_top = y + 5.0;
                    let track_height = bounds.size.height - 10.0;
                    let thumb_height = (track_height * bounds.size.height / content_height)
                        .clamp(18.0_f32.min(track_height), track_height);
                    let thumb_travel = (track_height - thumb_height).max(0.0);
                    let thumb_top =
                        track_top + thumb_travel * (current_offset / max_offset).clamp(0.0, 1.0);
                    let thumb = RoundedRect::new(
                        f64::from(x + bounds.size.width + 7.0),
                        f64::from(thumb_top),
                        f64::from(x + bounds.size.width + 10.0),
                        f64::from(thumb_top + thumb_height),
                        2.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &thumb,
                    );
                }
            }
            ViewKind::SplitPane { axis, .. } => {
                let first = node
                    .children
                    .first()
                    .ok_or_else(|| "split pane is missing its first pane".to_owned())?;
                let first_bounds = layout.layout(self.layout_nodes[&first.id])?;
                if !self.preserve_interaction_metadata
                    && let ViewKind::SplitPane { ratio, .. } = &node.kind
                {
                    self.split_pane_bounds.push(super::SplitPaneBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        axis: *axis,
                        ratio: *ratio,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: true,
                        is_drag_source: false,
                    });
                }
                for child in &node.children {
                    let child_bounds = layout.layout(self.layout_nodes[&child.id])?;
                    let clip = ClipBounds {
                        x: x + child_bounds.location.x,
                        y: y + child_bounds.location.y,
                        width: child_bounds.size.width,
                        height: child_bounds.size.height,
                    };
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    self.active_clips.push(clip);
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas_painter,
                    )?;
                    self.active_clips.pop();
                    scene.pop_layer();
                }
                let divider = if *axis == StackAxis::Horizontal {
                    Rect::new(
                        f64::from(x + first_bounds.location.x + first_bounds.size.width - 3.0),
                        f64::from(y),
                        f64::from(x + first_bounds.location.x + first_bounds.size.width + 3.0),
                        f64::from(y + bounds.size.height),
                    )
                } else {
                    Rect::new(
                        f64::from(x),
                        f64::from(y + first_bounds.location.y + first_bounds.size.height - 3.0),
                        f64::from(x + bounds.size.width),
                        f64::from(y + first_bounds.location.y + first_bounds.size.height + 3.0),
                    )
                };
                let divider_color = if self.focused_split_pane.as_ref() == Some(&node.identity) {
                    theme.accent
                } else {
                    theme.surface_border
                };
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    divider_color,
                    None,
                    &divider,
                );
            }
            ViewKind::VStack
            | ViewKind::HStack
            | ViewKind::Stack { .. }
            | ViewKind::AlignedStack { .. }
            | ViewKind::Wrap { .. }
            | ViewKind::ZStack
            | ViewKind::Positioned { .. }
            | ViewKind::Grid { .. }
            | ViewKind::GridSpan { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::Spacer
            | ViewKind::Frame { .. }
            | ViewKind::Grow { .. }
            | ViewKind::Aligned { .. }
            | ViewKind::MaxWidth { .. }
            | ViewKind::LayoutLimits { .. }
            | ViewKind::Padding { .. }
            | ViewKind::Opacity { .. }
            | ViewKind::DragSource { .. }
            | ViewKind::DropTarget { .. }
            | ViewKind::ContextMenu { .. }
            | ViewKind::SelectionItem { .. }
            | ViewKind::ForEach
            | ViewKind::Conditional { .. } => {
                if !self.preserve_interaction_metadata {
                    match &node.kind {
                        ViewKind::DragSource { action_id, payload } => {
                            self.drag_source_bounds.push(super::DragSourceBounds {
                                id: node.id,
                                identity: node.identity.clone(),
                                action_id: action_id.clone(),
                                payload: payload.clone(),
                                x,
                                y,
                                width: bounds.size.width,
                                height: bounds.size.height,
                                clips: self.active_clips.clone(),
                            });
                            if self
                                .drag_source_bounds
                                .last()
                                .is_some_and(super::drag_source_visible)
                            {
                                self.focus_order.push(FocusTarget {
                                    id: node.id,
                                    identity: node.identity.clone(),
                                    is_text_field: false,
                                    is_slider: false,
                                    is_split_pane: false,
                                    is_drag_source: true,
                                });
                            }
                        }
                        ViewKind::DropTarget { action_id } => {
                            self.drop_target_bounds.push(super::DropTargetBounds {
                                id: node.id,
                                identity: node.identity.clone(),
                                action_id: action_id.clone(),
                                x,
                                y,
                                width: bounds.size.width,
                                height: bounds.size.height,
                                clips: self.active_clips.clone(),
                                scroll_identity: self.active_scroll_paths.last().cloned(),
                            });
                        }
                        ViewKind::ContextMenu { items } => {
                            self.context_menu_bounds.push(super::ContextMenuBounds {
                                id: node.id,
                                identity: node.identity.clone(),
                                items: items.clone(),
                                x,
                                y,
                                width: bounds.size.width,
                                height: bounds.size.height,
                                clips: self.active_clips.clone(),
                            });
                        }
                        ViewKind::SelectionItem {
                            group,
                            key,
                            selected,
                            ..
                        } => {
                            self.selection_bounds.push(super::SelectionBounds {
                                id: node.id,
                                group: group.clone(),
                                key: key.clone(),
                                x,
                                y,
                                width: bounds.size.width,
                                height: bounds.size.height,
                                clips: self.active_clips.clone(),
                            });
                            if *selected {
                                let rect = Rect::new(
                                    f64::from(x),
                                    f64::from(y),
                                    f64::from(x + bounds.size.width),
                                    f64::from(y + bounds.size.height),
                                );
                                scene.fill(
                                    Fill::NonZero,
                                    Affine::IDENTITY,
                                    theme.secondary_button_hover,
                                    None,
                                    &rect,
                                );
                                let accent = Rect::new(
                                    f64::from(x),
                                    f64::from(y),
                                    f64::from(x + 3.0),
                                    f64::from(y + bounds.size.height),
                                );
                                scene.fill(
                                    Fill::NonZero,
                                    Affine::IDENTITY,
                                    theme.accent,
                                    None,
                                    &accent,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                if matches!(&node.kind, ViewKind::Card) {
                    let border = RoundedRect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y + bounds.size.height),
                        theme.panel_radius + 1.0,
                    );
                    let card = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + bounds.size.width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        theme.panel_radius,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &border,
                    );
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &card);
                }
                for child in &node.children {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas_painter,
                    )?;
                }
                if matches!(node.kind, ViewKind::DragSource { .. })
                    && self.focused_drag_source.as_ref() == Some(&node.identity)
                {
                    let source_focus = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + bounds.size.width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        theme.control_radius,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.0),
                        Affine::IDENTITY,
                        theme.accent,
                        None,
                        &source_focus,
                    );
                }
                if matches!(node.kind, ViewKind::DropTarget { .. }) {
                    let target_bounds = super::DropTargetBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        action_id: String::new(),
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        scroll_identity: self.active_scroll_paths.last().cloned(),
                    };
                    let pointer_position = self
                        .pending_pointer_drag
                        .as_ref()
                        .filter(|drag| {
                            drag.active
                                && contains_drop_target(
                                    &target_bounds,
                                    drag.current_x,
                                    drag.current_y,
                                )
                        })
                        .map(|drag| super::drop_position(&target_bounds, drag.current_y));
                    let file_position = self
                        .external_file_drag
                        .as_ref()
                        .filter(|drag| {
                            !drag.path.is_empty()
                                && contains_drop_target(&target_bounds, drag.x, drag.y)
                        })
                        .map(|drag| super::drop_position(&target_bounds, drag.y));
                    let position = self
                        .keyboard_drop_position(&node.identity)
                        .or(pointer_position)
                        .or(file_position);
                    if bounds.size.width >= 2.0
                        && bounds.size.height >= 2.0
                        && let Some(position) = position
                    {
                        match position {
                            crate::event::DropPosition::Before => {
                                let marker_y = f64::from(y + 2.0);
                                let marker = vello::kurbo::Line::new(
                                    (f64::from(x + 7.0), marker_y),
                                    (f64::from(x + bounds.size.width - 7.0), marker_y),
                                );
                                scene.stroke(
                                    &vello::kurbo::Stroke::new(3.0),
                                    Affine::IDENTITY,
                                    theme.accent,
                                    None,
                                    &marker,
                                );
                            }
                            crate::event::DropPosition::After => {
                                let marker_y = f64::from(y + bounds.size.height - 2.0);
                                let marker = vello::kurbo::Line::new(
                                    (f64::from(x + 7.0), marker_y),
                                    (f64::from(x + bounds.size.width - 7.0), marker_y),
                                );
                                scene.stroke(
                                    &vello::kurbo::Stroke::new(3.0),
                                    Affine::IDENTITY,
                                    theme.accent,
                                    None,
                                    &marker,
                                );
                            }
                            crate::event::DropPosition::Inside => {
                                let target = RoundedRect::new(
                                    f64::from(x + 1.0),
                                    f64::from(y + 1.0),
                                    f64::from(x + bounds.size.width - 1.0),
                                    f64::from(y + bounds.size.height - 1.0),
                                    theme.control_radius,
                                );
                                scene.stroke(
                                    &vello::kurbo::Stroke::new(2.0),
                                    Affine::IDENTITY,
                                    theme.accent,
                                    None,
                                    &target,
                                );
                            }
                        }
                    }
                }
            }
            ViewKind::Markdown { spans } => self.draw_markdown(
                scene,
                spans,
                x + 1.0,
                y,
                bounds.size.width,
                bounds.size.height,
                theme.body_font_size,
                theme,
            ),
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::TextWeighted { text, .. } => {
                let (font_size, color) = match &node.kind {
                    ViewKind::Title(_) => (theme.title_font_size, theme.text),
                    ViewKind::Caption(_) => (theme.caption_font_size, theme.secondary_text),
                    ViewKind::TextSized { size, role, .. } => (
                        *size as f32,
                        match role {
                            TextRole::Caption => theme.secondary_text,
                            TextRole::Low => theme.placeholder_text,
                            TextRole::Accent => theme.accent,
                            TextRole::Body | TextRole::Title => theme.text,
                        },
                    ),
                    ViewKind::TextWeighted { size, role, .. } => (
                        *size as f32,
                        match role {
                            TextRole::Caption => theme.secondary_text,
                            TextRole::Low => theme.placeholder_text,
                            TextRole::Accent => theme.accent,
                            TextRole::Body | TextRole::Title => theme.text,
                        },
                    ),
                    _ => (theme.body_font_size, theme.text),
                };
                let selectable = matches!(node.kind, ViewKind::SelectableText(_));
                if selectable && !self.preserve_interaction_metadata {
                    let editor = states
                        .state_for(&node.identity, TextEditorState::default())
                        .map_err(|error| error.to_string())?;
                    editor.update(|state| state.synchronize_controlled_value(text));
                    let editor_value = editor.get();
                    let (start, end) = selection_range(&editor_value, text);
                    if self.focused_text_field.as_ref() == Some(&node.identity) && start < end {
                        let left = self
                            .measure_text(&text[..start], theme.body_font_size)
                            .0;
                        let selected = self
                            .measure_text(&text[start..end], theme.body_font_size)
                            .0
                            .max(1.0);
                        let line_height = theme.body_font_size * 1.35;
                        let line_top = y + (bounds.size.height - line_height) * 0.5;
                        let rect = Rect::new(
                            f64::from(x + 1.0 + left),
                            f64::from(line_top),
                            f64::from(x + 1.0 + left + selected),
                            f64::from(line_top + line_height),
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.selection,
                            None,
                            &rect,
                        );
                    }
                    self.text_field_bounds.push(TextFieldBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        value: text.clone(),
                        multiline: false,
                        editable: false,
                        font_size: theme.body_font_size,
                        editor,
                        x: x - 11.0,
                        y,
                        width: bounds.size.width + 22.0,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: true,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                    });
                }
                if let ViewKind::TextWeighted { weight, .. } = &node.kind {
                    let style = match *weight {
                        TextWeight::Regular => TextSpanStyle::Plain,
                        TextWeight::Medium => TextSpanStyle::Medium,
                        TextWeight::Semibold => TextSpanStyle::Semibold,
                        TextWeight::Bold => TextSpanStyle::Strong,
                    };
                    self.draw_styled_text_with_scroll(
                        scene,
                        &[TextSpan { text: text.clone(), style, target: None }],
                        x + 1.0,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        font_size,
                        color,
                        Wrap::WordOrGlyph,
                        Scroll::default(),
                        None,
                    );
                } else {
                    self.draw_text(
                        scene,
                        text,
                        x + 1.0,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        font_size,
                        color,
                        if selectable { Wrap::None } else { Wrap::WordOrGlyph },
                    );
                }
            }
            ViewKind::ProgressBar { value } => {
                let width = bounds.size.width.max(0.0);
                let height = bounds.size.height.max(1.0);
                let radius = f64::from(height.min(width) / 2.0);
                let track = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + height),
                    radius,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &track,
                );
                let fill_width = width * f32::from((*value).min(100)) / 100.0;
                if fill_width > 0.0 {
                    let fill = RoundedRect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + fill_width),
                        f64::from(y + height),
                        f64::from(height.min(fill_width) / 2.0),
                    );
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &fill);
                }
            }
            ViewKind::Slider {
                value,
                min,
                max,
                disabled,
                ..
            } => {
                let width = bounds.size.width.max(32.0);
                let center_y = y + bounds.size.height / 2.0;
                let track_x = x + 8.0;
                let track_width = (width - 16.0).max(1.0);
                let range = *max - *min;
                let distance = *value - *min;
                let fraction = if value.is_finite()
                    && min.is_finite()
                    && max.is_finite()
                    && range.is_finite()
                    && range > 0.0
                    && distance.is_finite()
                {
                    (distance / range).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let thumb_x = track_x + track_width * fraction;
                let focused = self.focused_slider.as_ref() == Some(&node.identity);
                if focused {
                    let focus = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + width - 1.0),
                        f64::from(y + bounds.size.height - 1.0),
                        7.0,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &focus,
                    );
                }
                let track = RoundedRect::new(
                    f64::from(track_x),
                    f64::from(center_y - 3.0),
                    f64::from(track_x + track_width),
                    f64::from(center_y + 3.0),
                    3.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &track,
                );
                if fraction > 0.0 {
                    let active = RoundedRect::new(
                        f64::from(track_x),
                        f64::from(center_y - 3.0),
                        f64::from(thumb_x.max(track_x + 1.0)),
                        f64::from(center_y + 3.0),
                        3.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            theme.accent
                        },
                        None,
                        &active,
                    );
                }
                let thumb = RoundedRect::new(
                    f64::from(thumb_x - 8.0),
                    f64::from(center_y - 8.0),
                    f64::from(thumb_x + 8.0),
                    f64::from(center_y + 8.0),
                    8.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if *disabled {
                        theme.disabled_button
                    } else {
                        theme.accent
                    },
                    None,
                    &thumb,
                );
                if !self.preserve_interaction_metadata {
                    self.slider_bounds.push(SliderBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        value: *value,
                        min: *min,
                        max: *max,
                        disabled: *disabled,
                        x,
                        y,
                        width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                    if !disabled {
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: false,
                            is_slider: true,
                            is_split_pane: false,
                            is_drag_source: false,
                        });
                    }
                }
            }
            ViewKind::Select {
                selected,
                options,
                disabled,
                ..
            } => {
                let width = bounds.size.width.max(144.0);
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + bounds.size.height),
                    7.0,
                );
                let focused = self.focused_button.as_ref() == Some(&node.identity);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if *disabled {
                        theme.disabled_button
                    } else {
                        theme.secondary_button
                    },
                    None,
                    &rect,
                );
                if focused {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &rect,
                    );
                }
                let label = options
                    .iter()
                    .find(|option| &option.id == selected)
                    .map_or("", |option| option.label.as_str());
                let font_size = theme.body_font_size;
                let (text_width, text_height) = self.measure_text(label, font_size);
                self.draw_text(
                    scene,
                    label,
                    x + 12.0,
                    y + (bounds.size.height - text_height) / 2.0,
                    (width - 40.0).max(1.0),
                    text_height + 2.0,
                    font_size,
                    if *disabled {
                        theme.disabled_text
                    } else {
                        theme.text
                    },
                    Wrap::None,
                );
                let arrow_x = x + width - 18.0;
                let arrow_y = y + bounds.size.height / 2.0;
                let arrow = vello::kurbo::BezPath::from_vec(vec![
                    vello::kurbo::PathEl::MoveTo((arrow_x - 4.0, arrow_y - 2.0).into()),
                    vello::kurbo::PathEl::LineTo((arrow_x, arrow_y + 2.0).into()),
                    vello::kurbo::PathEl::LineTo((arrow_x + 4.0, arrow_y - 2.0).into()),
                ]);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.5),
                    Affine::IDENTITY,
                    theme.secondary_text,
                    None,
                    &arrow,
                );
                if !self.preserve_interaction_metadata {
                    self.select_bounds.push(SelectBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        selected: selected.clone(),
                        options: options.clone(),
                        disabled: *disabled,
                        x,
                        y,
                        width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        menu_y: y + bounds.size.height + 4.0,
                        menu_start: 0,
                        visible_count: options.len(),
                    });
                    if !disabled {
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: false,
                            is_slider: false,
                            is_split_pane: false,
                            is_drag_source: false,
                        });
                    }
                }
                let _ = text_width;
            }
            ViewKind::Svg {
                source,
                width,
                height,
                fit,
            } => {
                let scale = self.scale_factor;
                let pixel_width = ((*width as f32 * scale).ceil() as u32).max(1);
                let pixel_height = ((*height as f32 * scale).ceil() as u32).max(1);
                let image =
                    self.svg_rasterizer
                        .rasterize(source, pixel_width, pixel_height, *fit)?;
                let transform = Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale(1.0 / f64::from(scale));
                scene.draw_image(&ImageBrush::new(image), transform);
            }
            ViewKind::Image {
                source,
                width,
                height,
                fit,
            } => {
                let scale = self.scale_factor;
                let pixel_width = ((*width as f32 * scale).ceil() as u32).max(1);
                let pixel_height = ((*height as f32 * scale).ceil() as u32).max(1);
                let image = self
                    .image_decoder
                    .decode(source, pixel_width, pixel_height, *fit)?;
                let transform = Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale(1.0 / f64::from(scale));
                scene.draw_image(&ImageBrush::new(image), transform);
            }
            ViewKind::AssetImage {
                asset_id,
                revision,
                width,
                height,
                fit,
            } => {
                let key = AssetKey {
                    id: asset_id.clone(),
                    revision: *revision,
                };
                match assets.get(&key) {
                    Some(Ok(asset)) => {
                        let pixel_width =
                            ((*width as f32 * self.scale_factor).ceil() as u32).max(1);
                        let pixel_height =
                            ((*height as f32 * self.scale_factor).ceil() as u32).max(1);
                        let render_key = AssetRenderKey {
                            asset: key,
                            width: pixel_width,
                            height: pixel_height,
                            fit: *fit,
                        };
                        if let Some(image) = self.asset_images.get(&render_key) {
                            self.asset_image_order
                                .retain(|existing| existing != &render_key);
                            self.asset_image_order.push_back(render_key.clone());
                            let transform = Affine::translate((f64::from(x), f64::from(y)))
                                * Affine::scale(1.0 / f64::from(self.scale_factor));
                            scene.draw_image(&ImageBrush::new(image.clone()), transform);
                        } else {
                            if !self.asset_decode_in_flight.contains(&render_key)
                                && !self.asset_decode_failures.contains(&render_key)
                                && self.asset_decode_in_flight.len() < 4
                            {
                                self.asset_decode_in_flight.insert(render_key.clone());
                                let sender = self.asset_decode_sender.clone();
                                let wake = state_context.clone();
                                let asset = asset.clone();
                                let asset_key = render_key.asset.clone();
                                let worker_key = render_key.clone();
                                let job = Box::new(move || {
                                    let result = decode_asset_data(
                                        &asset,
                                        worker_key.width,
                                        worker_key.height,
                                        worker_key.fit,
                                    );
                                    if sender.send((worker_key, result)).is_ok() {
                                        wake.asset_ready(asset_key);
                                    }
                                });
                                if self.asset_decode_pool.submit(job).is_err() {
                                    self.asset_decode_in_flight.remove(&render_key);
                                    self.asset_decode_failures.insert(render_key.clone());
                                }
                            }
                            if self.asset_decode_failures.contains(&render_key) {
                                paint_asset_error(
                                    scene,
                                    x,
                                    y,
                                    *width as f32,
                                    *height as f32,
                                    theme,
                                );
                            } else {
                                paint_asset_placeholder(
                                    scene,
                                    x,
                                    y,
                                    *width as f32,
                                    *height as f32,
                                    theme,
                                );
                            }
                        }
                    }
                    Some(Err(_)) => {
                        paint_asset_error(scene, x, y, *width as f32, *height as f32, theme)
                    }
                    None => {
                        if self.requested_assets.insert(key.clone()) {
                            self.pending_asset_requests.push(key);
                        }
                        paint_asset_placeholder(scene, x, y, *width as f32, *height as f32, theme);
                    }
                }
            }
            ViewKind::Button {
                label,
                tone,
                size,
                tooltip,
                disabled,
                selection_group,
                selection_key,
                selected,
                ..
            } => {
                let (font_size, corner_radius) = match size {
                    ButtonSize::Small => (theme.body_font_size * 0.75, theme.control_radius),
                    ButtonSize::Regular => (theme.body_font_size * 0.875, theme.control_radius),
                    ButtonSize::Large => (theme.body_font_size, theme.control_radius),
                };
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let pressed = states
                    .state_for(&button_pressed_path(&node.identity), false)
                    .map_err(|error| error.to_string())?;
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    corner_radius,
                );
                let focused = !disabled && self.focused_button.as_ref() == Some(&node.identity);
                if focused {
                    let ring = RoundedRect::new(
                        f64::from(x - 3.0),
                        f64::from(y - 3.0),
                        f64::from(x + bounds.size.width + 3.0),
                        f64::from(y + bounds.size.height + 3.0),
                        corner_radius + 2.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                let fill = if *disabled {
                    theme.disabled_button
                } else if pressed.get() {
                    match tone {
                        ButtonTone::Primary => theme.accent_pressed,
                        ButtonTone::Secondary => theme.secondary_button_pressed,
                        ButtonTone::Destructive => theme.destructive_button_pressed,
                    }
                } else {
                    if selection_group.is_some() {
                        match (*selected, hovered.get()) {
                            (true, false) => theme.accent,
                            (true, true) => theme.accent_hover,
                            (false, false) => theme.secondary_button,
                            (false, true) => theme.secondary_button_hover,
                        }
                    } else {
                        match (tone, hovered.get()) {
                            (ButtonTone::Primary, false) => theme.accent,
                            (ButtonTone::Primary, true) => theme.accent_hover,
                            (ButtonTone::Secondary, false) => theme.secondary_button,
                            (ButtonTone::Secondary, true) => theme.secondary_button_hover,
                            (ButtonTone::Destructive, false) => theme.destructive_button,
                            (ButtonTone::Destructive, true) => theme.destructive_button_hover,
                        }
                    }
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &rect);
                if !self.preserve_interaction_metadata {
                    self.button_bounds.push(ButtonBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        hovered,
                        pressed,
                        disabled: *disabled,
                        tooltip: tooltip.clone(),
                        selection_group: selection_group.clone(),
                        selection_key: selection_key.clone(),
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                }
                if !disabled && !self.preserve_interaction_metadata {
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                    });
                }
                let (text_width, text_height) = self.measure_text(label, font_size);
                let label_color = if *disabled {
                    theme.disabled_text
                } else {
                    match tone {
                        ButtonTone::Primary => theme.accent_text,
                        ButtonTone::Secondary => theme.secondary_button_text,
                        ButtonTone::Destructive => theme.destructive_text,
                    }
                };
                self.draw_text(
                    scene,
                    label,
                    x + (bounds.size.width - text_width) / 2.0,
                    y + (bounds.size.height - text_height) / 2.0,
                    text_width + 2.0,
                    text_height + 2.0,
                    font_size,
                    label_color,
                    Wrap::None,
                );
                if tooltip.is_some()
                    && self.visible_tooltip.as_ref() == Some(&node.identity)
                    && let Some(tooltip_text) = tooltip
                {
                    let font_size = theme.caption_font_size;
                    let (text_width, _) = self.measure_text(tooltip_text, font_size);
                    let bubble_width = (text_width + 20.0).clamp(96.0, 320.0);
                    let viewport = self.last_painted_viewport.unwrap_or(crate::app::Viewport {
                        width: u32::MAX,
                        height: u32::MAX,
                    });
                    // Wrapping is determined by the clamped bubble width, so
                    // measure the content at that same width before sizing the
                    // bubble; the intrinsic one-line height clips long hints.
                    let (_, wrapped_text_height) = self.measure_text_wrapped(
                        tooltip_text,
                        font_size,
                        (bubble_width - 20.0).max(1.0),
                    );
                    let max_bubble_height = (viewport.height as f32 - 8.0).max(1.0);
                    let bubble_height = (wrapped_text_height + 14.0).min(max_bubble_height);
                    let max_x = (viewport.width as f32 - bubble_width - 4.0).max(4.0);
                    let bubble_x = (x + (bounds.size.width - bubble_width) * 0.5).clamp(4.0, max_x);
                    let preferred_y = if y >= bubble_height + 8.0 {
                        y - bubble_height - 8.0
                    } else {
                        y + bounds.size.height + 8.0
                    };
                    let max_y = (viewport.height as f32 - bubble_height - 4.0).max(4.0);
                    let bubble_y = preferred_y.clamp(4.0, max_y);
                    let bubble = RoundedRect::new(
                        f64::from(bubble_x),
                        f64::from(bubble_y),
                        f64::from(bubble_x + bubble_width),
                        f64::from(bubble_y + bubble_height),
                        6.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(30, 32, 36, 248),
                        None,
                        &bubble,
                    );
                    self.draw_text(
                        scene,
                        tooltip_text,
                        bubble_x + 10.0,
                        bubble_y + 7.0,
                        bubble_width - 20.0,
                        bubble_height - 10.0,
                        font_size,
                        theme.text,
                        Wrap::WordOrGlyph,
                    );
                }
            }
            ViewKind::Checkbox {
                label,
                checked,
                indeterminate,
                disabled,
                ..
            } => {
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let pressed = states
                    .state_for(&button_pressed_path(&node.identity), false)
                    .map_err(|error| error.to_string())?;
                let focused = !disabled && self.focused_button.as_ref() == Some(&node.identity);
                if focused {
                    let ring = RoundedRect::new(
                        f64::from(x - 3.0),
                        f64::from(y - 3.0),
                        f64::from(x + bounds.size.width + 3.0),
                        f64::from(y + bounds.size.height + 3.0),
                        theme.control_radius,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                let box_y = y + (bounds.size.height - 20.0) / 2.0;
                let box_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(box_y),
                    f64::from(x + 20.0),
                    f64::from(box_y + 20.0),
                    5.0,
                );
                let fill = if *disabled {
                    theme.disabled_button
                } else if pressed.get() {
                    if *checked {
                        theme.accent_pressed
                    } else {
                        theme.secondary_button_pressed
                    }
                } else if *checked {
                    if hovered.get() {
                        theme.accent_hover
                    } else {
                        theme.accent
                    }
                } else if hovered.get() {
                    theme.secondary_button_hover
                } else {
                    theme.surface
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &box_rect);
                if !checked && !indeterminate {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.4),
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            theme.surface_border
                        },
                        None,
                        &box_rect,
                    );
                } else if *indeterminate {
                    let mixed = vello::kurbo::BezPath::from_vec(vec![
                        vello::kurbo::PathEl::MoveTo((x + 4.5, box_y + 10.0).into()),
                        vello::kurbo::PathEl::LineTo((x + 15.5, box_y + 10.0).into()),
                    ]);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.0),
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            theme.accent_text
                        },
                        None,
                        &mixed,
                    );
                } else {
                    let check = vello::kurbo::BezPath::from_vec(vec![
                        vello::kurbo::PathEl::MoveTo((x + 4.5, box_y + 10.5).into()),
                        vello::kurbo::PathEl::LineTo((x + 8.5, box_y + 14.0).into()),
                        vello::kurbo::PathEl::LineTo((x + 16.0, box_y + 6.0).into()),
                    ]);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.0),
                        Affine::IDENTITY,
                        if *disabled {
                            theme.disabled_text
                        } else {
                            theme.accent_text
                        },
                        None,
                        &check,
                    );
                }
                if !self.preserve_interaction_metadata {
                    self.button_bounds.push(ButtonBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        hovered,
                        pressed,
                        disabled: *disabled,
                        tooltip: None,
                        selection_group: None,
                        selection_key: None,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                }
                if !disabled && !self.preserve_interaction_metadata {
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                    });
                }
                let font_size = theme.body_font_size;
                let (text_width, text_height) = self.measure_text(label, font_size);
                self.draw_text(
                    scene,
                    label,
                    x + 30.0,
                    y + (bounds.size.height - text_height) / 2.0,
                    text_width + 2.0,
                    text_height + 2.0,
                    font_size,
                    if *disabled {
                        theme.disabled_text
                    } else {
                        theme.text
                    },
                    Wrap::None,
                );
            }
            ViewKind::TextField {
                value, placeholder, ..
            }
            | ViewKind::TextArea {
                value, placeholder, ..
            } => {
                let multiline = matches!(&node.kind, ViewKind::TextArea { .. });
                let invalid = matches!(&node.kind, ViewKind::TextField { invalid: true, .. });
                let editor = states
                    .state_for(&node.identity, TextEditorState::default())
                    .map_err(|error| error.to_string())?;
                editor.update(|state| state.synchronize_controlled_value(value));
                let focused = self.focused_text_field.as_ref() == Some(&node.identity);
                if focused {
                    let ring = RoundedRect::new(
                        f64::from(x - 2.0),
                        f64::from(y - 2.0),
                        f64::from(x + bounds.size.width + 2.0),
                        f64::from(y + bounds.size.height + 2.0),
                        10.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &ring,
                    );
                }
                let field_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    theme.input_radius,
                );
                let field_border = RoundedRect::new(
                    f64::from(x - 1.0),
                    f64::from(y - 1.0),
                    f64::from(x + bounds.size.width + 1.0),
                    f64::from(y + bounds.size.height + 1.0),
                    theme.input_radius + 1.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if invalid {
                        theme.destructive_text
                    } else {
                        theme.input_border
                    },
                    None,
                    &field_border,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.input_background,
                    None,
                    &field_rect,
                );
                let mut editor_value = editor.get();
                let (display_value, caret) = compose_preedit(value, &editor_value);
                let caret_index = clamp_boundary(&display_value, caret);
                let (caret_line, caret_line_start) = line_at_byte(&display_value, caret_index);
                let editor_font_size = theme.body_font_size;
                let editor_line_height = editor_font_size * 1.35;
                let content_width = (bounds.size.width - 24.0).max(1.0);
                let caret_layout = multiline
                    .then(|| {
                        self.text_area_cursor_position(
                            &display_value,
                            content_width,
                            caret_index,
                            editor_font_size,
                        )
                    })
                    .flatten();
                let caret_x = caret_layout.map_or_else(
                    || {
                        self.measure_text(&display_value[caret_line_start..caret_index], editor_font_size)
                            .0
                    },
                    |position| position.0,
                );
                let full_text_width = self.measure_text(&display_value, editor_font_size).0;
                let content_height = if multiline {
                    self.text_area_content_height(&display_value, content_width, editor_font_size)
                        .max((bounds.size.height - 24.0).max(editor_line_height))
                } else {
                    (bounds.size.height - 24.0).max(editor_line_height)
                };
                let max_vertical_scroll = if multiline {
                    (content_height - (bounds.size.height - 24.0).max(1.0)).max(0.0)
                } else {
                    0.0
                };
                let mut vertical_scroll =
                    editor_value.vertical_scroll.clamp(0.0, max_vertical_scroll);
                if multiline && focused {
                    let caret_top = caret_layout.map_or(caret_line as f32 * editor_line_height, |p| p.1);
                    let viewport_height = (bounds.size.height - 24.0).max(1.0);
                    if caret_top < vertical_scroll {
                        vertical_scroll = caret_top.max(0.0);
                    } else if caret_top + editor_line_height > vertical_scroll + viewport_height {
                        vertical_scroll =
                            (caret_top + editor_line_height - viewport_height).clamp(0.0, max_vertical_scroll);
                    }
                }
                if vertical_scroll != editor_value.vertical_scroll {
                    editor.update(|state| state.vertical_scroll = vertical_scroll);
                    editor_value = editor.get();
                    vertical_scroll = editor_value.vertical_scroll;
                }
                let horizontal_scroll = if multiline {
                    0.0
                } else {
                    visible_text_scroll(
                        editor_value.horizontal_scroll,
                        caret_x,
                        full_text_width,
                        content_width,
                        focused,
                    )
                };
                if horizontal_scroll != editor_value.horizontal_scroll {
                    editor.update(|state| state.horizontal_scroll = horizontal_scroll);
                    editor_value = editor.get();
                }
                let shown = if display_value.is_empty() {
                    placeholder.as_str()
                } else {
                    display_value.as_str()
                };
                let text_color = if display_value.is_empty() {
                    theme.placeholder_text
                } else {
                    theme.text
                };
                let clip_rect = Rect::new(
                    f64::from(x + 12.0),
                    f64::from(y + if multiline { 12.0 } else { 9.0 }),
                    f64::from((x + bounds.size.width - 12.0).max(x + 12.0)),
                    f64::from(y + bounds.size.height - if multiline { 12.0 } else { 6.0 }),
                );
                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                let (selection_start, selection_end) = selection_range(&editor_value, value);
                // Keep the single-line caret, selection and composition underline
                // centered on the same theme-sized line box as the rendered text.
                let single_line_top = y + (bounds.size.height - editor_line_height) * 0.5;
                if focused && selection_start != selection_end {
                    if multiline {
                        for (start_x, line_top, span_width, line_height) in self
                            .text_area_selection_spans(
                                value,
                                content_width,
                                selection_start,
                                selection_end,
                                editor_font_size,
                            )
                        {
                            let rect = Rect::new(
                                f64::from(x + 12.0 + start_x),
                                f64::from(y + 12.0 + line_top - vertical_scroll),
                                f64::from(x + 12.0 + start_x + span_width),
                                f64::from(y + 12.0 + line_top + line_height - vertical_scroll),
                            );
                            scene.fill(
                                Fill::NonZero,
                                Affine::IDENTITY,
                                theme.selection,
                                None,
                                &rect,
                            );
                        }
                    } else {
                        let start_x =
                            x + 12.0 + self.measure_text(&value[..selection_start], editor_font_size).0
                                - horizontal_scroll;
                        let end_x = x + 12.0 + self.measure_text(&value[..selection_end], editor_font_size).0
                            - horizontal_scroll;
                        let selection_rect = Rect::new(
                            f64::from(start_x),
                            f64::from(y + (bounds.size.height - editor_line_height) * 0.5),
                            f64::from(end_x),
                            f64::from(y + (bounds.size.height + editor_line_height) * 0.5),
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.selection,
                            None,
                            &selection_rect,
                        );
                    }
                }
                if multiline {
                    self.draw_text_with_scroll(
                        scene,
                        shown,
                        x + 12.0,
                        y + 12.0,
                        bounds.size.width - 24.0,
                        (bounds.size.height - 24.0).max(editor_line_height),
                        editor_font_size,
                        text_color,
                        Wrap::WordOrGlyph,
                        Scroll::new(0, vertical_scroll * self.scale_factor, 0.0),
                    );
                } else {
                    self.draw_text(
                        scene,
                        shown,
                        x + 12.0 - horizontal_scroll,
                        single_line_top,
                        bounds.size.width - 24.0,
                        (bounds.size.height - 24.0).max(editor_line_height),
                        editor_font_size,
                        text_color,
                        Wrap::None,
                    );
                }
                if focused && !editor_value.preedit.is_empty() {
                    let (composition_start, _) = selection_range(&editor_value, value);
                    let (composition_line, line_start) = line_at_byte(value, composition_start);
                    let preedit_layout = multiline
                        .then(|| {
                            self.text_area_cursor_position(
                                value,
                                content_width,
                                composition_start,
                                editor_font_size,
                            )
                        })
                        .flatten();
                    let start_x = x
                        + 12.0
                        + preedit_layout.map_or_else(
                            || {
                                self.measure_text(&value[line_start..composition_start], editor_font_size)
                                    .0
                            },
                            |position| position.0,
                        )
                        - horizontal_scroll;
                    let end_x = start_x + self.measure_text(&editor_value.preedit, editor_font_size).0;
                    let line_y = y + if multiline {
                        12.0 + preedit_layout.map_or(composition_line as f32 * editor_line_height, |p| p.1)
                            - vertical_scroll
                    } else {
                        single_line_top
                    };
                    let underline = Rect::new(
                        f64::from(start_x),
                        f64::from(line_y + editor_line_height - 1.0),
                        f64::from(end_x.max(start_x + 1.0)),
                        f64::from(line_y + editor_line_height),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.accent,
                        None,
                        &underline,
                    );
                }
                if focused && self.caret_visible {
                    let caret_x = x + 12.0 + caret_x - horizontal_scroll;
                    let caret_y = y + if multiline {
                        12.0 + caret_layout.map_or(caret_line as f32 * editor_line_height, |p| p.1)
                            - vertical_scroll
                    } else {
                        single_line_top
                    };
                    let caret_rect = Rect::new(
                        f64::from(caret_x),
                        f64::from(caret_y),
                        f64::from(caret_x + 1.0),
                        f64::from(caret_y + editor_line_height),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.text,
                        None,
                        &caret_rect,
                    );
                }
                scene.pop_layer();
                if !self.preserve_interaction_metadata {
                    self.text_field_bounds.push(TextFieldBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        value: value.clone(),
                        multiline,
                        editable: true,
                        font_size: editor_font_size,
                        editor,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: true,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                    });
                }
            }
        }
        Ok(())
    }

    /// Finds the deepest laid-out bottom edge within scroll content. Nested
    /// scroll views contribute only their viewport because they scroll on
    /// their own axis and must not expand the parent scroll range.
    pub(super) fn content_bottom(
        &self,
        layout: &LayoutTree,
        node: &ViewNode,
        parent_y: f32,
    ) -> Result<f32, String> {
        let layout_node = *self
            .layout_nodes
            .get(&node.id)
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let bounds = layout.layout(layout_node)?;
        let y = parent_y + bounds.location.y;
        let bottom = y + bounds.size.height;
        if matches!(
            node.kind,
            ViewKind::ScrollView { .. }
                | ViewKind::HorizontalScrollView { .. }
                | ViewKind::VirtualList { .. }
        ) {
            return Ok(bottom);
        }

        node.children
            .iter()
            .try_fold(bottom, |current_bottom, child| {
                Ok(current_bottom.max(self.content_bottom(layout, child, y)?))
            })
    }

    pub(super) fn content_right(
        &self,
        layout: &LayoutTree,
        node: &ViewNode,
        parent_x: f32,
    ) -> Result<f32, String> {
        let layout_node = *self
            .layout_nodes
            .get(&node.id)
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let bounds = layout.layout(layout_node)?;
        let x = parent_x + bounds.location.x;
        let right = x + bounds.size.width;
        if matches!(
            node.kind,
            ViewKind::ScrollView { .. }
                | ViewKind::HorizontalScrollView { .. }
                | ViewKind::VirtualList { .. }
        ) {
            return Ok(right);
        }
        node.children.iter().try_fold(right, |current, child| {
            Ok(current.max(self.content_right(layout, child, x)?))
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_text(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
    ) {
        self.draw_text_with_scroll(
            scene,
            text,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            Scroll::default(),
        );
    }

    pub(super) fn draw_open_select_menu(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport_height: f32,
    ) {
        let Some(identity) = self.open_select.as_ref() else {
            return;
        };
        let Some(select) = self
            .select_bounds
            .iter()
            .find(|select| &select.identity == identity)
            .cloned()
        else {
            self.open_select = None;
            return;
        };
        if select.disabled {
            self.open_select = None;
            return;
        }
        let row_height = 32.0_f32;
        let below_y = select.y + select.height + 4.0;
        let available_below = (viewport_height - 8.0 - below_y).max(0.0);
        let available_above = (select.y - 32.0).max(0.0);
        let rows_below = (available_below / row_height).floor() as usize;
        let rows_above = (available_above / row_height).floor() as usize;
        let show_above = rows_above > rows_below;
        let visible_count = select
            .options
            .len()
            .min(10)
            .min(rows_below.max(rows_above).max(1));
        let max_start = select.options.len().saturating_sub(visible_count);
        self.select_menu_scroll = self.select_menu_scroll.min(max_start);
        let start = self.select_menu_scroll;
        let end = (start + visible_count).min(select.options.len());
        let top = if show_above {
            select.y - 4.0 - row_height * visible_count as f32
        } else {
            below_y
        };
        if let Some(bounds) = self
            .select_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == select.identity)
        {
            bounds.menu_y = top;
            bounds.menu_start = start;
            bounds.visible_count = end.saturating_sub(start);
        }
        let bottom = top + row_height * visible_count as f32;
        let menu = RoundedRect::new(
            f64::from(select.x),
            f64::from(top),
            f64::from(select.x + select.width),
            f64::from(bottom),
            8.0,
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &menu);
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &menu,
        );
        for (index, option) in select.options.iter().enumerate().take(end).skip(start) {
            let y = top + row_height * (index - start) as f32;
            if option.id == select.selected {
                let highlight = RoundedRect::new(
                    f64::from(select.x + 3.0),
                    f64::from(y + 2.0),
                    f64::from(select.x + select.width - 3.0),
                    f64::from(y + row_height - 2.0),
                    5.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button_hover,
                    None,
                    &highlight,
                );
            }
            let font_size = theme.body_font_size;
            let (_, text_height) = self.measure_text(&option.label, font_size);
            self.draw_text(
                scene,
                &option.label,
                select.x + 12.0,
                y + (row_height - text_height) / 2.0,
                select.width - 24.0,
                text_height + 2.0,
                font_size,
                theme.text,
                Wrap::None,
            );
        }
    }

    pub(super) fn draw_open_context_menu(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport_width: f32,
        viewport_height: f32,
    ) {
        let Some(open) = self.open_context_menu.clone() else {
            return;
        };
        let Some(bounds) = self
            .context_menu_bounds
            .iter()
            .find(|bounds| bounds.identity == open.identity)
            .cloned()
        else {
            self.open_context_menu = None;
            return;
        };
        let width = bounds
            .items
            .iter()
            .map(|item| self.measure_text(&item.label, theme.body_font_size).0 + 48.0)
            .fold(184.0_f32, f32::max)
            .min(360.0)
            .min(viewport_width.max(1.0));
        let visible_rows = bounds
            .items
            .len()
            .min(12)
            .min((((viewport_height - 20.0).max(32.0) / 32.0).floor()) as usize);
        let height = visible_rows as f32 * 32.0 + 12.0;
        let x = open
            .anchor_x
            .clamp(4.0, (viewport_width - width - 4.0).max(4.0));
        let y = open
            .anchor_y
            .clamp(4.0, (viewport_height - height - 4.0).max(4.0));
        if let Some(open) = &mut self.open_context_menu {
            open.x = x;
            open.y = y;
            open.width = width;
            open.height = height;
            open.start_index = open
                .start_index
                .max(open.selected.saturating_add(1).saturating_sub(visible_rows));
            open.start_index = open
                .start_index
                .min(bounds.items.len().saturating_sub(visible_rows));
        }

        let shadow = RoundedRect::new(
            f64::from(x + 2.0),
            f64::from(y + 3.0),
            f64::from(x + width + 2.0),
            f64::from(y + height + 3.0),
            9.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(0, 0, 0, 64),
            None,
            &shadow,
        );
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            8.0,
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &panel);
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &panel,
        );
        for (index, item) in bounds
            .items
            .iter()
            .enumerate()
            .skip(open.start_index)
            .take(visible_rows)
        {
            let row_y = y + 6.0 + (index - open.start_index) as f32 * 32.0;
            if index == open.selected && !item.disabled {
                let highlight = RoundedRect::new(
                    f64::from(x + 5.0),
                    f64::from(row_y),
                    f64::from(x + width - 5.0),
                    f64::from(row_y + 30.0),
                    5.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button_hover,
                    None,
                    &highlight,
                );
            }
            self.draw_text(
                scene,
                &item.label,
                x + 14.0,
                row_y + 4.0,
                width - 28.0,
                22.0,
                theme.body_font_size,
                if item.disabled {
                    theme.disabled_text
                } else {
                    theme.text
                },
                Wrap::None,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_text_with_scroll(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        scroll: Scroll,
    ) {
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            target: None,
        }];
        self.draw_styled_text_with_scroll(
            scene, &spans, x, y, width, height, font_size, color, wrap, scroll, None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_markdown(
        &mut self,
        scene: &mut Scene,
        spans: &[TextSpan],
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        theme: &Theme,
    ) {
        self.draw_styled_text_with_scroll(
            scene,
            spans,
            x,
            y,
            width,
            height,
            font_size,
            theme.text,
            Wrap::WordOrGlyph,
            Scroll::default(),
            Some(theme),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_styled_text_with_scroll(
        &mut self,
        scene: &mut Scene,
        spans: &[TextSpan],
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        scroll: Scroll,
        theme: Option<&Theme>,
    ) {
        let mut signature = markdown_cache_signature(spans);
        if let Some(font) = self.font_family.as_deref() {
            signature.push_str("|font:");
            signature.push_str(font);
        }
        if let Some(theme) = theme {
            let accent = theme.accent.to_rgba8();
            let secondary = theme.secondary_text.to_rgba8();
            signature.push_str(&format!(
                "|theme:{},{},{},{}:{},{},{},{}",
                accent.r,
                accent.g,
                accent.b,
                accent.a,
                secondary.r,
                secondary.g,
                secondary.b,
                secondary.a,
            ));
        }
        let scale_factor = self.scale_factor;
        // Text is rasterized into a physical-pixel image before being placed
        // in the vector scene. Keep its origin on the same physical pixel
        // grid so fractional logical layout changes do not make glyph edges
        // pulse between adjacent coverage patterns while scrolling.
        let x = snap_to_physical_pixel(x, scale_factor);
        let y = snap_to_physical_pixel(y, scale_factor);
        let scaled_font_size = (font_size * scale_factor).round().max(1.0);
        let rgba = color.to_rgba8();
        let raster_width = (width * scale_factor).ceil().max(1.0) as u32;
        let raster_height = (height * scale_factor).ceil().max(scaled_font_size) as u32;
        let wrap_key = match wrap {
            Wrap::None => 0,
            Wrap::Glyph => 1,
            Wrap::Word => 2,
            Wrap::WordOrGlyph => 3,
        };
        let image_key = TextImageKey {
            text: signature.clone(),
            font_size: scaled_font_size as u32,
            width: raster_width,
            height: raster_height,
            color: [rgba.r, rgba.g, rgba.b, rgba.a],
            wrap: wrap_key,
            scroll_line: scroll.line,
            scroll_vertical: scroll.vertical.to_bits(),
            scroll_horizontal: scroll.horizontal.to_bits(),
        };
        if let Some(image) = self.text_images.get(&image_key).cloned() {
            self.text_image_clock = self.text_image_clock.wrapping_add(1);
            self.text_image_recency
                .insert(image_key.clone(), self.text_image_clock);
            scene.draw_image(
                &ImageBrush::new(image),
                Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale(1.0 / f64::from(scale_factor)),
            );
            return;
        }
        let key = (signature, scaled_font_size as u32);
        self.touch_text_buffer(&key);
        let font_family = self.font_family.clone();
        let Self {
            font_system,
            swash_cache,
            text_buffers,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_font_size, scaled_font_size * 1.35),
            );
            let default_attrs = ui_font_attrs_with(font_family.as_deref());
            let attrs_for = |span: &TextSpan| {
                let mut attrs = ui_font_attrs_with(font_family.as_deref());
                match span.style {
                    TextSpanStyle::Plain => {}
                    TextSpanStyle::Medium => attrs = attrs.weight(Weight::MEDIUM),
                    TextSpanStyle::Semibold => attrs = attrs.weight(Weight::SEMIBOLD),
                    TextSpanStyle::Strong => attrs = attrs.weight(Weight::BOLD),
                    TextSpanStyle::Emphasis => attrs = attrs.style(TextStyle::Italic),
                    TextSpanStyle::Code => attrs = attrs.family(Family::Monospace),
                    TextSpanStyle::Link => {
                        if let Some(theme) = theme {
                            let color = theme.accent.to_rgba8();
                            attrs = attrs
                                .color(TextColor::rgba(color.r, color.g, color.b, color.a))
                                .underline(UnderlineStyle::Single);
                        } else {
                            attrs = attrs.underline(UnderlineStyle::Single);
                        }
                    }
                }
                if span.style != TextSpanStyle::Link
                    && span.style == TextSpanStyle::Code
                    && let Some(theme) = theme
                {
                    let color = theme.secondary_text.to_rgba8();
                    attrs = attrs.color(TextColor::rgba(color.r, color.g, color.b, color.a));
                }
                attrs
            };
            let rich_spans = spans
                .iter()
                .map(|span| (span.text.as_str(), attrs_for(span)))
                .collect::<Vec<_>>();
            buffer.set_rich_text(rich_spans, &default_attrs, Shaping::Advanced, None);
            buffer
        });
        buffer.set_size(
            Some((width * scale_factor).max(1.0)),
            Some((height * scale_factor).max(scaled_font_size)),
        );
        buffer.set_wrap(wrap);
        buffer.set_scroll(scroll);
        let mut pixels = vec![0; (raster_width * raster_height * 4) as usize];
        buffer.draw(
            font_system,
            swash_cache,
            TextColor::rgba(rgba.r, rgba.g, rgba.b, rgba.a),
            |pixel_x, pixel_y, glyph_width, glyph_height, pixel_color| {
                let [r, g, b, a] = pixel_color.as_rgba();
                for dy in 0..glyph_height {
                    for dx in 0..glyph_width {
                        let target_x = pixel_x + dx as i32;
                        let target_y = pixel_y + dy as i32;
                        if target_x < 0
                            || target_y < 0
                            || target_x >= raster_width as i32
                            || target_y >= raster_height as i32
                        {
                            continue;
                        }
                        let offset =
                            ((target_y as u32 * raster_width + target_x as u32) * 4) as usize;
                        if a >= pixels[offset + 3] {
                            pixels[offset..offset + 4].copy_from_slice(&[r, g, b, a]);
                        }
                    }
                }
            },
        );
        let image = ImageData {
            data: Blob::new(Arc::new(pixels.into_boxed_slice())),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: raster_width,
            height: raster_height,
        };
        let image_bytes = (raster_width as usize)
            .saturating_mul(raster_height as usize)
            .saturating_mul(4);
        const TEXT_IMAGE_CACHE_LIMIT_BYTES: usize = 16 * 1024 * 1024;
        if image_bytes <= TEXT_IMAGE_CACHE_LIMIT_BYTES {
            while self.text_image_cache_bytes.saturating_add(image_bytes)
                > TEXT_IMAGE_CACHE_LIMIT_BYTES
            {
                let Some(oldest) = self
                    .text_image_recency
                    .iter()
                    .min_by_key(|(_, used_at)| *used_at)
                    .map(|(key, _)| key.clone())
                else {
                    break;
                };
                self.text_image_recency.remove(&oldest);
                if self.text_images.remove(&oldest).is_some() {
                    self.text_image_cache_bytes = self.text_image_cache_bytes.saturating_sub(
                        (oldest.width as usize)
                            .saturating_mul(oldest.height as usize)
                            .saturating_mul(4),
                    );
                }
            }
            self.text_image_cache_bytes = self.text_image_cache_bytes.saturating_add(image_bytes);
            self.text_image_clock = self.text_image_clock.wrapping_add(1);
            self.text_image_recency
                .insert(image_key.clone(), self.text_image_clock);
            self.text_images.insert(image_key, image.clone());
        }
        scene.draw_image(
            &ImageBrush::new(image),
            Affine::translate((f64::from(x), f64::from(y)))
                * Affine::scale(1.0 / f64::from(scale_factor)),
        );
    }
}

fn snap_to_physical_pixel(logical: f32, scale_factor: f32) -> f32 {
    if logical.is_finite() && scale_factor.is_finite() && scale_factor > 0.0 {
        (logical * scale_factor).round() / scale_factor
    } else {
        logical
    }
}

fn grid_item_placement(
    start: Option<u32>,
    span: u32,
) -> taffy::prelude::Line<taffy::prelude::GridPlacement> {
    if let Some(start) = start {
        let mut placement = taffy::prelude::line::<
            taffy::prelude::Line<taffy::prelude::GridPlacement>,
        >(start as i16);
        placement.end = taffy::prelude::GridPlacement::Span(span as u16);
        placement
    } else {
        taffy::prelude::span(span as u16)
    }
}
