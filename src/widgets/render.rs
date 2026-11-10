use super::*;

pub(super) fn collect_table_focus_paths(
    node: &ViewNode,
    inside_table: bool,
    virtual_lists: &mut HashSet<crate::view::NodePath>,
    cells: &mut HashSet<crate::view::NodePath>,
) {
    let inside_table = inside_table
        || node
            .accessibility
            .as_ref()
            .is_some_and(|properties| properties.name.as_deref() == Some("Table"));
    if inside_table && matches!(node.kind, ViewKind::VirtualList { .. }) {
        virtual_lists.insert(node.identity.clone());
        for row in &node.children {
            collect_table_text_cells(row, cells);
        }
    }
    for child in &node.children {
        collect_table_focus_paths(child, inside_table, virtual_lists, cells);
    }
}

fn paint_table_cell_focus_ring(
    scene: &mut Scene,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: Color,
) {
    let ring = RoundedRect::new(
        f64::from(x - 1.0),
        f64::from(y - 1.0),
        f64::from(x + width + 1.0),
        f64::from(y + height + 1.0),
        3.0,
    );
    scene.stroke(
        &vello::kurbo::Stroke::new(2.0),
        Affine::IDENTITY,
        color,
        None,
        &ring,
    );
}

fn collect_table_text_cells(node: &ViewNode, cells: &mut HashSet<crate::view::NodePath>) {
    if matches!(
        node.kind,
        ViewKind::Text(_)
            | ViewKind::TextSized { .. }
            | ViewKind::TextWeighted { .. }
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
    ) {
        cells.insert(node.identity.clone());
    }
    for child in &node.children {
        collect_table_text_cells(child, cells);
    }
}

fn card_hover_color(value: Option<&str>) -> Option<Color> {
    let hex = value?.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(Color::from_rgb8(
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ))
}

fn markdown_font_size(spans: &[TextSpan], theme: &Theme) -> f32 {
    match spans.iter().find_map(|span| span.role) {
        Some(TextRole::Title) => theme.title_font_size,
        Some(TextRole::Caption) => theme.caption_font_size,
        Some(TextRole::Body | TextRole::Low | TextRole::Accent) | None => theme.body_font_size,
    }
}

/// Formats a ruler tick label: whole seconds and above as M:SS, sub-second
/// steps as M:SS.d with the precision the step implies.
fn format_tick_label(time: f64) -> String {
    let total_seconds = time.max(0.0);
    let minutes = (total_seconds / 60.0).floor();
    let seconds = total_seconds - minutes * 60.0;
    if seconds >= 59.95 {
        // Carry rounding artifacts into the next minute.
        let minutes = minutes + 1.0;
        return format!("{minutes:.0}:00");
    }
    format!("{minutes:.0}:{seconds:04.1}")
}

fn compact_control_height(font_size: f32) -> f32 {
    // Keep text controls dense at the default 16px body size while allowing
    // larger theme typography enough room for its full line box.
    (font_size * 1.35 + 4.0).max(22.0)
}

fn text_weight(kind: &ViewKind) -> TextWeight {
    match kind {
        ViewKind::TextWeighted { weight, .. } => *weight,
        _ => TextWeight::Regular,
    }
}

fn vertical_flex_grow_weight(node: &ViewNode) -> f32 {
    match &node.kind {
        ViewKind::Grow { weight } => *weight as f32,
        ViewKind::VStack
        | ViewKind::Stack {
            axis: StackAxis::Vertical,
            ..
        }
        | ViewKind::AlignedStack {
            axis: StackAxis::Vertical,
            ..
        }
        | ViewKind::Card
        | ViewKind::CardStyled { .. }
        | ViewKind::DragSource { .. }
        | ViewKind::DropTarget { .. }
        | ViewKind::ContextMenu { .. }
        | ViewKind::SelectionItem { .. }
        | ViewKind::ForEach
        | ViewKind::Conditional { .. } => node.children.iter().map(vertical_flex_grow_weight).sum(),
        // Responsive branches are alternatives, not simultaneous children.
        // Reserve the largest branch weight so changing width does not leave
        // a selected branch's Grow without the height it was declared to use.
        ViewKind::Responsive { .. } => node
            .children
            .iter()
            .map(vertical_flex_grow_weight)
            .fold(0.0, f32::max),
        ViewKind::Center => 1.0,
        // These wrappers have no fixed height of their own. Passing the
        // weight through lets an inner Grow receive the ancestor's free space.
        ViewKind::Padding { .. }
        | ViewKind::LayoutLimits { .. }
        | ViewKind::Opacity { .. }
        | ViewKind::Offset { .. }
        | ViewKind::Material { .. }
        | ViewKind::PointerLighting { .. }
        | ViewKind::HoverAction { .. }
        | ViewKind::Frame { height: None, .. } => {
            node.children.first().map_or(0.0, vertical_flex_grow_weight)
        }
        _ => 0.0,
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
    pub(super) fn finalize_responsive_branches(
        &mut self,
        node: &ViewNode,
        layout: &mut LayoutTree,
    ) -> Result<bool, String> {
        let mut changed = false;
        if let ViewKind::AdaptiveGrid { spec } = &node.kind
            && let Some(grid_layout) = self.layout_nodes.get(&node.id).copied()
        {
            let width = layout.layout(grid_layout)?.size.width;
            let columns = crate::layout::AdaptiveGridMetrics::resolve(
                width,
                spec.min_item_width,
                spec.max_item_width,
                spec.max_columns,
                spec.spacing,
                node.children.len(),
            )
            .map_or(1, |metrics| metrics.columns);
            changed |= layout.set_grid_columns(
                grid_layout,
                columns,
                spec.min_item_width as f32,
                spec.max_item_width.map(|value| value as f32),
            )?;
        }
        if let ViewKind::VirtualList {
            variable_height: true,
            start_index,
            ..
        } = &node.kind
        {
            // Record each mounted row's measured height so the scroll extent
            // and window placement refine as rows become visible.
            let range = self
                .virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..0);
            for (window_offset, child) in node.children[range.clone()].iter().enumerate() {
                let global_index = start_index.saturating_add(range.start + window_offset);
                let Some(child_layout) = self.layout_nodes.get(&child.id).copied() else {
                    continue;
                };
                let measured = layout.layout(child_layout)?.size.height;
                if measured <= 0.0 {
                    continue;
                }
                let key = (node.identity.clone(), global_index);
                if self.virtual_row_heights.get(&key).copied() != Some(measured) {
                    self.virtual_row_heights.insert(key, measured);
                    changed = true;
                }
            }
        }
        if let ViewKind::VirtualList {
            grid: Some(spec), ..
        } = &node.kind
            && let Some(content_layout) = self.virtual_content_nodes.get(&node.identity).copied()
        {
            let width = layout.layout(content_layout)?.size.width;
            let columns = crate::layout::AdaptiveGridMetrics::resolve(
                width,
                spec.min_item_width,
                spec.max_item_width,
                spec.max_columns,
                spec.spacing,
                1,
            )
            .map_or(1, |metrics| metrics.columns);
            changed |= layout.set_grid_columns(
                content_layout,
                columns,
                spec.min_item_width as f32,
                spec.max_item_width.map(|value| value as f32),
            )?;
        }
        if let ViewKind::Responsive {
            breakpoint,
            regular_breakpoint,
            has_compact,
            has_regular,
        } = node.kind
        {
            let responsive_layout = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| "missing Responsive layout node".to_owned())?;
            let width = layout.layout(responsive_layout)?.size.width;
            let selected = crate::view::responsive_selected_child_index(
                breakpoint,
                regular_breakpoint,
                has_compact,
                has_regular,
                node.children.len(),
                width,
            );
            for (index, child) in node.children.iter().enumerate() {
                let child_layout = *self
                    .layout_nodes
                    .get(&child.id)
                    .ok_or_else(|| "missing Responsive branch layout node".to_owned())?;
                let display = if index == selected {
                    taffy::style::Display::Flex
                } else {
                    taffy::style::Display::None
                };
                changed |= layout.set_display(child_layout, display)?;
            }
            if let Some(child) = node.children.get(selected)
                && let Some(child_layout) = self.layout_nodes.get(&child.id).copied()
            {
                let branch_height = layout.layout(child_layout)?.size.height;
                if branch_height.is_finite() && branch_height > 0.0 {
                    // Inactive branches stay retained for stable identity; only
                    // the visible branch should determine the row's height.
                    changed |= layout.set_fixed_height(responsive_layout, branch_height)?;
                }
            }
        }
        for child in &node.children {
            changed |= self.finalize_responsive_branches(child, layout)?;
        }
        Ok(changed)
    }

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
            ViewKind::Offset { x, y } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    // Relative positioning shifts the painted and hit-test
                    // box without reflowing siblings or changing the slot
                    // the node occupies in flow.
                    position: taffy::style::Position::Relative,
                    inset: taffy::geometry::Rect {
                        top: taffy::style::LengthPercentageAuto::length(*y as f32),
                        left: taffy::style::LengthPercentageAuto::length(*x as f32),
                        right: taffy::style::LengthPercentageAuto::auto(),
                        bottom: taffy::style::LengthPercentageAuto::auto(),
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
                // The overlay viewport and Center wrapper fill the window;
                // the dialog nested inside Center keeps its intrinsic size.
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
            ViewKind::ScrollView {
                height,
                auto_height,
                ..
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::STRETCH,
                    justify_content: taffy::JustifyContent::FLEX_START,
                    size: LayoutSize {
                        // A vertical scroll region occupies its parent's width;
                        // leaving this intrinsic makes long descendants widen
                        // the scroll content and get clipped instead of wrap.
                        width: taffy::style::Dimension::percent(1.0),
                        height: if *auto_height {
                            taffy::style::Dimension::auto()
                        } else if *height == crate::view::OVERLAY_AUTO_SCROLL_HEIGHT {
                            // Modal overlay scroll regions request the whole
                            // parent and are then clamped to 88% by the
                            // overlay layout pass.
                            taffy::style::Dimension::percent(1.0)
                        } else {
                            length((*height).max(1) as f32)
                        },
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
            ViewKind::SyncScroll { .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| {
                        self.create_layout_node_in_parent(layout, child, parent_is_horizontal)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: taffy::style::Dimension::percent(1.0),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: length(0.0),
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::HorizontalScrollView { width, .. } => {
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
                height,
                row_height,
                grid,
                variable_height,
                ..
            } => self.create_virtual_list_layout(
                layout,
                node,
                *height,
                *row_height,
                grid.as_ref(),
                *variable_height,
                parent_is_horizontal,
            ),
            ViewKind::Frame {
                width,
                height,
                animation,
                ..
            } => {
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
                // Animated frames tween their declared size toward the target
                // while siblings keep the slot the target would occupy.
                let (width, height) = {
                    let sampled = self.sample_frame(
                        &node.identity,
                        [
                            width.map(|value| value as f32),
                            height.map(|value| value as f32),
                        ],
                        *animation,
                    );
                    (
                        sampled[0].map(|value| value.round().max(0.0) as u32),
                        sampled[1].map(|value| value.round().max(0.0) as u32),
                    )
                };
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
                    flex_grow: if !parent_is_horizontal && height.is_none() {
                        node.children.first().map_or(0.0, vertical_flex_grow_weight)
                    } else {
                        0.0
                    },
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::TableColumnTrack { width, .. } => {
                let width = width.map(|value| value as f32);
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.fill_frame_child(*child, true, false)?;
                }
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    flex_basis: if width.is_none() {
                        length(0.0)
                    } else {
                        length(width.unwrap_or(0.0))
                    },
                    min_size: LayoutSize {
                        width: width.map_or_else(|| length(0.0), length),
                        height: length(0.0),
                    },
                    align_items: taffy::AlignItems::STRETCH,
                    ..Default::default()
                };
                self.upsert_layout_node(layout, node, style, &children, parent_is_horizontal)
            }
            ViewKind::RelativeFrame {
                height,
                min_height,
                max_height,
            } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, false))
                    .collect::<Result<Vec<_>, _>>()?;
                if let Some(child) = children.first() {
                    layout.fill_frame_child(*child, false, true)?;
                }
                // Taffy resolves the fraction from a definite parent height;
                // min/max then clamp the computed logical-pixel size.
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: taffy::style::Dimension::percent(*height),
                    },
                    min_size: LayoutSize {
                        width: length(0.0),
                        height: min_height
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::auto(),
                        height: max_height
                            .map_or_else(taffy::style::LengthPercentageAuto::auto, |value| {
                                taffy::style::LengthPercentageAuto::length(value as f32)
                            }),
                    },
                    align_items: taffy::AlignItems::STRETCH,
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
                    flex_grow: if parent_is_horizontal {
                        0.0
                    } else {
                        node.children.first().map_or(0.0, vertical_flex_grow_weight)
                    },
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
            ViewKind::Opacity { .. }
            | ViewKind::Scale { .. }
            | ViewKind::Material { .. }
            | ViewKind::PointerLighting { .. }
            | ViewKind::HoverAction { .. } => {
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
            | ViewKind::Conditional { .. } => {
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
            ViewKind::Markdown { spans } => {
                let text = markdown_plain_text(spans);
                let spacing = spans
                    .iter()
                    .find_map(|span| span.letter_spacing)
                    .map(f32::from);
                let font_family = spans.iter().find_map(|span| span.font_family.as_deref());
                let (width, height) = self.measure_text_spaced(
                    &text,
                    markdown_font_size(spans, &self.theme),
                    spacing.unwrap_or(0.0),
                    font_family,
                    Some(self.text_wrap_width),
                );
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
                    // Canvases have no intrinsic size: they take their slot
                    // from an explicit frame, flex grow, or the parent's
                    // definite height. A minimum height here would override
                    // smaller declared frames and distort host textures.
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
            ViewKind::Timeline { height, .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(*height as f32),
                    },
                    min_size: LayoutSize {
                        width: length(120.0),
                        height: length(*height as f32),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::CurveEditor { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(crate::widgets::CURVE_EDITOR_DEFAULT_HEIGHT),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::CURVE_EDITOR_MIN_HEIGHT),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::GradientPicker { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(crate::widgets::GRADIENT_PICKER_HEIGHT),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::GRADIENT_PICKER_HEIGHT),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::FontPicker { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::percent(1.0),
                        height: length(
                            crate::widgets::FONT_PICKER_MAX_ROWS as f32
                                * crate::widgets::FONT_PICKER_ROW_HEIGHT,
                        ),
                    },
                    min_size: LayoutSize {
                        width: length(220.0),
                        height: length(crate::widgets::FONT_PICKER_ROW_HEIGHT * 3.0),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Diff { rows, .. } => {
                let row_height = compact_control_height(self.theme.body_font_size);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: taffy::style::Dimension::percent(1.0),
                            height: length(8.0 + row_height * rows.len() as f32),
                        },
                        min_size: LayoutSize {
                            width: length(320.0),
                            height: length(8.0 + row_height * rows.len() as f32),
                        },
                        flex_grow: 1.0,
                        flex_shrink: 1.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::DatePicker { .. } => {
                // Header row (nav buttons + label) plus a six-week day grid:
                // 7 columns of 30px cells with 4px insets.
                let width = 4.0 + 7.0 * 32.0 + 4.0;
                let height = 30.0 + 24.0 + 6.0 * 30.0 + 4.0;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Badge { text, tone: _ } => {
                let font_size = self.theme.caption_font_size;
                let (text_width, text_height) = self.measure_text(text, font_size);
                let height = 22.0f32.max(text_height + 8.0);
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(text_width + 16.0),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Pagination { .. } => {
                // ◀ page/total ▶ on a compact 32px row.
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: length(168.0),
                            height: length(32.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::Accordion { expanded, .. } => {
                // The header row; the body (child slot 0) is hidden via
                // display when the node-scoped state says collapsed.
                let child_layout =
                    self.create_layout_node_in_parent(layout, &node.children[0], false)?;
                let expanded_now = self
                    .accordion_expanded
                    .get(&node.identity)
                    .copied()
                    .unwrap_or(*expanded);
                layout.set_display(
                    child_layout,
                    if expanded_now {
                        taffy::style::Display::Flex
                    } else {
                        taffy::style::Display::None
                    },
                )?;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Column,
                        size: LayoutSize {
                            width: taffy::style::Dimension::percent(1.0),
                            height: taffy::style::Dimension::auto(),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[child_layout],
                    parent_is_horizontal,
                )
            }
            ViewKind::Stepper { .. } => {
                // [-] [value] [+] on one 28px row; the value segment flexes.
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: length(168.0),
                            height: length(28.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::ColorPicker { .. } => {
                // Fixed presentation: a 196x148 saturation/value field, a 12px
                // hue bar, and 8px gutters, plus 4px border padding.
                let width = 204.0;
                let height = 4.0 + 148.0 + 8.0 + 12.0;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
                            height: length(height),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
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
                        height: length(compact_control_height(self.theme.body_font_size)),
                    },
                    min_size: LayoutSize {
                        width: length(144.0),
                        height: length(compact_control_height(self.theme.body_font_size)),
                    },
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::CommandPalette { .. } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: taffy::style::Dimension::auto(),
                        height: length(crate::widgets::palette_default_height()),
                    },
                    min_size: LayoutSize {
                        width: length(320.0),
                        height: length(crate::widgets::palette_min_height()),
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
            ViewKind::Button {
                swatch_color: Some(_),
                ..
            } => self.upsert_layout_node(
                layout,
                node,
                FlexStyle {
                    size: LayoutSize {
                        width: length(32.0),
                        height: length(32.0),
                    },
                    min_size: LayoutSize {
                        width: length(32.0),
                        height: length(32.0),
                    },
                    max_size: LayoutSize {
                        width: taffy::style::LengthPercentageAuto::length(32.0),
                        height: taffy::style::LengthPercentageAuto::length(32.0),
                    },
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                &[],
                parent_is_horizontal,
            ),
            ViewKind::Button { label, size, .. } if !node.children.is_empty() => {
                let density = self.theme.density.scale() as f32;
                let (_, horizontal_padding, min_height, vertical_padding) = match size {
                    ButtonSize::Small => (0.75, 20.0 * density, 28.0 * density, 8.0 * density),
                    ButtonSize::Regular => (0.875, 28.0 * density, 36.0 * density, 12.0 * density),
                    ButtonSize::Large => (1.0, 36.0 * density, 44.0 * density, 16.0 * density),
                };
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node_in_parent(layout, child, true))
                    .collect::<Result<Vec<_>, _>>()?;
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        flex_direction: taffy::FlexDirection::Row,
                        size: LayoutSize {
                            width: taffy::style::Dimension::auto(),
                            height: taffy::style::Dimension::auto(),
                        },
                        min_size: LayoutSize {
                            width: length(0.0),
                            height: length(min_height),
                        },
                        align_items: taffy::AlignItems::CENTER,
                        justify_content: taffy::JustifyContent::CENTER,
                        padding: taffy::geometry::Rect {
                            left: taffy::style::LengthPercentage::length(horizontal_padding / 2.0),
                            right: taffy::style::LengthPercentage::length(horizontal_padding / 2.0),
                            top: taffy::style::LengthPercentage::length(vertical_padding / 2.0),
                            bottom: taffy::style::LengthPercentage::length(vertical_padding / 2.0),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &children,
                    parent_is_horizontal,
                )
            }
            ViewKind::Button {
                label,
                size,
                icon_name,
                ..
            } => {
                // These size ratios preserve the built-in scale at the default
                // 16px body token while letting custom themes scale button text.
                // Density scales control dimensions; typography stays put.
                let density = self.theme.density.scale() as f32;
                let (font_scale, horizontal_padding, min_height, vertical_padding): (
                    f32,
                    f32,
                    f32,
                    f32,
                ) = match size {
                    ButtonSize::Small => (0.75, 20.0 * density, 28.0 * density, 8.0 * density),
                    ButtonSize::Regular => (0.875, 28.0 * density, 36.0 * density, 12.0 * density),
                    ButtonSize::Large => (1.0, 36.0 * density, 44.0 * density, 16.0 * density),
                };
                let font_size = self.theme.body_font_size * font_scale;
                let height = min_height.max(font_size * 1.35 + vertical_padding);
                let has_visible_label =
                    !label.is_empty() && icon_name.as_deref() != Some(label.as_str());
                let icon_size = (height * 0.58).clamp(15.0, 24.0);
                let icon_gap = 8.0;
                let width = if icon_name.is_some() && !has_visible_label {
                    // Icon-only buttons square off around the glyph.
                    (icon_size + horizontal_padding * 0.75).max(height)
                } else if icon_name.is_some() {
                    let (text_width, _) = self.measure_text(label, font_size);
                    icon_size + icon_gap + text_width + horizontal_padding
                } else {
                    let (text_width, _) = self.measure_text(label, font_size);
                    text_width + horizontal_padding
                };
                self.upsert_layout_node(
                    layout,
                    node,
                    FlexStyle {
                        size: LayoutSize {
                            width: length(width),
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
                            height: length(compact_control_height(font_size)),
                        },
                        flex_shrink: 0.0,
                        ..Default::default()
                    },
                    &[],
                    parent_is_horizontal,
                )
            }
            ViewKind::TextField { .. } => {
                // Share Select and Checkbox's compact line-box height so a
                // settings row does not grow just because it contains an input.
                let min_height = compact_control_height(self.theme.body_font_size);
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

    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_virtual_list_layout(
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
        let existing = self
            .retained_layout_nodes
            .get(&identity)
            .map(|(node, _)| *node);
        let layout_node = layout.upsert(existing, style, children)?;
        let generation = self.layout_walk_generation;
        self.retained_layout_nodes
            .insert(identity.clone(), (layout_node, generation));
        Ok(layout_node)
    }

    pub(super) fn map_retained_layout_nodes(&mut self, node: &ViewNode) -> Result<(), String> {
        let layout_node = self
            .retained_layout_nodes
            .get(&node.identity)
            .map(|(node, _)| *node)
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
                self.measure_text_wrapped_weighted(
                    text,
                    font_size,
                    self.text_wrap_width,
                    text_weight(&node.kind),
                )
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
            let spacing = spans
                .iter()
                .find_map(|span| span.letter_spacing)
                .map(f32::from);
            let font_family = spans.iter().find_map(|span| span.font_family.as_deref());
            let (width, height) = self.measure_text_spaced(
                &text,
                markdown_font_size(spans, &self.theme),
                spacing.unwrap_or(0.0),
                font_family,
                Some(self.text_wrap_width),
            );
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
                let (width, height) =
                    self.measure_text_wrapped_weighted(text, font_size, available_width, weight);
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
            let spacing = spans
                .iter()
                .find_map(|span| span.letter_spacing)
                .map(f32::from);
            let font_family = spans.iter().find_map(|span| span.font_family.as_deref());
            let intrinsic_width = self
                .measure_text_spaced(
                    &text,
                    markdown_font_size(spans, &self.theme),
                    spacing.unwrap_or(0.0),
                    font_family,
                    None,
                )
                .0;
            if available_width + 0.5 < intrinsic_width {
                let (width, height) = self.measure_text_spaced(
                    &text,
                    markdown_font_size(spans, &self.theme),
                    spacing.unwrap_or(0.0),
                    font_family,
                    Some(available_width),
                );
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
        if self.font_profile.is_some() {
            return self.measure_text_spaced(text, font_size, 0.0, None, None);
        }
        self.measure_text_weighted(text, font_size, TextWeight::Regular)
    }

    pub(super) fn fit_text_with_overflow(
        &mut self,
        text: &str,
        width: f32,
        font_size: f32,
        overflow: crate::view::TextOverflow,
    ) -> String {
        if self.measure_text(text, font_size).0 <= width {
            return text.to_owned();
        }
        match overflow {
            crate::view::TextOverflow::Visible => text.to_owned(),
            crate::view::TextOverflow::Clip => {
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let mut low = 0;
                let mut high = graphemes.len();
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let candidate = graphemes[..middle].concat();
                    if self.measure_text(&candidate, font_size).0 <= width {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                graphemes[..low].concat()
            }
            crate::view::TextOverflow::Ellipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text(ellipsis, font_size).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let mut low = 0;
                let mut high = graphemes.len();
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let mut candidate = graphemes[..middle].concat();
                    candidate.push_str(ellipsis);
                    if self.measure_text(&candidate, font_size).0 <= width {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let mut result = graphemes[..low].concat();
                result.push_str(ellipsis);
                result
            }
            crate::view::TextOverflow::StartEllipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text(ellipsis, font_size).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let total = graphemes.len();
                let mut low = 0;
                let mut high = total;
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let mut candidate = String::from(ellipsis);
                    candidate.push_str(&graphemes[total - middle..].concat());
                    if self.measure_text(&candidate, font_size).0 <= width {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let mut result = String::from(ellipsis);
                result.push_str(&graphemes[total - low..].concat());
                result
            }
            crate::view::TextOverflow::CenterEllipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text(ellipsis, font_size).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let total = graphemes.len();
                let mut low = 0;
                let mut high = total;
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let head_len = middle / 2;
                    let tail_len = middle - head_len;
                    let mut candidate = graphemes[..head_len].concat();
                    candidate.push_str(ellipsis);
                    candidate.push_str(&graphemes[total - tail_len..].concat());
                    if self.measure_text(&candidate, font_size).0 <= width {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let head_len = low / 2;
                let tail_len = low - head_len;
                let mut result = graphemes[..head_len].concat();
                result.push_str(ellipsis);
                result.push_str(&graphemes[total - tail_len..].concat());
                result
            }
        }
    }

    /// The ruler's reference label width and the minimum major-tick spacing
    /// that keeps labels readable. Shared by the renderer and keyboard
    /// stepping so both derive the same tick interval.
    pub(super) fn timeline_ruler_metrics(&mut self) -> (f32, f64) {
        let (label_width, _) = self.measure_text("00:00.0", self.theme.caption_font_size);
        (label_width, (f64::from(label_width) + 24.0).max(64.0))
    }

    fn measure_text_spaced(
        &mut self,
        text: &str,
        font_size: f32,
        letter_spacing: f32,
        family_override: Option<&str>,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        if family_override.is_none()
            && let Some(profile) = self.font_profile.as_ref()
        {
            let source = [TextSpan {
                text: text.to_owned(),
                style: TextSpanStyle::Plain,
                role: None,
                target: None,
                letter_spacing: (letter_spacing != 0.0).then_some(letter_spacing.round() as i16),
                font_family: None,
                font_scale_per_mille: None,
            }];
            let spans = font_profile_spans(&source, profile);
            let font_family = self.font_family.clone();
            let mut buffer = Buffer::new(
                &mut self.font_system,
                Metrics::new(font_size, font_size * 1.35),
            );
            let runs = spans
                .iter()
                .map(|span| {
                    let mut attrs =
                        ui_font_attrs_with(span.font_family.as_deref().or(font_family.as_deref()))
                            .letter_spacing(span.letter_spacing.unwrap_or(0) as f32);
                    if let Some(height) = span.font_scale_per_mille {
                        attrs = attrs.metrics(Metrics::new(
                            font_size * f32::from(height) / 1000.0,
                            font_size * 1.35,
                        ));
                    }
                    (span.text.as_str(), attrs)
                })
                .collect::<Vec<_>>();
            let default_attrs = ui_font_attrs_with(font_family.as_deref());
            buffer.set_rich_text(runs, &default_attrs, Shaping::Advanced, None);
            buffer.set_size(max_width.map(|width| width.max(1.0)), None);
            buffer.set_wrap(if max_width.is_some() {
                Wrap::WordOrGlyph
            } else {
                Wrap::None
            });
            let mut borrowed = buffer.borrow_with(&mut self.font_system);
            let width = borrowed
                .layout_runs()
                .map(|run| run.line_w)
                .fold(0.0_f32, f32::max);
            let height = borrowed
                .layout_runs()
                .map(|run| run.line_height)
                .sum::<f32>()
                .max(font_size * 1.35);
            return (width.max(1.0), height);
        }
        if letter_spacing == 0.0 && family_override.is_none() {
            return match max_width {
                Some(width) => self.measure_text_wrapped(text, font_size, width),
                None => self.measure_text(text, font_size),
            };
        }
        let font_family = family_override
            .map(str::to_owned)
            .or_else(|| self.font_family.clone());
        let attrs = ui_font_attrs_with(font_family.as_deref()).letter_spacing(letter_spacing);
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * 1.35),
        );
        buffer.set_size(max_width.map(|width| width.max(1.0)), None);
        buffer.set_wrap(if max_width.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        });
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let mut borrowed = buffer.borrow_with(&mut self.font_system);
        let width = borrowed
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0_f32, f32::max);
        let height = borrowed
            .layout_runs()
            .map(|run| run.line_height)
            .sum::<f32>()
            .max(font_size * 1.35);
        (width.max(1.0), height)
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
        let (intrinsic_width, intrinsic_height) =
            self.measure_text_weighted(text, font_size, weight);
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
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<(), String> {
        // Viewport culling: a subtree whose layout box sits entirely outside
        // the visible viewport (plus a margin for shadows and glow) paints
        // nothing and cannot be interacted with, so skip the whole walk. Long
        // scroll contents keep their frame cost proportional to the visible
        // rows, not the document size. Diagnostics passes need every node, so
        // culling is disabled while recording metadata.
        if !self.preserve_interaction_metadata
            && !self.accessibility_enabled
            && !self.inspector_enabled
            && !matches!(node.kind, ViewKind::Canvas { .. })
            && let Some(viewport) = self.last_painted_viewport
        {
            const CULL_MARGIN: f32 = 64.0;
            if let Some(layout_node) = self.layout_nodes.get(&node.id)
                && let Ok(box_bounds) = layout.layout(*layout_node)
            {
                let x = parent_x + box_bounds.location.x;
                let y = parent_y + box_bounds.location.y;
                let outside = x > viewport.width as f32 + CULL_MARGIN
                    || y > viewport.height as f32 + CULL_MARGIN
                    || x + box_bounds.size.width < -CULL_MARGIN
                    || y + box_bounds.size.height < -CULL_MARGIN;
                if outside {
                    return Ok(());
                }
            }
        }
        if let ViewKind::Responsive {
            breakpoint,
            regular_breakpoint,
            has_compact,
            has_regular,
        } = node.kind
        {
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| "missing computed layout node for Responsive".to_owned())?;
            let bounds = layout.layout(layout_node)?;
            let selected = crate::view::responsive_selected_child_index(
                breakpoint,
                regular_breakpoint,
                has_compact,
                has_regular,
                node.children.len(),
                bounds.size.width,
            );
            let child = node
                .children
                .get(selected)
                .ok_or_else(|| "Responsive selected a missing branch".to_owned())?;
            return self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                parent_x + bounds.location.x,
                parent_y + bounds.location.y,
                canvas,
            );
        }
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
                canvas,
            );
            scene.pop_layer();
            return result;
        }
        if let ViewKind::Scale { factor, animation } = &node.kind {
            let child = node
                .children
                .first()
                .ok_or_else(|| "scale view is missing its child".to_owned())?;
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
            let bounds = layout.layout(layout_node)?;
            let x = parent_x + bounds.location.x;
            let y = parent_y + bounds.location.y;
            let sampled_factor = self.sample_scale(&node.identity, *factor, *animation);

            // Paint the subtree in isolation so one affine transform covers every
            // primitive (including text and custom canvas output) consistently.
            let mut child_scene = Scene::new();
            self.paint_node(
                &mut child_scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x,
                y,
                canvas,
            )?;
            let center = (
                f64::from(x + bounds.size.width * 0.5),
                f64::from(y + bounds.size.height * 0.5),
            );
            let transform = Affine::translate(center)
                * Affine::scale(f64::from(sampled_factor))
                * Affine::translate((-center.0, -center.1));
            // Keep the presentation transform available to recording paths so
            // headless reports can distinguish layout slots from visual bounds.
            let previous_transform = self.paint_transform;
            self.paint_transform = previous_transform * transform;
            let painted = self.paint_node(
                &mut child_scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x,
                y,
                canvas,
            );
            self.paint_transform = previous_transform;
            painted?;
            scene.append(&child_scene, Some(transform));
            return Ok(());
        }
        if let ViewKind::CardStyled {
            hover_scale: Some(hover_scale),
            ..
        } = &node.kind
        {
            let layout_node = *self
                .layout_nodes
                .get(&node.id)
                .ok_or_else(|| "missing computed layout node for hover-scaled Card".to_owned())?;
            let bounds = layout.layout(layout_node)?;
            let x = parent_x + bounds.location.x;
            let y = parent_y + bounds.location.y;
            let progress = self.sample_card_hover(&node.identity);
            let sampled_scale = 1.0 + (*hover_scale - 1.0) * progress;

            // Keep the card's layout and pointer bounds stable; only the painted
            // subtree follows the hover tween, matching the standalone Scale API.
            let mut card_scene = Scene::new();
            self.paint_node_uncached(
                &mut card_scene,
                layout,
                node,
                states,
                theme,
                assets,
                state_context,
                parent_x,
                parent_y,
                canvas,
            )?;
            let center = (
                f64::from(x + bounds.size.width * 0.5),
                f64::from(y + bounds.size.height * 0.5),
            );
            let transform = Affine::translate(center)
                * Affine::scale(f64::from(sampled_scale))
                * Affine::translate((-center.0, -center.1));
            scene.append(&card_scene, Some(transform));
            return Ok(());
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
                canvas,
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
                    // Cached scenes contain absolute paint coordinates. A
                    // resize can move a centered child without changing its
                    // parent origin or size, so its local layout position is
                    // part of the cache identity too (notably for SVG leaves).
                    && entry.layout_location
                        == (bounds.location.x.to_bits(), bounds.location.y.to_bits())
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
            canvas,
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
                layout_location: (bounds.location.x.to_bits(), bounds.location.y.to_bits()),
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
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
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
            // Axis-aligned painted bounds: transform the layout corners with
            // the current presentation transform, then take the bounding box.
            let corners = [
                (f64::from(x), f64::from(y)),
                (f64::from(x + bounds.size.width), f64::from(y)),
                (f64::from(x), f64::from(y + bounds.size.height)),
                (
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                ),
            ];
            let transformed = corners.map(|(corner_x, corner_y)| {
                let mapped = self.paint_transform * vello::kurbo::Point::new(corner_x, corner_y);
                (mapped.x as f32, mapped.y as f32)
            });
            let paint_left = transformed
                .iter()
                .map(|point| point.0)
                .fold(f32::INFINITY, f32::min);
            let paint_top = transformed
                .iter()
                .map(|point| point.1)
                .fold(f32::INFINITY, f32::min);
            let paint_right = transformed
                .iter()
                .map(|point| point.0)
                .fold(f32::NEG_INFINITY, f32::max);
            let paint_bottom = transformed
                .iter()
                .map(|point| point.1)
                .fold(f32::NEG_INFINITY, f32::max);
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
                paint_x: paint_left,
                paint_y: paint_top,
                paint_width: paint_right - paint_left,
                paint_height: paint_bottom - paint_top,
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
                    let index = self.canvas_bounds.len();
                    self.canvas_by_id.insert(canvas_id.clone(), index);
                    self.canvas_bounds.push((canvas_id.clone(), canvas_bounds));
                    let clip_rect = Rect::new(
                        f64::from(clip_x),
                        f64::from(clip_y),
                        f64::from(clip_x + clip_width),
                        f64::from(clip_y + clip_height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    let dirty = canvas.scene_dirty(canvas_id);
                    let cache_hit = !dirty
                        && self
                            .canvas_scene_cache
                            .get(canvas_id)
                            .is_some_and(|(cached_bounds, _)| cached_bounds == &canvas_bounds);
                    if cache_hit {
                        let (_, cached_scene) = &self.canvas_scene_cache[canvas_id];
                        scene.append(cached_scene, None);
                        self.canvas_scenes_reused += 1;
                    } else {
                        let mut slot_scene = vello::Scene::new();
                        canvas.draw(canvas_id, &mut slot_scene, canvas_bounds);
                        if self.canvas_scene_cache.len() >= MAX_CACHED_CANVAS_SCENES
                            && !self.canvas_scene_cache.contains_key(canvas_id)
                        {
                            // Bound the cache; drop one arbitrary stale entry.
                            if let Some(stale) = self.canvas_scene_cache.keys().next().cloned() {
                                self.canvas_scene_cache.remove(&stale);
                            }
                        }
                        self.canvas_scene_cache
                            .insert(canvas_id.clone(), (canvas_bounds, slot_scene.clone()));
                        scene.append(&slot_scene, None);
                    }
                    scene.pop_layer();
                }
            }
            ViewKind::Overlay { dismiss_action_id } => {
                let [base, foreground] = node.children.as_slice() else {
                    return Err("overlay requires exactly a base and foreground child".to_owned());
                };
                if dismiss_action_id.is_some() {
                    self.painted_modal_paths.push(node.identity.clone());
                    if !self
                        .modal_focus_returns
                        .iter()
                        .any(|(identity, _)| identity == &node.identity)
                    {
                        let focused_target = self
                            .focused_text_field
                            .as_ref()
                            .map(|identity| (identity, 0_u8))
                            .or_else(|| self.focused_button.as_ref().map(|identity| (identity, 1)))
                            .or_else(|| self.focused_slider.as_ref().map(|identity| (identity, 2)))
                            .or_else(|| {
                                self.focused_split_pane
                                    .as_ref()
                                    .map(|identity| (identity, 3))
                            })
                            .or_else(|| {
                                self.focused_drag_source
                                    .as_ref()
                                    .map(|identity| (identity, 4))
                            })
                            .map(|(identity, kind)| crate::widgets::ModalFocusTarget {
                                identity: identity.clone(),
                                is_text_field: kind == 0,
                                is_slider: kind == 2,
                                is_split_pane: kind == 3,
                                is_drag_source: kind == 4,
                                is_timeline: false,
                            });
                        self.modal_focus_returns
                            .push((node.identity.clone(), focused_target));
                    }
                }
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
                    canvas,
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
                    // Keep the modal scrim at the documented 55% dim level so
                    // foreground contrast stays consistent across dialogs.
                    Color::from_rgba8(0, 0, 0, 140),
                    None,
                    &scrim,
                );
                // A modal layer replaces the base layer's hit targets and tab
                // order, so clicks and keyboard navigation cannot pass behind it.
                if !self.preserve_interaction_metadata {
                    self.canvas_bounds.clear();
                    self.canvas_by_id.clear();
                    self.canvas_hit_index.invalidate();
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
                        // The centered foreground wraps the dialog in an auto
                        // scroll region so long content stays scrollable; the
                        // dismiss target must be the dialog itself, not the
                        // full-width scroll row.
                        let mut content = foreground.children.first().ok_or_else(|| {
                            "overlay foreground is missing its centered content".to_owned()
                        })?;
                        // Walk past the scroll region and the centering grow
                        // spacers to the dialog itself.
                        loop {
                            let next = match &content.kind {
                                crate::view::ViewKind::ScrollView { .. }
                                | crate::view::ViewKind::HorizontalScrollView { .. } => content
                                    .children
                                    .iter()
                                    .find(|child| {
                                        !matches!(
                                            child.kind,
                                            crate::view::ViewKind::Grow { .. }
                                                | crate::view::ViewKind::Spacer
                                        )
                                    })
                                    .or_else(|| content.children.first()),
                                crate::view::ViewKind::Grow { .. }
                                | crate::view::ViewKind::Aligned { .. } => {
                                    content.children.iter().find(|child| {
                                        !matches!(child.kind, crate::view::ViewKind::Spacer)
                                    })
                                }
                                _ => None,
                            };
                            let Some(next) = next else {
                                break;
                            };
                            content = next;
                        }
                        let content_node =
                            *self.layout_nodes.get(&content.id).ok_or_else(|| {
                                format!("missing overlay content layout node for {:?}", content.id)
                            })?;
                        let content_bounds = layout.layout(content_node)?;
                        // Layout locations are parent-relative; the descent
                        // above crosses nested wrappers, so accumulate the
                        // ancestor offsets to reach absolute dialog bounds.
                        fn descend_offset(
                            renderer: &mut WidgetRenderer,
                            node: &crate::view::ViewNode,
                            layout: &crate::layout::LayoutTree,
                            target: crate::view::ViewId,
                            offset: (f32, f32),
                        ) -> Option<(f32, f32)> {
                            let node_id = *renderer.layout_nodes.get(&node.id)?;
                            let bounds = layout.layout(node_id).ok()?;
                            let next = (offset.0 + bounds.location.x, offset.1 + bounds.location.y);
                            if node.id == target {
                                return Some(next);
                            }
                            for child in &node.children {
                                if let Some(found) =
                                    descend_offset(renderer, child, layout, target, next)
                                {
                                    return Some(found);
                                }
                            }
                            None
                        }
                        let (offset_x, offset_y) =
                            descend_offset(self, foreground, layout, content.id, (0.0, 0.0))
                                .ok_or_else(|| {
                                    "overlay content node is missing from the foreground tree"
                                        .to_owned()
                                })?;
                        self.overlay_dismiss_bounds.push(OverlayDismissBounds {
                            id: node.id,
                            identity: node.identity.clone(),
                            x,
                            y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                            content_x: x + offset_x,
                            content_y: y + offset_y,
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
                    canvas,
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
                        canvas,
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
                        canvas,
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
                        canvas,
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
                        is_timeline: false,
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
                        canvas,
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
            ViewKind::Material { spec } => {
                let child = node
                    .children
                    .first()
                    .ok_or_else(|| "material view is missing its child".to_owned())?;
                // Shadows and glow sit behind the child so its own surface
                // stays crisp; tint, mesh, and border highlights read on top.
                self.paint_material_backdrop(
                    scene,
                    spec,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                );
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
                        canvas,
                    )?;
                }
                self.paint_material_overlay(
                    scene,
                    spec,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                );
                let _ = child;
            }
            ViewKind::PointerLighting { enabled } => {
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
                        canvas,
                    )?;
                }
                if *enabled && let Some((pointer_x, pointer_y)) = self.pointer_position {
                    let px = pointer_x as f32;
                    let py = pointer_y as f32;
                    if px >= x
                        && py >= y
                        && px <= x + bounds.size.width
                        && py <= y + bounds.size.height
                    {
                        let radius =
                            (bounds.size.width.max(bounds.size.height) * 0.45).clamp(80.0, 260.0);
                        let gradient = vello::peniko::Gradient::new_radial((px, py), radius)
                            .with_stops([
                                (0.0, Color::from_rgba8(255, 244, 214, 92)),
                                (0.45, Color::from_rgba8(255, 240, 205, 34)),
                                (1.0, Color::from_rgba8(255, 240, 205, 0)),
                            ]);
                        let panel = RoundedRect::new(
                            f64::from(x),
                            f64::from(y),
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height),
                            theme.panel_radius.min(24.0),
                        );
                        scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &panel);
                    }
                }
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
            | ViewKind::Responsive { .. }
            | ViewKind::Center
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::Spacer
            | ViewKind::Frame { .. }
            | ViewKind::RelativeFrame { .. }
            | ViewKind::Grow { .. }
            | ViewKind::Aligned { .. }
            | ViewKind::MaxWidth { .. }
            | ViewKind::LayoutLimits { .. }
            | ViewKind::Padding { .. }
            | ViewKind::Opacity { .. }
            | ViewKind::Offset { .. }
            | ViewKind::Scale { .. }
            | ViewKind::HoverAction { .. }
            | ViewKind::SyncScroll { .. }
            | ViewKind::AdaptiveGrid { .. }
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
                                    is_timeline: false,
                                });
                            }
                        }
                        ViewKind::DropTarget {
                            action_id,
                            accepts,
                            preview,
                        } => {
                            self.drop_target_bounds.push(super::DropTargetBounds {
                                id: node.id,
                                identity: node.identity.clone(),
                                action_id: action_id.clone(),
                                accepts: accepts.clone(),
                                preview: *preview,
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
                        ViewKind::HoverAction {
                            enter_action_id,
                            exit_action_id,
                            exit_delay_ms,
                            hover_group_id,
                        } => {
                            self.hover_action_bounds.push(HoverActionBounds {
                                id: node.id,
                                identity: node.identity.clone(),
                                enter_action_id: enter_action_id.clone(),
                                exit_action_id: exit_action_id.clone(),
                                exit_delay_ms: *exit_delay_ms,
                                hover_group_id: hover_group_id.clone(),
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
                                identity: node.identity.clone(),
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
                if matches!(&node.kind, ViewKind::Card | ViewKind::CardStyled { .. }) {
                    self.card_bounds.push(CardBounds {
                        identity: node.identity.clone(),
                        hover_duration_ms: match &node.kind {
                            ViewKind::CardStyled {
                                hover_duration_ms, ..
                            } => hover_duration_ms.unwrap_or(140),
                            _ => 140,
                        },
                        hover_easing: match &node.kind {
                            ViewKind::CardStyled { hover_easing, .. } => {
                                hover_easing.unwrap_or(crate::view::Easing::EaseOut)
                            }
                            _ => crate::view::Easing::EaseOut,
                        },
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                    // Paint the hover cue between the surface and children so
                    // it cannot tint text, icons, or other card content.
                    let (
                        hover_color_override,
                        hover_border_color_override,
                        hover_strength,
                        background,
                        border_color,
                        radius,
                        border_enabled,
                        hover_elevation,
                    ) = match &node.kind {
                        ViewKind::CardStyled {
                            hover_color,
                            hover_border_color,
                            hover_elevation,
                            hover_strength,
                            background_color,
                            border_color,
                            radius,
                            border,
                            ..
                        } => (
                            card_hover_color(hover_color.as_deref()),
                            card_hover_color(hover_border_color.as_deref()),
                            hover_strength.unwrap_or(1.0).clamp(0.0, 1.0),
                            card_hover_color(background_color.as_deref()).unwrap_or(theme.surface),
                            card_hover_color(border_color.as_deref())
                                .unwrap_or(theme.surface_border),
                            radius.unwrap_or(theme.panel_radius as f32) as f64,
                            border.unwrap_or(true),
                            hover_elevation.unwrap_or(3.0).clamp(0.0, 64.0),
                        ),
                        _ => (
                            None,
                            None,
                            1.0,
                            theme.surface,
                            theme.surface_border,
                            theme.panel_radius,
                            true,
                            3.0,
                        ),
                    };
                    // Apply one multiplier to all three hover cues so a softer
                    // setting does not leave a disproportionately strong rim.
                    let hover_alpha = self.sample_card_hover(&node.identity) * hover_strength;
                    // Cards are layout containers, not tab stops. Reflect focus
                    // from an interactive descendant on the containing surface.
                    let focused_within = [
                        self.focused_text_field.as_ref(),
                        self.focused_button.as_ref(),
                        self.focused_slider.as_ref(),
                        self.focused_split_pane.as_ref(),
                        self.focused_drag_source.as_ref(),
                    ]
                    .into_iter()
                    .flatten()
                    .any(|focused| {
                        focused.segments.len() > node.identity.segments.len()
                            && focused.segments.starts_with(&node.identity.segments)
                    });
                    let feedback_alpha = if focused_within { 1.0 } else { hover_alpha };
                    // Surface overrides only the base paint; Card and Surface share layout and hover behavior.
                    let inset: f32 = if border_enabled { 1.0 } else { 0.0 };
                    let border_shape = RoundedRect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y + bounds.size.height),
                        radius + 1.0,
                    );
                    let card = RoundedRect::new(
                        f64::from(x + inset),
                        f64::from(y + inset),
                        f64::from(x + bounds.size.width - inset),
                        f64::from(y + bounds.size.height - inset),
                        (radius - f64::from(inset)).max(0.0),
                    );
                    if border_enabled {
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            border_color,
                            None,
                            &border_shape,
                        );
                    }
                    scene.fill(Fill::NonZero, Affine::IDENTITY, background, None, &card);
                    if feedback_alpha > 0.0 && hover_elevation > 0.0 {
                        // Keep the old 3px shadow as the omitted-value default;
                        // scale offset, opacity, and blur together for explicit elevations.
                        let shadow_offset = f64::from(hover_elevation * 0.5);
                        let shadow_alpha =
                            (36.0 * (hover_elevation / 3.0).min(2.0) * feedback_alpha).round()
                                as u8;
                        let shadow = Rect::new(
                            f64::from(x),
                            f64::from(y) + shadow_offset,
                            f64::from(x + bounds.size.width),
                            f64::from(y + bounds.size.height) + shadow_offset,
                        );
                        scene.draw_blurred_rounded_rect(
                            Affine::IDENTITY,
                            shadow,
                            Color::from_rgba8(0, 0, 0, shadow_alpha),
                            theme.panel_radius,
                            f64::from(hover_elevation),
                        );
                        let selection = if focused_within {
                            theme.focus_ring
                        } else {
                            hover_color_override.unwrap_or(theme.selection)
                        }
                        .to_rgba8();
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            Color::from_rgba8(
                                selection.r,
                                selection.g,
                                selection.b,
                                (f32::from(selection.a) * feedback_alpha * 0.35).round() as u8,
                            ),
                            None,
                            &card,
                        );
                        let outline = if focused_within {
                            theme.focus_ring
                        } else {
                            hover_border_color_override.unwrap_or(theme.accent)
                        }
                        .to_rgba8();
                        scene.stroke(
                            &vello::kurbo::Stroke::new(if focused_within { 2.0 } else { 1.25 }),
                            Affine::IDENTITY,
                            Color::from_rgba8(
                                outline.r,
                                outline.g,
                                outline.b,
                                (f32::from(outline.a)
                                    * if focused_within { 1.0 } else { 150.0 / 255.0 }
                                    * feedback_alpha)
                                    .round() as u8,
                            ),
                            None,
                            &border_shape,
                        );
                    }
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
                        canvas,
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
                if let ViewKind::DropTarget {
                    accepts, preview, ..
                } = &node.kind
                {
                    let target_bounds = super::DropTargetBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        action_id: String::new(),
                        accepts: accepts.clone(),
                        preview: *preview,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        scroll_identity: self.active_scroll_paths.last().cloned(),
                    };
                    let preview_rect = [x, y, bounds.size.width, bounds.size.height];
                    let pointer_position = self
                        .pending_pointer_drag
                        .as_ref()
                        .filter(|drag| {
                            drag.active
                                && drop_target_accepts_internal(accepts, &drag.payload)
                                && contains_drop_target(
                                    &target_bounds,
                                    drag.current_x,
                                    drag.current_y,
                                )
                        })
                        .map(|drag| {
                            super::drop_position_for_rect(
                                *preview,
                                preview_rect,
                                drag.current_x,
                                drag.current_y,
                            )
                        });
                    let file_position = self
                        .external_file_drag
                        .as_ref()
                        .filter(|drag| {
                            !drag.path.is_empty()
                                && drop_target_accepts_file(accepts, &drag.path)
                                && contains_drop_target(&target_bounds, drag.x, drag.y)
                        })
                        .map(|drag| {
                            super::drop_position_for_rect(*preview, preview_rect, drag.x, drag.y)
                        });
                    let position = self
                        .keyboard_drop_position(&node.identity)
                        .or(pointer_position)
                        .or(file_position);
                    if bounds.size.width >= 2.0
                        && bounds.size.height >= 2.0
                        && let Some(position) = position
                    {
                        paint_drop_preview(
                            scene,
                            target_bounds.preview,
                            position,
                            [x, y, bounds.size.width, bounds.size.height],
                            theme,
                        );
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
                markdown_font_size(spans, theme),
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
                let table_cell = self.table_cell_paths.contains(&node.identity)
                    && self
                        .active_scroll_paths
                        .iter()
                        .any(|path| self.table_virtual_list_paths.contains(path));
                if selectable && !self.preserve_interaction_metadata {
                    let editor = states
                        .state_for(&node.identity, TextEditorState::default())
                        .map_err(|error| error.to_string())?;
                    editor.update(|state| state.synchronize_controlled_value(text));
                    let editor_value = editor.get();
                    let (start, end) = selection_range(&editor_value, text);
                    if self.focused_text_field.as_ref() == Some(&node.identity) && start < end {
                        let left = self.measure_text(&text[..start], theme.body_font_size).0;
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
                        password: false,
                        allow_reveal: false,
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
                        is_timeline: false,
                    });
                }
                if table_cell && !self.preserve_interaction_metadata {
                    self.table_cell_bounds.push(TableCellBounds {
                        identity: node.identity.clone(),
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                    });
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                        is_timeline: false,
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
                        &[TextSpan {
                            text: text.clone(),
                            style,
                            role: None,
                            target: None,
                            letter_spacing: None,
                            font_family: None,
                            font_scale_per_mille: None,
                        }],
                        x + 1.0,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        font_size,
                        color,
                        Wrap::WordOrGlyph,
                        Scroll::default(),
                        None,
                        Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                            bounds.size.height * self.scale_factor,
                        ))),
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
                        if selectable || bounds.size.width <= font_size * 4.0 {
                            Wrap::None
                        } else {
                            Wrap::WordOrGlyph
                        },
                    );
                }
                if table_cell && self.focused_button.as_ref() == Some(&node.identity) {
                    paint_table_cell_focus_ring(
                        scene,
                        x,
                        y,
                        bounds.size.width,
                        bounds.size.height,
                        theme.focus_ring,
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
            ViewKind::DatePicker { date, action_id: _ } => {
                let Some((year, month, _day)) = crate::view::parse_iso_date(date) else {
                    return Err("date picker state must use a valid YYYY-MM-DD date".to_owned());
                };
                let displayed_state = states
                    .state_for(&node.identity, DisplayedMonth::new(year, month))
                    .map_err(|error| error.to_string())?;
                let displayed = displayed_state.get();
                let origin_x = x + 4.0;
                let header_y = y + 4.0;
                let header_height = 26.0;
                let grid_y = header_y + header_height + 2.0;
                let cell = 32.0;

                // Header: ◀ / month label / ▶
                let nav_color = theme.secondary_text;
                let prev_arrow = vello::kurbo::RoundedRect::new(
                    f64::from(origin_x),
                    f64::from(header_y),
                    f64::from(origin_x + 24.0),
                    f64::from(header_y + header_height),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &prev_arrow,
                );
                self.draw_text(
                    scene,
                    "◀",
                    origin_x + 7.0,
                    header_y + 5.0,
                    12.0,
                    header_height - 8.0,
                    theme.body_font_size * 0.85,
                    nav_color,
                    Wrap::None,
                );
                let next_arrow = vello::kurbo::RoundedRect::new(
                    f64::from(origin_x + 7.0 * cell - 24.0),
                    f64::from(header_y),
                    f64::from(origin_x + 7.0 * cell),
                    f64::from(header_y + header_height),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &next_arrow,
                );
                self.draw_text(
                    scene,
                    "▶",
                    origin_x + 7.0 * cell - 17.0,
                    header_y + 5.0,
                    12.0,
                    header_height - 8.0,
                    theme.body_font_size * 0.85,
                    nav_color,
                    Wrap::None,
                );
                let label = format!("{} {}", displayed.month_name(), displayed.year);
                let (label_width, label_height) =
                    self.measure_text(&label, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &label,
                    origin_x + (7.0 * cell - label_width) * 0.5,
                    header_y + (header_height - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );

                // Weekday header: Mon..Sun.
                for (index, name) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
                    let (text_width, text_height) =
                        self.measure_text(name, theme.caption_font_size);
                    let cell_x = origin_x + index as f32 * cell;
                    self.draw_text(
                        scene,
                        name,
                        cell_x + (cell - text_width) * 0.5,
                        grid_y + (22.0 - text_height) * 0.5,
                        text_width + 2.0,
                        text_height + 2.0,
                        theme.caption_font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                }

                // Day grid: leading blanks + 1..=days.
                let first_weekday = displayed.first_weekday_index();
                let days = crate::view::days_in_month(displayed.year, displayed.month);
                for day in 1..=days {
                    let slot = first_weekday + day - 1;
                    let column = slot % 7;
                    let week = slot / 7;
                    let cell_x = origin_x + column as f32 * cell;
                    let cell_y = grid_y + 22.0 + week as f32 * 30.0;
                    let is_selected =
                        date == &crate::view::iso_date(displayed.year, displayed.month, day);
                    let (cell_width, cell_height) =
                        self.measure_text(&day.to_string(), theme.body_font_size * 0.85);
                    let background = if is_selected {
                        Some(theme.accent)
                    } else {
                        None
                    };
                    if let Some(background) = background {
                        let highlight = RoundedRect::new(
                            f64::from(cell_x + 2.0),
                            f64::from(cell_y),
                            f64::from(cell_x + cell - 2.0),
                            f64::from(cell_y + 28.0),
                            4.0,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            background,
                            None,
                            &highlight,
                        );
                    }
                    let color = if is_selected {
                        theme.accent_text
                    } else {
                        theme.text
                    };
                    self.draw_text(
                        scene,
                        &day.to_string(),
                        cell_x + (cell - cell_width) * 0.5,
                        cell_y + (28.0 - cell_height) * 0.5,
                        cell_width + 2.0,
                        cell_height + 2.0,
                        theme.body_font_size * 0.85,
                        color,
                        Wrap::None,
                    );
                }

                if !self.preserve_interaction_metadata {
                    self.date_picker_bounds.push(DatePickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        displayed: displayed_state.clone(),
                        origin_x,
                        header_y,
                        header_height,
                        grid_y,
                        cell,
                        first_weekday,
                        days,
                        clips: self.active_clips.clone(),
                    });
                }
                if !self.preserve_interaction_metadata {
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                        is_timeline: false,
                    });
                }
            }
            ViewKind::Badge { text, tone } => {
                let font_size = self.theme.caption_font_size;
                let (text_width, text_height) = self.measure_text(text, font_size);
                let pill = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    f64::from(bounds.size.height * 0.5),
                );
                let (fill, text_color) = match tone {
                    BadgeTone::Neutral => (theme.secondary_button, theme.secondary_button_text),
                    BadgeTone::Primary => (theme.accent, theme.accent_text),
                    BadgeTone::Destructive => (theme.destructive_button, theme.destructive_text),
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &pill);
                self.draw_text(
                    scene,
                    text,
                    x + (bounds.size.width - text_width) * 0.5,
                    y + (bounds.size.height - text_height) * 0.5,
                    text_width + 2.0,
                    text_height + 2.0,
                    font_size,
                    text_color,
                    Wrap::None,
                );
            }
            ViewKind::Stepper {
                value,
                step,
                min,
                max,
                disabled,
                ..
            } => {
                let button_size = 28.0;
                let value_x = x + button_size + 6.0;
                let value_width = (bounds.size.width - 2.0 * button_size - 12.0).max(8.0);
                let row = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    theme.input_radius,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.input_background,
                    None,
                    &row,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.input_border,
                    None,
                    &row,
                );
                let minus = vello::kurbo::RoundedRect::new(
                    f64::from(x + 2.0),
                    f64::from(y + 2.0),
                    f64::from(x + button_size - 2.0),
                    f64::from(y + bounds.size.height - 2.0),
                    theme.control_radius,
                );
                let plus = vello::kurbo::RoundedRect::new(
                    f64::from(value_x + value_width + 6.0 + 2.0),
                    f64::from(y + 2.0),
                    f64::from(value_x + value_width + 6.0 + button_size - 2.0),
                    f64::from(y + bounds.size.height - 2.0),
                    theme.control_radius,
                );
                let (button_fill, glyph_color) = if *disabled {
                    (theme.disabled_button, theme.disabled_text)
                } else {
                    (theme.secondary_button, theme.secondary_button_text)
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, button_fill, None, &minus);
                scene.fill(Fill::NonZero, Affine::IDENTITY, button_fill, None, &plus);
                let (minus_width, minus_height) = self.measure_text("−", theme.body_font_size);
                self.draw_text(
                    scene,
                    "−",
                    x + (button_size - minus_width) * 0.5,
                    y + (bounds.size.height - minus_height) * 0.5,
                    minus_width + 2.0,
                    minus_height + 2.0,
                    theme.body_font_size,
                    glyph_color,
                    Wrap::None,
                );
                let (plus_width, plus_height) = self.measure_text("+", theme.body_font_size);
                let plus_center = value_x + value_width + 6.0 + button_size * 0.5;
                self.draw_text(
                    scene,
                    "+",
                    plus_center - plus_width * 0.5,
                    y + (bounds.size.height - plus_height) * 0.5,
                    plus_width + 2.0,
                    plus_height + 2.0,
                    theme.body_font_size,
                    glyph_color,
                    Wrap::None,
                );
                let formatted = if value.fract() == 0.0 {
                    format!("{}", *value as i64)
                } else {
                    format!("{value:.2}")
                };
                let (text_width, text_height) =
                    self.measure_text(&formatted, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &formatted,
                    value_x + (value_width - text_width) * 0.5,
                    y + (bounds.size.height - text_height) * 0.5,
                    text_width + 2.0,
                    text_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.stepper_bounds.push(StepperBounds {
                        id: node.id,
                        value: *value,
                        step: *step,
                        min: *min,
                        max: *max,
                        disabled: *disabled,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                }
                if !self.preserve_interaction_metadata {
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                        is_timeline: false,
                    });
                }
            }
            ViewKind::Pagination {
                page, total_pages, ..
            } => {
                let button_width = 32.0;
                let row = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    theme.control_radius,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &row);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &row,
                );
                let draw_nav = |renderer: &mut Self, scene: &mut Scene, glyph: &str, cx: f32| {
                    let (glyph_width, glyph_height) =
                        renderer.measure_text(glyph, theme.body_font_size);
                    renderer.draw_text(
                        scene,
                        glyph,
                        cx - glyph_width * 0.5,
                        y + (bounds.size.height - glyph_height) * 0.5,
                        glyph_width + 2.0,
                        glyph_height + 2.0,
                        theme.body_font_size,
                        theme.secondary_button_text,
                        Wrap::None,
                    );
                };
                draw_nav(self, scene, "◀", x + button_width * 0.5);
                draw_nav(self, scene, "▶", x + bounds.size.width - button_width * 0.5);
                let label = format!("{} / {}", page, total_pages);
                let (label_width, label_height) =
                    self.measure_text(&label, theme.body_font_size * 0.9);
                self.draw_text(
                    scene,
                    &label,
                    x + (bounds.size.width - label_width) * 0.5,
                    y + (bounds.size.height - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size * 0.9,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.pagination_bounds.push(PaginationBounds {
                        id: node.id,
                        page: *page,
                        total_pages: *total_pages,
                        x,
                        y,
                        width: bounds.size.width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                }
            }
            ViewKind::Accordion {
                header,
                expanded: initial_expanded,
                ..
            } => {
                let expanded = self
                    .accordion_expanded
                    .get(&node.identity)
                    .copied()
                    .unwrap_or(*initial_expanded);
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let header_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + 36.0),
                    theme.control_radius,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.surface,
                    None,
                    &header_rect,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &header_rect,
                );
                let chevron = if expanded { "⌄" } else { "›" };
                let (chevron_width, chevron_height) =
                    self.measure_text(chevron, theme.body_font_size);
                self.draw_text(
                    scene,
                    chevron,
                    x + 10.0,
                    y + (36.0 - chevron_height) * 0.5,
                    chevron_width + 2.0,
                    chevron_height + 2.0,
                    theme.body_font_size,
                    theme.secondary_text,
                    Wrap::None,
                );
                let (label_width, label_height) = self.measure_text(header, theme.body_font_size);
                self.draw_text(
                    scene,
                    header,
                    x + 34.0,
                    y + (36.0 - label_height) * 0.5,
                    label_width + 2.0,
                    label_height + 2.0,
                    theme.body_font_size,
                    theme.text,
                    Wrap::None,
                );
                if !self.preserve_interaction_metadata {
                    self.accordion_bounds.push(AccordionBounds {
                        identity: node.identity.clone(),
                        x,
                        y,
                        width: bounds.size.width,
                        header_height: 36.0,
                        hovered,
                        clips: self.active_clips.clone(),
                    });
                }
                if expanded {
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
                            y + 36.0,
                            canvas,
                        )?;
                    }
                }
            }
            ViewKind::ColorPicker {
                color,
                action_id: _,
            } => {
                let Some(rgb) = crate::view::hex_to_rgb(color) else {
                    return Err("color picker state must use #RRGGBB".to_owned());
                };
                let (hue, saturation, value_channel) = rgb_to_hsv(rgb);
                let area_x = x + 4.0;
                let area_y = y + 4.0;
                let area_width = (bounds.size.width - 8.0).max(1.0);
                let area_height = 148.0_f32.min(bounds.size.height - 24.0).max(1.0);
                let hue_y = area_y + area_height + 8.0;
                let hue_height = 12.0;
                let hue_width = (bounds.size.width - 8.0).max(1.0);

                // Saturation/value field: hue base, white overlay left-to-right,
                // black overlay top-to-bottom.
                let hue_color = hsv_to_rgb(hue, 1.0, 1.0);
                let base =
                    vello::peniko::Color::from_rgb8(hue_color[0], hue_color[1], hue_color[2]);
                let field = RoundedRect::new(
                    f64::from(area_x),
                    f64::from(area_y),
                    f64::from(area_x + area_width),
                    f64::from(area_y + area_height),
                    4.0,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, base, None, &field);
                let white = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(area_y)),
                    (f64::from(area_x + area_width), f64::from(area_y)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgba8(255, 255, 255, 255)),
                    (1.0, vello::peniko::Color::from_rgba8(255, 255, 255, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &white, None, &field);
                let black = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(area_y)),
                    (f64::from(area_x), f64::from(area_y + area_height)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgba8(0, 0, 0, 0)),
                    (1.0, vello::peniko::Color::from_rgba8(0, 0, 0, 255)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &black, None, &field);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &field,
                );
                // SV cursor.
                let cursor_x = area_x + saturation * area_width;
                let cursor_y = area_y + (1.0 - value_channel) * area_height;
                let cursor =
                    vello::kurbo::Circle::new((f64::from(cursor_x), f64::from(cursor_y)), 5.0);
                scene.stroke(
                    &vello::kurbo::Stroke::new(2.0),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(255, 255, 255, 235),
                    None,
                    &cursor,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(0, 0, 0, 160),
                    None,
                    &cursor,
                );
                // Hue rainbow bar.
                let hue_bar = RoundedRect::new(
                    f64::from(area_x),
                    f64::from(hue_y),
                    f64::from(area_x + hue_width),
                    f64::from(hue_y + hue_height),
                    4.0,
                );
                let rainbow = vello::peniko::Gradient::new_linear(
                    (f64::from(area_x), f64::from(hue_y)),
                    (f64::from(area_x + hue_width), f64::from(hue_y)),
                )
                .with_stops([
                    (0.0, vello::peniko::Color::from_rgb8(255, 0, 0)),
                    (1.0 / 6.0, vello::peniko::Color::from_rgb8(255, 255, 0)),
                    (2.0 / 6.0, vello::peniko::Color::from_rgb8(0, 255, 0)),
                    (3.0 / 6.0, vello::peniko::Color::from_rgb8(0, 255, 255)),
                    (4.0 / 6.0, vello::peniko::Color::from_rgb8(0, 0, 255)),
                    (5.0 / 6.0, vello::peniko::Color::from_rgb8(255, 0, 255)),
                    (1.0, vello::peniko::Color::from_rgb8(255, 0, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &rainbow, None, &hue_bar);
                let hue_x = area_x + (hue / 360.0) * hue_width;
                let hue_cursor = vello::kurbo::RoundedRect::new(
                    f64::from(hue_x - 2.5),
                    f64::from(hue_y - 2.0),
                    f64::from(hue_x + 2.5),
                    f64::from(hue_y + hue_height + 2.0),
                    2.0,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(2.0),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(255, 255, 255, 235),
                    None,
                    &hue_cursor,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    vello::peniko::Color::from_rgba8(0, 0, 0, 160),
                    None,
                    &hue_cursor,
                );
                if !self.preserve_interaction_metadata {
                    self.color_picker_bounds.push(ColorPickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        color: color.clone(),
                        area_x,
                        area_y,
                        area_width,
                        area_height,
                        hue_x: area_x,
                        hue_y,
                        hue_width,
                        clips: self.active_clips.clone(),
                    });
                }
                if !self.preserve_interaction_metadata {
                    self.focus_order.push(FocusTarget {
                        id: node.id,
                        identity: node.identity.clone(),
                        is_text_field: false,
                        is_slider: false,
                        is_split_pane: false,
                        is_drag_source: false,
                        is_timeline: false,
                    });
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
                            is_timeline: false,
                        });
                    }
                }
            }
            ViewKind::GradientPicker { angle, stops, .. } => {
                let width = bounds.size.width.max(220.0);
                let height = bounds
                    .size
                    .height
                    .max(crate::widgets::GRADIENT_PICKER_HEIGHT);
                let track_x = x + 12.0;
                let track_w = (width - 24.0).max(1.0);
                let track_h = 24.0_f32;
                let track_y = y + (height - track_h) / 2.0;
                // Paint the gradient as interpolated slices; Vello brush
                // gradients would work too, but slices also visualize stops.
                let slices = 64usize;
                let slice_w = track_w / slices as f32;
                for slice in 0..slices {
                    let t = (slice as f32 + 0.5) / slices as f32;
                    let color = gradient_color_at(stops, f64::from(t));
                    let rect = RoundedRect::new(
                        f64::from(track_x + slice_w * slice as f32),
                        f64::from(track_y),
                        f64::from(track_x + slice_w * (slice + 1) as f32 + 0.5),
                        f64::from(track_y + track_h),
                        0.0,
                    );
                    scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &rect);
                }
                let track_frame = RoundedRect::new(
                    f64::from(track_x),
                    f64::from(track_y),
                    f64::from(track_x + track_w),
                    f64::from(track_y + track_h),
                    6.0,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &track_frame,
                );
                for stop in stops {
                    let handle_x = track_x + track_w * (stop.position / 100.0);
                    let handle = RoundedRect::new(
                        f64::from(handle_x - 5.0),
                        f64::from(track_y - 5.0),
                        f64::from(handle_x + 5.0),
                        f64::from(track_y + track_h + 5.0),
                        4.0,
                    );
                    let rgb = crate::view::hex_to_rgb(&stop.color).unwrap_or([128, 128, 128]);
                    let (r, g, b) = (rgb[0], rgb[1], rgb[2]);
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(r, g, b, 255),
                        None,
                        &handle,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &handle,
                    );
                }
                let _ = angle;
                if !self.preserve_interaction_metadata {
                    self.gradient_picker_bounds.push(GradientPickerBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        angle: *angle,
                        stops: stops.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                }
            }
            ViewKind::CurveEditor { points, .. } => {
                let width = bounds.size.width.max(220.0);
                let height = bounds
                    .size
                    .height
                    .max(crate::widgets::CURVE_EDITOR_MIN_HEIGHT);
                let inset = 8.0_f32;
                let plot_x = x + inset;
                let plot_y = y + inset;
                let plot_w = (width - inset * 2.0).max(1.0);
                let plot_h = (height - inset * 2.0).max(1.0);
                let to_px = |point: &crate::view::CurvePoint| {
                    (
                        f64::from(plot_x + plot_w * point.x),
                        f64::from(plot_y + plot_h * (1.0 - point.y)),
                    )
                };
                // The plot area: border frame plus quarter grid lines.
                let frame = RoundedRect::new(
                    f64::from(plot_x),
                    f64::from(plot_y),
                    f64::from(plot_x + plot_w),
                    f64::from(plot_y + plot_h),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.input_background,
                    None,
                    &frame,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &frame,
                );
                for fraction in [0.25_f32, 0.5, 0.75] {
                    let gx = f64::from(plot_x + plot_w * fraction);
                    let gy = f64::from(plot_y + plot_h * fraction);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(0.5),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &vello::kurbo::Line::new(
                            (gx, f64::from(plot_y)),
                            (gx, f64::from(plot_y + plot_h)),
                        ),
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(0.5),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &vello::kurbo::Line::new(
                            (f64::from(plot_x), gy),
                            (f64::from(plot_x + plot_w), gy),
                        ),
                    );
                }
                // A Catmull-Rom spline through the points, emitted as cubic
                // beziers so the drawn curve is smooth without a tension knob.
                if points.len() >= 2 {
                    let mut path = vello::kurbo::BezPath::new();
                    let (x0, y0) = to_px(&points[0]);
                    path.move_to((x0, y0));
                    for window in points.windows(3) {
                        let (px, py) = to_px(&window[0]);
                        let (cx, cy) = to_px(&window[1]);
                        let (nx, ny) = to_px(&window[2]);
                        let c1 = (px + (nx - px) / 6.0, py + (ny - py) / 6.0);
                        let c2 = (cx - (nx - px) / 6.0, cy - (ny - py) / 6.0);
                        path.curve_to(c1, c2, (cx, cy));
                    }
                    let last = points.len() - 1;
                    let (px, py) = to_px(&points[last - 1]);
                    let (ex, ey) = to_px(&points[last]);
                    path.curve_to(
                        (px + (ex - px) / 6.0, py + (ey - py) / 6.0),
                        (ex - (ex - px) / 6.0, ey - (ey - py) / 6.0),
                        (ex, ey),
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(2.0),
                        Affine::IDENTITY,
                        theme.accent,
                        None,
                        &path,
                    );
                }
                for point in points {
                    let (px, py) = to_px(point);
                    let handle = vello::kurbo::Circle::new((px, py), 4.5);
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &handle);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.surface,
                        None,
                        &handle,
                    );
                }
                if !self.preserve_interaction_metadata {
                    self.curve_editor_bounds.push(CurveEditorBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        points: points.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                }
            }
            ViewKind::FontPicker { selected, .. } => {
                let width = bounds.size.width.max(220.0);
                let row_height = crate::widgets::FONT_PICKER_ROW_HEIGHT;
                if self.font_picker_cache.is_none() {
                    self.font_picker_cache =
                        Some(crate::widgets::font_picker_families(&self.font_system));
                }
                let families = self.font_picker_cache.clone().unwrap_or_default();
                let font_size = theme.body_font_size;
                let (_, name_height) = self.measure_text("Ag", font_size);
                for (row, family) in families.iter().enumerate() {
                    let row_y = y + row_height * row as f32;
                    if row_y + row_height > y + bounds.size.height {
                        break;
                    }
                    let selected_row = family == selected;
                    if selected_row {
                        let highlight = RoundedRect::new(
                            f64::from(x + 2.0),
                            f64::from(row_y + 2.0),
                            f64::from(x + width - 2.0),
                            f64::from(row_y + row_height - 2.0),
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
                    let (_, family_height) = self.measure_text(family, font_size);
                    self.draw_text(
                        scene,
                        family,
                        x + 12.0,
                        row_y + (row_height - family_height) / 2.0,
                        (width * 0.45).max(1.0),
                        family_height + 2.0,
                        font_size,
                        if selected_row {
                            theme.text
                        } else {
                            theme.secondary_text
                        },
                        Wrap::None,
                    );
                    // The preview is drawn with the row's own family through
                    // the styled-text pipeline's per-span family support.
                    let preview = "AaBb あ漢 123";
                    let preview_spans = [TextSpan {
                        text: preview.to_owned(),
                        style: TextSpanStyle::Plain,
                        role: None,
                        target: None,
                        letter_spacing: None,
                        font_family: Some(family.clone()),
                        font_scale_per_mille: None,
                    }];
                    let preview_x = x + (width * 0.5).floor();
                    let preview_width = (x + width - preview_x - 12.0).max(1.0);
                    let preview_y = row_y + 4.0;
                    let preview_height = row_height - 8.0;
                    let clipped = row_y + row_height <= y + bounds.size.height;
                    if clipped {
                        self.draw_styled_text_with_scroll(
                            scene,
                            &preview_spans,
                            preview_x,
                            preview_y,
                            preview_width,
                            preview_height,
                            font_size,
                            theme.text,
                            Wrap::None,
                            Scroll::default(),
                            Some(theme),
                            Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                                preview_height * self.scale_factor,
                            ))),
                        );
                    }
                    let _ = name_height;
                    if !self.preserve_interaction_metadata {
                        // Register rows lazily: the bounds push below carries
                        // the full family list, not per-row rectangles.
                    }
                }
                if !self.preserve_interaction_metadata {
                    self.font_picker_bounds.push(FontPickerBounds {
                        id: node.id,
                        selected: selected.clone(),
                        families,
                        x,
                        y,
                        width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                    });
                }
            }
            ViewKind::Diff { rows, mode } => {
                let width = bounds.size.width.max(320.0);
                let row_height = compact_control_height(self.theme.body_font_size);
                let font_size = (self.theme.body_font_size * 0.9).max(10.0);
                let gutter = 36.0_f32;
                let split = *mode == crate::view::DiffMode::Split;
                let panel = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + bounds.size.height),
                    6.0,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &panel);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &panel,
                );
                let added = Color::from_rgba8(48, 209, 88, 42);
                let removed = Color::from_rgba8(255, 105, 97, 42);
                let added_word = Color::from_rgba8(48, 209, 88, 96);
                let removed_word = Color::from_rgba8(255, 105, 97, 96);

                /// A resolved line ready to paint, borrowed from the tree.
                #[derive(Clone)]
                struct DiffCell<'a> {
                    kind: u8,
                    number: u32,
                    text: std::borrow::Cow<'a, str>,
                    highlights: &'a [(u32, u32)],
                }
                impl<'a> DiffCell<'a> {
                    fn equal(number: u32, text: &'a str) -> Self {
                        Self {
                            kind: 0,
                            number,
                            text: std::borrow::Cow::Borrowed(text),
                            highlights: &[],
                        }
                    }
                    fn changed(kind: u8, number: u32, line: &'a crate::view::DiffLine) -> Self {
                        Self {
                            kind,
                            number,
                            text: std::borrow::Cow::Borrowed(&line.text),
                            highlights: &line.highlights,
                        }
                    }
                }

                // Pair adjacent delete/insert runs positionally so split
                // columns stay aligned and unified rows read as -/+ blocks.
                let mut split_rows: Vec<(Option<DiffCell>, Option<DiffCell>)> =
                    Vec::with_capacity(rows.len());
                let mut unified_rows: Vec<DiffCell> = Vec::new();
                let mut index = 0;
                while index < rows.len() {
                    match &rows[index] {
                        crate::view::DiffRow::Equal {
                            old_number,
                            new_number,
                            text,
                        } => {
                            split_rows.push((
                                Some(DiffCell::equal(*old_number, text)),
                                Some(DiffCell::equal(*new_number, text)),
                            ));
                            unified_rows.push(DiffCell::equal(*old_number, text));
                            index += 1;
                        }
                        crate::view::DiffRow::Delete { .. } => {
                            let mut deletes = Vec::new();
                            while index < rows.len()
                                && matches!(rows[index], crate::view::DiffRow::Delete { .. })
                            {
                                deletes.push(index);
                                index += 1;
                            }
                            let mut inserts = Vec::new();
                            while index < rows.len()
                                && matches!(rows[index], crate::view::DiffRow::Insert { .. })
                            {
                                inserts.push(index);
                                index += 1;
                            }
                            for row in 0..deletes.len().max(inserts.len()) {
                                let old_cell = deletes.get(row).and_then(|i| match &rows[*i] {
                                    crate::view::DiffRow::Delete { old_number, line } => {
                                        Some(DiffCell::changed(1, *old_number, line))
                                    }
                                    _ => None,
                                });
                                let new_cell = inserts.get(row).and_then(|i| match &rows[*i] {
                                    crate::view::DiffRow::Insert { new_number, line } => {
                                        Some(DiffCell::changed(2, *new_number, line))
                                    }
                                    _ => None,
                                });
                                split_rows.push((old_cell, new_cell));
                            }
                            for i in deletes {
                                if let crate::view::DiffRow::Delete { old_number, line } = &rows[i]
                                {
                                    unified_rows.push(DiffCell::changed(1, *old_number, line));
                                }
                            }
                            for i in inserts {
                                if let crate::view::DiffRow::Insert { new_number, line } = &rows[i]
                                {
                                    unified_rows.push(DiffCell::changed(2, *new_number, line));
                                }
                            }
                        }
                        crate::view::DiffRow::Insert { .. } => {
                            while index < rows.len()
                                && matches!(rows[index], crate::view::DiffRow::Insert { .. })
                            {
                                if let crate::view::DiffRow::Insert { new_number, line } =
                                    &rows[index]
                                {
                                    split_rows.push((
                                        None,
                                        Some(DiffCell::changed(2, *new_number, line)),
                                    ));
                                    unified_rows.push(DiffCell::changed(2, *new_number, line));
                                }
                                index += 1;
                            }
                        }
                    }
                }

                let column_width = if split {
                    ((width - 8.0) / 2.0).floor()
                } else {
                    width - 8.0
                };
                let draw_cell = |scene: &mut Scene,
                                 renderer: &mut WidgetRenderer,
                                 theme: &Theme,
                                 cell: &Option<DiffCell>,
                                 cell_x: f32,
                                 row_y: f32| {
                    let Some(cell) = cell else {
                        return;
                    };
                    let (tint, word_tint): (Option<Color>, Option<Color>) = match cell.kind {
                        1 => (Some(removed), Some(removed_word)),
                        2 => (Some(added), Some(added_word)),
                        _ => (None, None),
                    };
                    if let Some(tint) = tint {
                        let strip = RoundedRect::new(
                            f64::from(cell_x),
                            f64::from(row_y),
                            f64::from(cell_x + column_width),
                            f64::from(row_y + row_height),
                            0.0,
                        );
                        scene.fill(Fill::NonZero, Affine::IDENTITY, tint, None, &strip);
                    }
                    let number_text = cell.number.to_string();
                    let (_, number_h) = renderer.measure_text(&number_text, font_size);
                    renderer.draw_text(
                        scene,
                        &number_text,
                        cell_x + 4.0,
                        row_y + (row_height - number_h) / 2.0,
                        (gutter - 8.0).max(1.0),
                        number_h + 2.0,
                        font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                    let marker = match cell.kind {
                        1 => "-",
                        2 => "+",
                        _ => "",
                    };
                    let marker_width = if marker.is_empty() { 0.0 } else { 12.0 };
                    if !marker.is_empty() {
                        renderer.draw_text(
                            scene,
                            marker,
                            cell_x + gutter,
                            row_y + (row_height - number_h) / 2.0,
                            12.0,
                            number_h + 2.0,
                            font_size,
                            theme.secondary_text,
                            Wrap::None,
                        );
                    }
                    let text_x = cell_x + gutter + marker_width;
                    let available = (column_width - (text_x - cell_x) - 4.0).max(1.0);
                    if cell.highlights.is_empty() {
                        let (_, line_h) = renderer.measure_text(&cell.text, font_size);
                        renderer.draw_text(
                            scene,
                            &cell.text,
                            text_x,
                            row_y + (row_height - line_h) / 2.0,
                            available,
                            line_h + 2.0,
                            font_size,
                            theme.text,
                            Wrap::None,
                        );
                    } else {
                        // Draw changed words over tinted rects, equal runs in
                        // the secondary color, without re-running the diff.
                        let text = &cell.text;
                        let mut cursor = 0usize;
                        let mut pen_x = text_x;
                        let mut segments: Vec<(usize, usize, bool)> = Vec::new();
                        for &(start, len) in cell.highlights {
                            if start as usize > cursor {
                                segments.push((cursor, start as usize - cursor, false));
                            }
                            segments.push((start as usize, len as usize, true));
                            cursor = start as usize + len as usize;
                        }
                        if cursor < text.len() {
                            segments.push((cursor, text.len() - cursor, false));
                        }
                        for (start, len, highlighted) in segments {
                            let Some(piece) = text.get(start..start + len) else {
                                continue;
                            };
                            let (piece_w, piece_h) = renderer.measure_text(piece, font_size);
                            if let Some(word_tint) = highlighted.then_some(word_tint).flatten() {
                                let word_rect = RoundedRect::new(
                                    f64::from(pen_x),
                                    f64::from(row_y + 1.0),
                                    f64::from(pen_x + piece_w),
                                    f64::from(row_y + row_height - 1.0),
                                    2.0,
                                );
                                scene.fill(
                                    Fill::NonZero,
                                    Affine::IDENTITY,
                                    word_tint,
                                    None,
                                    &word_rect,
                                );
                            }
                            renderer.draw_text(
                                scene,
                                piece,
                                pen_x,
                                row_y + (row_height - piece_h) / 2.0,
                                (piece_w + 2.0).max(1.0),
                                piece_h + 2.0,
                                font_size,
                                if highlighted {
                                    theme.text
                                } else {
                                    theme.secondary_text
                                },
                                Wrap::None,
                            );
                            pen_x += piece_w;
                            if pen_x > text_x + available {
                                break;
                            }
                        }
                    }
                };
                if split {
                    for (row_index, (old_cell, new_cell)) in split_rows.iter().enumerate() {
                        let row_y = y + 4.0 + row_height * row_index as f32;
                        if row_y + row_height > y + bounds.size.height {
                            break;
                        }
                        draw_cell(scene, self, theme, old_cell, x + 4.0, row_y);
                        draw_cell(scene, self, theme, new_cell, x + 4.0 + column_width, row_y);
                    }
                } else {
                    for (row_index, cell) in unified_rows.iter().enumerate() {
                        let row_y = y + 4.0 + row_height * row_index as f32;
                        if row_y + row_height > y + bounds.size.height {
                            break;
                        }
                        draw_cell(scene, self, theme, &Some(cell.clone()), x + 4.0, row_y);
                    }
                }
            }
            ViewKind::Timeline {
                playhead,
                duration,
                zoom: declared_zoom,
                offset: declared_offset,
                height: declared_height,
                ruler_height,
                header_indent,
                axis,
                markers,
                loop_region,
                selection,
                disabled,
                ..
            } => {
                let width = bounds.size.width.max(120.0);
                let total_height = (*declared_height as f32).min(bounds.size.height.max(32.0));
                let ruler_h = (*ruler_height as f32).min(total_height);
                let indent_f = (*header_indent as f32).min(width.max(0.0));
                let timeline_w = (width - indent_f).max(0.0);
                let navigation = self.timeline_navigation(
                    states,
                    &node.identity,
                    *duration,
                    timeline_w,
                    *declared_zoom,
                    *declared_offset,
                );
                let zoom = navigation.zoom;
                let offset = navigation.offset;
                let time_to_x = |time: f64| -> f32 {
                    x + indent_f + ((time - offset) * f64::from(zoom)) as f32
                };
                let track_top = y + ruler_h;

                // Ruler background and baseline.
                let ruler_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(track_top),
                    0.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button,
                    None,
                    &ruler_rect,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &vello::kurbo::Line::new(
                        (f64::from(x), f64::from(track_top)),
                        (f64::from(x + width), f64::from(track_top)),
                    ),
                );

                // Header indent divider line (if indented)
                if indent_f > 0.0 {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.0),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &vello::kurbo::Line::new(
                            (f64::from(x + indent_f), f64::from(y)),
                            (f64::from(x + indent_f), f64::from(y + total_height)),
                        ),
                    );
                }

                // Ruler tick spacing and labels.
                let label_font = self.theme.caption_font_size;
                let (label_width, min_major_px) = self.timeline_ruler_metrics();

                match axis {
                    crate::view::TimelineTimeAxis::Beats {
                        bpm,
                        numerator,
                        denominator,
                    } => {
                        let sec_per_beat = 60.0 / bpm.max(1.0);
                        let beats_per_measure = *numerator as f64;
                        let sec_per_measure =
                            sec_per_beat * beats_per_measure * (4.0 / *denominator as f64);
                        let px_per_measure = sec_per_measure * f64::from(zoom);

                        // Adaptive measure subdivision: whole measures if enough room, or N measures
                        let measures_step = if px_per_measure >= min_major_px {
                            1.0
                        } else {
                            (min_major_px / px_per_measure.max(1.0)).ceil()
                        };
                        let major_step_sec = sec_per_measure * measures_step;
                        let beat_step_sec = if px_per_measure >= min_major_px * 2.0 {
                            sec_per_beat
                        } else {
                            major_step_sec
                        };

                        let mut tick_time = (offset / beat_step_sec).floor() * beat_step_sec;
                        while tick_time <= offset + f64::from(timeline_w) / f64::from(zoom) {
                            if tick_time >= 0.0 && tick_time <= *duration {
                                let tick_x = time_to_x(tick_time);
                                if tick_x >= x + indent_f {
                                    let measure_num = (tick_time / sec_per_measure).round();
                                    let is_major =
                                        (tick_time - measure_num * sec_per_measure).abs() < 1e-6
                                            && (measure_num % measures_step).abs() < 1e-6;
                                    let tick_top =
                                        if is_major { y + 4.0 } else { y + ruler_h - 6.0 };
                                    scene.stroke(
                                        &vello::kurbo::Stroke::new(1.0),
                                        Affine::IDENTITY,
                                        if is_major {
                                            theme.secondary_text
                                        } else {
                                            theme.surface_border
                                        },
                                        None,
                                        &vello::kurbo::Line::new(
                                            (f64::from(tick_x), f64::from(tick_top)),
                                            (f64::from(tick_x), f64::from(track_top)),
                                        ),
                                    );
                                    if is_major {
                                        let label = format!("{}", measure_num as i64 + 1);
                                        self.draw_text(
                                            scene,
                                            &label,
                                            tick_x + 3.0,
                                            y + 2.0,
                                            label_width + 8.0,
                                            ruler_h - 10.0,
                                            label_font,
                                            theme.secondary_text,
                                            Wrap::None,
                                        );
                                    }
                                }
                            }
                            tick_time += beat_step_sec;
                        }
                    }
                    crate::view::TimelineTimeAxis::BeatsDomain {
                        numerator,
                        denominator,
                    } => {
                        // Pure beat space: ticks land on exact beat fractions
                        // regardless of tempo, so the ruler stays aligned with
                        // a host canvas that grids in musical position.
                        let beats_per_measure =
                            f64::from(*numerator) * (4.0 / f64::from(*denominator));
                        let (major_step, minor_step) = timeline_beat_domain_steps(
                            zoom,
                            min_major_px,
                            *numerator,
                            *denominator,
                        );
                        let mut tick_beat = (offset / minor_step).floor() * minor_step;
                        let visible_end = offset + f64::from(timeline_w) / f64::from(zoom);
                        while tick_beat <= visible_end {
                            if tick_beat >= 0.0 && tick_beat <= *duration {
                                let tick_x = time_to_x(tick_beat);
                                if tick_x >= x + indent_f {
                                    let major_index = (tick_beat / major_step).round();
                                    let is_major =
                                        (tick_beat - major_index * major_step).abs() < 1e-6;
                                    let tick_top =
                                        if is_major { y + 4.0 } else { y + ruler_h - 6.0 };
                                    scene.stroke(
                                        &vello::kurbo::Stroke::new(1.0),
                                        Affine::IDENTITY,
                                        if is_major {
                                            theme.secondary_text
                                        } else {
                                            theme.surface_border
                                        },
                                        None,
                                        &vello::kurbo::Line::new(
                                            (f64::from(tick_x), f64::from(tick_top)),
                                            (f64::from(tick_x), f64::from(track_top)),
                                        ),
                                    );
                                    if is_major {
                                        let measure_num = (tick_beat / beats_per_measure).round();
                                        let label = format!("{}", measure_num as i64 + 1);
                                        self.draw_text(
                                            scene,
                                            &label,
                                            tick_x + 3.0,
                                            y + 2.0,
                                            label_width + 8.0,
                                            ruler_h - 10.0,
                                            label_font,
                                            theme.secondary_text,
                                            Wrap::None,
                                        );
                                    }
                                }
                            }
                            tick_beat += minor_step;
                        }
                    }
                    crate::view::TimelineTimeAxis::Seconds => {
                        let step = timeline_major_tick_step(zoom, min_major_px);
                        let minor_step = step / 5.0;
                        let mut tick_time = (offset / minor_step).floor() * minor_step;
                        while tick_time <= offset + f64::from(timeline_w) / f64::from(zoom) {
                            if tick_time >= 0.0 && tick_time <= *duration {
                                let tick_x = time_to_x(tick_time);
                                if tick_x >= x + indent_f {
                                    let is_major = (tick_time / step - (tick_time / step).round())
                                        .abs()
                                        < 1e-9
                                        && (tick_time / step).round() * step == tick_time;
                                    let tick_top =
                                        if is_major { y + 4.0 } else { y + ruler_h - 6.0 };
                                    scene.stroke(
                                        &vello::kurbo::Stroke::new(1.0),
                                        Affine::IDENTITY,
                                        theme.surface_border,
                                        None,
                                        &vello::kurbo::Line::new(
                                            (f64::from(tick_x), f64::from(tick_top)),
                                            (f64::from(tick_x), f64::from(track_top)),
                                        ),
                                    );
                                    if is_major {
                                        let label = format_tick_label(tick_time);
                                        self.draw_text(
                                            scene,
                                            &label,
                                            tick_x + 3.0,
                                            y + 2.0,
                                            label_width + 8.0,
                                            ruler_h - 10.0,
                                            label_font,
                                            theme.secondary_text,
                                            Wrap::None,
                                        );
                                    }
                                }
                            }
                            tick_time += minor_step;
                        }
                    }
                }

                // Track background.
                let track_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(track_top),
                    f64::from(x + width),
                    f64::from(y + total_height),
                    0.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.background,
                    None,
                    &track_rect,
                );

                // Loop and selection bands span the full track height.
                for (start, end, color) in [
                    loop_region.map(|(start, end)| (start, end, theme.accent)),
                    selection.map(|(start, end)| (start, end, theme.focus_ring)),
                ]
                .into_iter()
                .flatten()
                {
                    let band_x = time_to_x(start);
                    let band_right = time_to_x(end);
                    let visible_left = band_x.max(x);
                    let visible_right = band_right.min(x + width);
                    if visible_right > visible_left {
                        let band = RoundedRect::new(
                            f64::from(visible_left),
                            f64::from(track_top),
                            f64::from(visible_right),
                            f64::from(y + total_height),
                            0.0,
                        );
                        scene.fill(
                            vello::peniko::Fill::EvenOdd,
                            Affine::IDENTITY,
                            color.multiply_alpha(0.25),
                            None,
                            &band,
                        );
                    }
                }

                // Markers: a full-height line plus a flag label in the ruler.
                for marker in markers {
                    let marker_x = time_to_x(marker.time);
                    if marker_x < x - 2.0 || marker_x > x + width + 2.0 {
                        continue;
                    }
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.accent,
                        None,
                        &vello::kurbo::Line::new(
                            (f64::from(marker_x), f64::from(y)),
                            (f64::from(marker_x), f64::from(y + total_height)),
                        ),
                    );
                    let (label_width, label_height) = self.measure_text(&marker.label, label_font);
                    if f64::from(label_width + 8.0) < min_major_px {
                        let flag = RoundedRect::new(
                            f64::from(marker_x + 2.0),
                            f64::from(y + 2.0),
                            f64::from(marker_x + 6.0 + label_width),
                            f64::from(y + 4.0 + label_height),
                            2.0,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.accent.multiply_alpha(0.85),
                            None,
                            &flag,
                        );
                        self.draw_text(
                            scene,
                            &marker.label,
                            marker_x + 4.0,
                            y + 3.0,
                            label_width + 4.0,
                            label_height + 2.0,
                            label_font,
                            theme.background,
                            Wrap::None,
                        );
                    }
                }

                // Playhead: a full-height line with a triangular ruler head.
                let focused = self.focused_timeline.as_ref() == Some(&node.identity);
                if focused {
                    let focus = RoundedRect::new(
                        f64::from(x + 1.0),
                        f64::from(y + 1.0),
                        f64::from(x + width - 1.0),
                        f64::from(y + total_height - 1.0),
                        4.0,
                    );
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &focus,
                    );
                }
                let head_x = time_to_x(*playhead).clamp(x + indent_f, x + width);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.5),
                    Affine::IDENTITY,
                    if *disabled {
                        theme.disabled_text
                    } else {
                        theme.accent
                    },
                    None,
                    &vello::kurbo::Line::new(
                        (f64::from(head_x), f64::from(y)),
                        (f64::from(head_x), f64::from(y + total_height)),
                    ),
                );
                if !*disabled {
                    let mut head = vello::kurbo::BezPath::new();
                    head.move_to((f64::from(head_x - 5.0), f64::from(y)));
                    head.line_to((f64::from(head_x + 5.0), f64::from(y)));
                    head.line_to((f64::from(head_x), f64::from(y + 8.0_f32.min(ruler_h))));
                    head.close_path();
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &head);
                }

                if !self.preserve_interaction_metadata {
                    self.timeline_bounds.push(TimelineBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        playhead: *playhead,
                        duration: *duration,
                        zoom: *declared_zoom,
                        offset: *declared_offset,
                        header_indent: indent_f,
                        axis: *axis,
                        markers: markers.clone(),
                        loop_region: *loop_region,
                        selection: *selection,
                        x,
                        y,
                        width,
                        height: total_height,
                        ruler_height: ruler_h,
                        disabled: *disabled,
                        clips: self.active_clips.clone(),
                    });
                    if !disabled {
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: false,
                            is_slider: false,
                            is_timeline: true,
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
                searchable: select_searchable,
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
                        searchable: *select_searchable,
                        x,
                        y,
                        width,
                        height: bounds.size.height,
                        clips: self.active_clips.clone(),
                        menu_y: y + bounds.size.height + 4.0,
                        menu_start: 0,
                        visible_count: options.len(),
                        menu_filtered: (0..options.len()).collect(),
                    });
                    if !disabled {
                        self.focus_order.push(FocusTarget {
                            id: node.id,
                            identity: node.identity.clone(),
                            is_text_field: false,
                            is_slider: false,
                            is_split_pane: false,
                            is_drag_source: false,
                            is_timeline: false,
                        });
                    }
                }
                let _ = text_width;
            }
            ViewKind::CommandPalette { commands, .. } => {
                let width = bounds.size.width.max(320.0);
                let height = bounds.size.height;
                let state = states
                    .state_for(&node.identity, crate::view::CommandPaletteState::default())
                    .ok();
                let (query, selected, recent) = state
                    .map(|state| {
                        let value = state.get();
                        (value.query, value.selected, value.recent)
                    })
                    .unwrap_or_default();
                let filtered = crate::widgets::palette_filter(commands, &query, &recent);
                let rows_area = height - crate::widgets::PALETTE_QUERY_ROW_HEIGHT - 12.0;
                let visible_rows = ((rows_area / crate::widgets::PALETTE_ROW_HEIGHT).floor()
                    as usize)
                    .min(crate::widgets::PALETTE_MAX_ROWS);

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

                let focused = self.active_palette.as_ref() == Some(&node.identity);
                let query_box = RoundedRect::new(
                    f64::from(x + 8.0),
                    f64::from(y + 4.0),
                    f64::from(x + width - 8.0),
                    f64::from(y + 4.0 + crate::widgets::PALETTE_QUERY_ROW_HEIGHT - 8.0),
                    6.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.input_background,
                    None,
                    &query_box,
                );
                if focused {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        theme.focus_ring,
                        None,
                        &query_box,
                    );
                }
                let empty_query = query.is_empty() && self.palette_preedit.is_empty();
                let query_text = if empty_query {
                    "Search commands…".to_owned()
                } else {
                    format!("{}{}", query, self.palette_preedit)
                };
                let font_size = theme.body_font_size;
                let (_, query_text_height) = self.measure_text(&query_text, font_size);
                self.draw_text(
                    scene,
                    &query_text,
                    x + 18.0,
                    y + 4.0
                        + (crate::widgets::PALETTE_QUERY_ROW_HEIGHT - 8.0 - query_text_height)
                            / 2.0,
                    width - 36.0,
                    query_text_height + 2.0,
                    font_size,
                    if empty_query {
                        theme.secondary_text
                    } else {
                        theme.text
                    },
                    Wrap::None,
                );

                if filtered.is_empty() && !empty_query {
                    self.draw_text(
                        scene,
                        "No matching commands",
                        x + 12.0,
                        y + crate::widgets::PALETTE_QUERY_ROW_HEIGHT + 6.0,
                        width - 24.0,
                        crate::widgets::PALETTE_ROW_HEIGHT,
                        font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                }

                for (row, &command_index) in filtered.iter().take(visible_rows).enumerate() {
                    let Some(command) = commands.get(command_index) else {
                        continue;
                    };
                    let row_y = y
                        + crate::widgets::PALETTE_QUERY_ROW_HEIGHT
                        + crate::widgets::PALETTE_ROW_HEIGHT * row as f32;
                    if row == selected.min(filtered.len().saturating_sub(1)) {
                        let highlight = RoundedRect::new(
                            f64::from(x + 3.0),
                            f64::from(row_y),
                            f64::from(x + width - 3.0),
                            f64::from(row_y + crate::widgets::PALETTE_ROW_HEIGHT),
                            5.0,
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.secondary_button,
                            None,
                            &highlight,
                        );
                    }
                    let (_, label_height) = self.measure_text(&command.label, font_size);
                    self.draw_text(
                        scene,
                        &command.label,
                        x + 12.0,
                        row_y + (crate::widgets::PALETTE_ROW_HEIGHT - label_height) / 2.0,
                        (width * 0.7).max(1.0),
                        label_height + 2.0,
                        font_size,
                        theme.text,
                        Wrap::None,
                    );
                    if let Some(hint) = &command.hint {
                        let (hint_width, hint_height) = self.measure_text(hint, font_size);
                        self.draw_text(
                            scene,
                            hint,
                            x + width - hint_width - 12.0,
                            row_y + (crate::widgets::PALETTE_ROW_HEIGHT - hint_height) / 2.0,
                            (hint_width + 2.0).max(1.0),
                            hint_height + 2.0,
                            font_size,
                            theme.secondary_text,
                            Wrap::None,
                        );
                    }
                }

                if !self.preserve_interaction_metadata {
                    self.palette_bounds.push(CommandPaletteBounds {
                        id: node.id,
                        identity: node.identity.clone(),
                        commands: commands.clone(),
                        x,
                        y,
                        width,
                        height,
                        clips: self.active_clips.clone(),
                    });
                }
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
                let animated = self.image_decoder.decode_animated_frame(
                    source,
                    pixel_width,
                    pixel_height,
                    *fit,
                )?;
                let image = if let Some(image) = animated {
                    self.active_animated_images = true;
                    image
                } else {
                    self.image_decoder
                        .decode(source, pixel_width, pixel_height, *fit)?
                };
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
                icon_name,
                tone,
                size,
                tooltip,
                disabled,
                selection_group,
                selection_key,
                action_id,
                action_value,
                selected,
                swatch_color,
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
                    if swatch_color.is_some() {
                        let ring = vello::kurbo::Circle::new(
                            (
                                f64::from(x + bounds.size.width * 0.5),
                                f64::from(y + bounds.size.height * 0.5),
                            ),
                            f64::from(bounds.size.width * 0.5 + 3.0),
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(2.0),
                            Affine::IDENTITY,
                            theme.focus_ring,
                            None,
                            &ring,
                        );
                    } else {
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
                }
                let mut fill = if *disabled {
                    theme.disabled_button
                } else if pressed.get() {
                    match tone {
                        ButtonTone::Primary => theme.accent_pressed,
                        ButtonTone::Secondary => theme.secondary_button_pressed,
                        ButtonTone::Destructive => theme.destructive_button_pressed,
                        ButtonTone::Ghost | ButtonTone::Overlay => {
                            vello::peniko::Color::from_rgba8(0, 0, 0, 112)
                        }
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
                            (ButtonTone::Ghost, false) | (ButtonTone::Overlay, false) => {
                                vello::peniko::Color::from_rgba8(0, 0, 0, 0)
                            }
                            (ButtonTone::Ghost, true) | (ButtonTone::Overlay, true) => {
                                vello::peniko::Color::from_rgba8(0, 0, 0, 76)
                            }
                        }
                    }
                };
                let rating_preview = tooltip
                    .as_deref()
                    .and_then(parse_rating_tooltip)
                    .and_then(|(rating, _)| {
                        let mut group = node.identity.clone();
                        group.segments.pop();
                        self.hovered_rating_values
                            .get(&group)
                            .map(|hovered| rating <= *hovered)
                    })
                    .unwrap_or(false);
                if rating_preview && !disabled {
                    fill = theme.accent_hover;
                }
                if let Some(swatch_color) = swatch_color.as_deref() {
                    let Some(color) = card_hover_color(Some(swatch_color)) else {
                        return Err("invalid ColorSwatches color in view tree".to_owned());
                    };
                    let center = (
                        f64::from(x + bounds.size.width * 0.5),
                        f64::from(y + bounds.size.height * 0.5),
                    );
                    let dot = vello::kurbo::Circle::new(center, 10.0);
                    scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &dot);
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.0),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &dot,
                    );
                    if *selected {
                        // Keep selection distinguishable from the swatch hue,
                        // including colors that are already close to the accent.
                        let outer = vello::kurbo::Circle::new(center, 14.0);
                        let inner = vello::kurbo::Circle::new(center, 12.0);
                        scene.stroke(
                            &vello::kurbo::Stroke::new(2.0),
                            Affine::IDENTITY,
                            theme.surface,
                            None,
                            &outer,
                        );
                        scene.stroke(
                            &vello::kurbo::Stroke::new(2.0),
                            Affine::IDENTITY,
                            theme.accent,
                            None,
                            &inner,
                        );
                    } else if hovered.get() && !disabled {
                        let hover_ring = vello::kurbo::Circle::new(center, 14.0);
                        scene.stroke(
                            &vello::kurbo::Stroke::new(2.0),
                            Affine::IDENTITY,
                            theme.accent_hover,
                            None,
                            &hover_ring,
                        );
                    }
                } else {
                    scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &rect);
                }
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
                        action_id: action_id.clone(),
                        action_value: action_value.clone(),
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
                        is_timeline: false,
                    });
                }
                let preview_label = if rating_preview { "★" } else { label };
                let has_visible_label = !label.is_empty()
                    && icon_name.as_deref() != Some(label.as_str())
                    && !rating_preview;
                let (text_width, text_height) = self.measure_text(preview_label, font_size);
                let label_color = if *disabled {
                    theme.disabled_text
                } else {
                    match tone {
                        ButtonTone::Primary => theme.accent_text,
                        ButtonTone::Secondary => theme.secondary_button_text,
                        ButtonTone::Destructive => theme.destructive_text,
                        ButtonTone::Ghost | ButtonTone::Overlay => theme.text,
                    }
                };
                if node.children.is_empty() && swatch_color.is_none() {
                    if let Some(icon_name) = icon_name.as_deref().filter(|_| !rating_preview) {
                        // Icon-only buttons use the glyph as the whole content;
                        // icon+label buttons center both as one row.
                        let button_width = bounds.size.width;
                        let icon_size = ((bounds.size.height * 0.58).clamp(15.0, 24.0)
                            * self.scale_factor)
                            .ceil() as u32;
                        let icon_image = crate::icons::svg_tinted(
                            icon_name,
                            icon_size.max(1),
                            label_color.to_rgba8().to_u8_array(),
                        )
                        .and_then(|source| {
                            self.svg_rasterizer
                                .rasterize(
                                    &source,
                                    icon_size.max(1),
                                    icon_size.max(1),
                                    crate::view::ImageFit::Contain,
                                )
                                .ok()
                        });
                        let gap = 8.0;
                        let content_width = icon_size as f32
                            + if has_visible_label {
                                gap + text_width
                            } else {
                                0.0
                            };
                        let content_x = x + (button_width - content_width) * 0.5;
                        if let Some(image) = icon_image {
                            let transform = Affine::translate((
                                f64::from(content_x),
                                f64::from(y + (bounds.size.height - icon_size as f32) * 0.5),
                            )) * Affine::scale(1.0 / f64::from(self.scale_factor));
                            scene.draw_image(&ImageBrush::new(image), transform);
                        }
                        if has_visible_label {
                            self.draw_text(
                                scene,
                                preview_label,
                                content_x + icon_size as f32 + gap,
                                y + (bounds.size.height - text_height) / 2.0,
                                text_width + 2.0,
                                text_height + 2.0,
                                font_size,
                                label_color,
                                Wrap::None,
                            );
                        }
                    } else {
                        self.draw_text(
                            scene,
                            preview_label,
                            x + (bounds.size.width - text_width) / 2.0,
                            y + (bounds.size.height - text_height) / 2.0,
                            text_width + 2.0,
                            text_height + 2.0,
                            font_size,
                            label_color,
                            Wrap::None,
                        );
                    }
                } else {
                    // The button owns the background and hit target; the child
                    // view supplies only the visual content inside its padding.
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
                            canvas,
                        )?;
                    }
                }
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
                        action_id: None,
                        action_value: None,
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
                        is_timeline: false,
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
                let password = matches!(&node.kind, ViewKind::TextField { password: true, .. });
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
                let (raw_display_value, raw_caret) = compose_preedit(value, &editor_value);
                let visible_secret = password && editor_value.password_revealed;
                let masked = password && !visible_secret;
                let (display_value, caret_index) = if masked {
                    let prefix =
                        &raw_display_value[..clamp_boundary(&raw_display_value, raw_caret)];
                    let masked = crate::widgets::mask_password_value(&raw_display_value);
                    (masked, "•".repeat(prefix.graphemes(true).count()).len())
                } else {
                    let caret = clamp_boundary(&raw_display_value, raw_caret);
                    (raw_display_value, caret)
                };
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
                        self.measure_text(
                            &display_value[caret_line_start..caret_index],
                            editor_font_size,
                        )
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
                    let caret_top =
                        caret_layout.map_or(caret_line as f32 * editor_line_height, |p| p.1);
                    let viewport_height = (bounds.size.height - 24.0).max(1.0);
                    if caret_top < vertical_scroll {
                        vertical_scroll = caret_top.max(0.0);
                    } else if caret_top + editor_line_height > vertical_scroll + viewport_height {
                        vertical_scroll = (caret_top + editor_line_height - viewport_height)
                            .clamp(0.0, max_vertical_scroll);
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
                let shown = if value.is_empty() && editor_value.preedit.is_empty() {
                    placeholder.as_str()
                } else {
                    display_value.as_str()
                };
                let text_color = if value.is_empty() && editor_value.preedit.is_empty() {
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
                if focused
                    && (selection_start != selection_end || editor_value.block_selection.is_some())
                {
                    if multiline {
                        let ranges = editor_value.block_selection.clone().unwrap_or_else(|| {
                            std::iter::once(selection_start..selection_end).collect()
                        });
                        for range in ranges.into_iter().filter(|range| range.start < range.end) {
                            for (start_x, line_top, span_width, line_height) in self
                                .text_area_selection_spans(
                                    value,
                                    content_width,
                                    range.start,
                                    range.end,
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
                        }
                    } else {
                        let visual_selection = if password {
                            let left = "•".repeat(value[..selection_start].graphemes(true).count());
                            let right = "•".repeat(value[..selection_end].graphemes(true).count());
                            (
                                self.measure_text(&left, editor_font_size).0,
                                self.measure_text(&right, editor_font_size).0,
                            )
                        } else {
                            (
                                self.measure_text(&value[..selection_start], editor_font_size)
                                    .0,
                                self.measure_text(&value[..selection_end], editor_font_size)
                                    .0,
                            )
                        };
                        let start_x = x + 12.0 + visual_selection.0 - horizontal_scroll;
                        let end_x = x + 12.0 + visual_selection.1 - horizontal_scroll;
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
                        bounds.size.width
                            - 24.0
                            - if password
                                && matches!(
                                    &node.kind,
                                    ViewKind::TextField {
                                        allow_reveal: true,
                                        ..
                                    }
                                )
                            {
                                30.0
                            } else {
                                0.0
                            },
                        (bounds.size.height - 24.0).max(editor_line_height),
                        editor_font_size,
                        text_color,
                        Wrap::None,
                    );
                }
                if password
                    && matches!(
                        &node.kind,
                        ViewKind::TextField {
                            allow_reveal: true,
                            ..
                        }
                    )
                {
                    // Draw a compact, font-independent reveal affordance in the reserved trailing slot.
                    self.draw_text(
                        scene,
                        if editor_value.password_revealed {
                            "◉"
                        } else {
                            "◎"
                        },
                        x + bounds.size.width - 29.0,
                        single_line_top,
                        20.0,
                        editor_line_height,
                        editor_font_size,
                        theme.text,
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
                                self.measure_text(
                                    &value[line_start..composition_start],
                                    editor_font_size,
                                )
                                .0
                            },
                            |position| position.0,
                        )
                        - horizontal_scroll;
                    let end_x =
                        start_x + self.measure_text(&editor_value.preedit, editor_font_size).0;
                    let line_y = y + if multiline {
                        12.0 + preedit_layout
                            .map_or(composition_line as f32 * editor_line_height, |p| p.1)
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
                        password,
                        allow_reveal: password
                            && matches!(
                                &node.kind,
                                ViewKind::TextField {
                                    allow_reveal: true,
                                    ..
                                }
                            ),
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
                        is_timeline: false,
                    });
                }
            }
            ViewKind::TableColumnTrack { .. } => {}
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
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            role: None,
            target: None,
            letter_spacing: None,
            font_family: None,
            font_scale_per_mille: None,
        }];
        // Ordinary labels should signal hidden overflow instead of silently
        // ending mid-word; scrollable editors use the separate non-ellipsized path.
        self.draw_styled_text_with_scroll(
            scene,
            &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            Scroll::default(),
            None,
            Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                height * self.scale_factor,
            ))),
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
        let search_height = if select.searchable { 36.0 } else { 0.0 };
        let filtered =
            crate::widgets::select_filtered_indices(&select.options, &self.select_search_query);
        if self.select_menu_cursor >= filtered.len() {
            self.select_menu_cursor = filtered.len().saturating_sub(1);
        }
        let below_y = select.y + select.height + 4.0 + search_height;
        let available_below = (viewport_height - 8.0 - below_y).max(0.0);
        let available_above = (select.y - 32.0 - search_height).max(0.0);
        let rows_below = (available_below / row_height).floor() as usize;
        let rows_above = (available_above / row_height).floor() as usize;
        let show_above = rows_above > rows_below;
        let visible_count = filtered
            .len()
            .min(10)
            .min(rows_below.max(rows_above).max(1));
        let max_start = filtered.len().saturating_sub(visible_count);
        // Keep the keyboard-highlighted row visible within the window.
        if self.select_menu_cursor < self.select_menu_scroll {
            self.select_menu_scroll = self.select_menu_cursor;
        } else if self.select_menu_cursor >= self.select_menu_scroll + visible_count {
            self.select_menu_scroll = self.select_menu_cursor + 1 - visible_count;
        }
        self.select_menu_scroll = self.select_menu_scroll.min(max_start);
        let start = self.select_menu_scroll;
        let end = (start + visible_count).min(filtered.len());
        let top = if show_above {
            select.y - 4.0 - search_height - row_height * visible_count.max(1) as f32
        } else {
            below_y - search_height
        };
        if let Some(bounds) = self
            .select_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == select.identity)
        {
            bounds.menu_y = top;
            bounds.menu_start = start;
            bounds.visible_count = end.saturating_sub(start);
            bounds.menu_filtered = filtered.clone();
        }
        let bottom = top + search_height + row_height * visible_count.max(1) as f32;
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
        let font_size = theme.body_font_size;
        if select.searchable {
            let search_box = RoundedRect::new(
                f64::from(select.x + 6.0),
                f64::from(top + 5.0),
                f64::from(select.x + select.width - 6.0),
                f64::from(top + search_height - 5.0),
                5.0,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.input_background,
                None,
                &search_box,
            );
            let empty_query = self.select_search_query.is_empty();
            let search_text = if empty_query {
                "Search…".to_owned()
            } else {
                self.select_search_query.clone()
            };
            let (_, search_text_height) = self.measure_text(&search_text, font_size);
            self.draw_text(
                scene,
                &search_text,
                select.x + 14.0,
                top + 11.0 + (search_height - 22.0 - search_text_height) / 2.0,
                select.width - 28.0,
                search_text_height + 2.0,
                font_size,
                if empty_query {
                    theme.secondary_text
                } else {
                    theme.text
                },
                Wrap::None,
            );
        }
        if filtered.is_empty() {
            let (_, text_height) = self.measure_text("No results", font_size);
            self.draw_text(
                scene,
                "No results",
                select.x + 12.0,
                top + search_height + (row_height - text_height) / 2.0,
                select.width - 24.0,
                text_height + 2.0,
                font_size,
                theme.secondary_text,
                Wrap::None,
            );
        }
        let rows_top = top + search_height;
        for (row, option_index) in filtered.iter().enumerate().take(end).skip(start) {
            let option = &select.options[*option_index];
            let y = rows_top + row_height * (row - start) as f32;
            let highlighted = row == self.select_menu_cursor;
            if highlighted || option.id == select.selected {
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
                    if highlighted {
                        theme.secondary_button_hover
                    } else {
                        theme.secondary_button
                    },
                    None,
                    &highlight,
                );
            }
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
            role: None,
            target: None,
            letter_spacing: None,
            font_family: None,
            font_scale_per_mille: None,
        }];
        self.draw_styled_text_with_scroll(
            scene, &spans, x, y, width, height, font_size, color, wrap, scroll, None, None,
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
            Some(Ellipsize::End(EllipsizeHeightLimit::Height(
                height * self.scale_factor,
            ))),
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
        ellipsize: Option<Ellipsize>,
    ) {
        let profiled_spans = self
            .font_profile
            .as_ref()
            .map(|profile| font_profile_spans(spans, profile));
        let spans = profiled_spans.as_deref().unwrap_or(spans);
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
        if let Some(ellipsize) = ellipsize {
            // Text raster cache entries must distinguish clipping from each
            // ellipsis mode; otherwise a prior plain draw can hide the mode change.
            signature.push_str(&format!("|ellipsize:{ellipsize:?}"));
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
        fn attrs_for_span<'a>(
            span: &'a TextSpan,
            fallback_family: Option<&'a str>,
            theme: Option<&Theme>,
            scale_factor: f32,
            font_size: f32,
        ) -> Attrs<'a> {
            let mut attrs = ui_font_attrs_with(span.font_family.as_deref().or(fallback_family))
                .letter_spacing(span.letter_spacing.unwrap_or(0) as f32 * scale_factor);
            let role_font_size = span.role.map(|role| match role {
                TextRole::Title => {
                    theme.map_or(font_size, |theme| theme.title_font_size * scale_factor)
                }
                TextRole::Caption => {
                    theme.map_or(font_size, |theme| theme.caption_font_size * scale_factor)
                }
                TextRole::Body | TextRole::Low | TextRole::Accent => font_size,
            });
            let run_font_size = role_font_size.unwrap_or(font_size)
                * f32::from(span.font_scale_per_mille.unwrap_or(1000))
                / 1000.0;
            if span.role.is_some() || span.font_scale_per_mille.is_some() {
                // Scale glyphs per script while retaining the shared line box,
                // so mixed Latin/CJK runs stay baseline-aligned.
                attrs = attrs.metrics(Metrics::new(
                    run_font_size,
                    role_font_size.unwrap_or(font_size) * 1.35,
                ));
            }
            if let (Some(role), Some(theme)) = (span.role, theme) {
                let color = match role {
                    TextRole::Body | TextRole::Title => theme.text,
                    TextRole::Caption => theme.secondary_text,
                    TextRole::Low => theme.placeholder_text,
                    TextRole::Accent => theme.accent,
                }
                .to_rgba8();
                attrs = attrs.color(TextColor::rgba(color.r, color.g, color.b, color.a));
            }
            match span.style {
                TextSpanStyle::Plain => {}
                TextSpanStyle::Medium => attrs = attrs.weight(Weight::MEDIUM),
                TextSpanStyle::Semibold => attrs = attrs.weight(Weight::SEMIBOLD),
                TextSpanStyle::Strong => attrs = attrs.weight(Weight::BOLD),
                TextSpanStyle::Emphasis => attrs = attrs.style(TextStyle::Italic),
                TextSpanStyle::Underline => attrs = attrs.underline(UnderlineStyle::Single),
                TextSpanStyle::EmphasisUnderline => {
                    attrs = attrs
                        .style(TextStyle::Italic)
                        .underline(UnderlineStyle::Single)
                }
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
            if span.style == TextSpanStyle::Code
                && let Some(theme) = theme
            {
                let color = theme.secondary_text.to_rgba8();
                attrs = attrs.color(TextColor::rgba(color.r, color.g, color.b, color.a));
            }
            attrs
        }
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_font_size, scaled_font_size * 1.35),
            );
            let default_attrs = ui_font_attrs_with(font_family.as_deref());
            let rich_spans = spans
                .iter()
                .map(|span| {
                    (
                        span.text.as_str(),
                        attrs_for_span(
                            span,
                            font_family.as_deref(),
                            theme,
                            scale_factor,
                            scaled_font_size,
                        ),
                    )
                })
                .collect::<Vec<_>>();
            buffer.set_rich_text(rich_spans, &default_attrs, Shaping::Advanced, None);
            buffer
        });
        buffer.set_size(
            Some((width * scale_factor).max(1.0)),
            Some((height * scale_factor).max(scaled_font_size)),
        );
        buffer.set_wrap(wrap);
        buffer.set_ellipsize(ellipsize.unwrap_or(Ellipsize::None));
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

impl WidgetRenderer {
    /// Draws the behind-the-child half of a material: bloom glow and
    /// elevation shadows. Splitting the effect keeps child surfaces crisp
    /// while tint and border highlights read on top of the content.
    pub(super) fn paint_material_backdrop(
        &mut self,
        scene: &mut Scene,
        spec: &crate::view::MaterialSpec,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        let valid_geometry = x.is_finite()
            && y.is_finite()
            && width.is_finite()
            && height.is_finite()
            && width > 0.0
            && height > 0.0;
        let radius = if spec.radius.is_finite() {
            spec.radius.clamp(0.0, 128.0)
        } else {
            0.0
        };
        let elevation = if spec.elevation.is_finite() {
            spec.elevation.clamp(0.0, 256.0)
        } else {
            0.0
        };
        let intensity = spec.intensity.clamp(0.0, 1.0);
        let (r, g, b, source_alpha) = match spec.tint {
            Some([r, g, b, alpha]) => (r, g, b, alpha),
            None => match spec.kind {
                crate::view::MaterialKind::Bloom => (0.71, 0.47, 0.82, 0.28),
                _ => (1.0, 1.0, 1.0, 0.10),
            },
        };
        let tint = (
            (r.clamp(0.0, 1.0) * 255.0) as u8,
            (g.clamp(0.0, 1.0) * 255.0) as u8,
            (b.clamp(0.0, 1.0) * 255.0) as u8,
            (source_alpha.clamp(0.0, 1.0) * intensity * 255.0) as u8,
        );
        if valid_geometry && matches!(spec.kind, crate::view::MaterialKind::Bloom) {
            let glow_alpha = (f32::from(tint.3) * 1.8).clamp(0.0, 180.0) as u8;
            if glow_alpha > 0 {
                let glow = vello::kurbo::Rect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + height),
                );
                let glow_sigma = f64::from((width.min(height) * 0.12).clamp(8.0, 28.0));
                scene.draw_blurred_rounded_rect(
                    Affine::IDENTITY,
                    glow,
                    Color::from_rgba8(tint.0, tint.1, tint.2, glow_alpha),
                    f64::from(radius),
                    glow_sigma,
                );
            }
        }
        if valid_geometry && elevation > 0.0 {
            let elevation_scale = elevation.sqrt();
            let standard_deviation = (0.25 + elevation_scale * 0.75).clamp(0.5, 12.25);
            let shadow_offset = elevation_scale * 0.35;
            let shadow_alpha = (elevation_scale * 5.0).clamp(1.0, 72.0) as u8;
            let light_angle = if spec.light_angle.is_finite() {
                f64::from(spec.light_angle.rem_euclid(360.0)).to_radians()
            } else {
                0.0
            };
            let offset = (
                light_angle.cos() * f64::from(shadow_offset),
                light_angle.sin() * f64::from(shadow_offset),
            );
            let draw_shadow = |scene: &mut Scene, dx: f64, dy: f64, color: Color| {
                let shadow_rect = vello::kurbo::Rect::new(
                    f64::from(x) + dx,
                    f64::from(y) + dy,
                    f64::from(x + width) + dx,
                    f64::from(y + height) + dy,
                );
                scene.draw_blurred_rounded_rect(
                    Affine::IDENTITY,
                    shadow_rect,
                    color,
                    f64::from(radius),
                    f64::from(standard_deviation),
                );
            };
            if matches!(spec.kind, crate::view::MaterialKind::Neumorphic) {
                draw_shadow(
                    scene,
                    offset.0,
                    offset.1,
                    Color::from_rgba8(0, 0, 0, shadow_alpha),
                );
                draw_shadow(
                    scene,
                    -offset.0,
                    -offset.1,
                    Color::from_rgba8(255, 255, 255, shadow_alpha),
                );
            } else {
                draw_shadow(
                    scene,
                    0.0,
                    f64::from(shadow_offset),
                    Color::from_rgba8(0, 0, 0, shadow_alpha),
                );
            }
        }
    }

    /// Draws the on-top half of a material: translucent panel tint, mesh
    /// gradient color fields, and the specular (optionally iridescent) border.
    pub(super) fn paint_material_overlay(
        &self,
        scene: &mut Scene,
        spec: &crate::view::MaterialSpec,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        let valid_geometry = x.is_finite()
            && y.is_finite()
            && width.is_finite()
            && height.is_finite()
            && width > 0.0
            && height > 0.0;
        let radius = if spec.radius.is_finite() {
            spec.radius.clamp(0.0, 128.0)
        } else {
            0.0
        };
        let intensity = spec.intensity.clamp(0.0, 1.0);
        let (r, g, b, source_alpha) = match spec.tint {
            Some([r, g, b, alpha]) => (r, g, b, alpha),
            None => match spec.kind {
                crate::view::MaterialKind::Iridescent => (0.37, 0.44, 0.67, 0.14),
                crate::view::MaterialKind::MeshGradient => (0.36, 0.48, 0.78, 0.34),
                _ => (1.0, 1.0, 1.0, 0.10),
            },
        };
        let tint = (
            (r.clamp(0.0, 1.0) * 255.0) as u8,
            (g.clamp(0.0, 1.0) * 255.0) as u8,
            (b.clamp(0.0, 1.0) * 255.0) as u8,
            (source_alpha.clamp(0.0, 1.0) * intensity * 255.0) as u8,
        );
        let panel = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            f64::from(radius),
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(tint.0, tint.1, tint.2, tint.3),
            None,
            &panel,
        );
        if valid_geometry && matches!(spec.kind, crate::view::MaterialKind::MeshGradient) {
            let spots = [
                (0.22_f32, 0.25_f32, [255_u8, 111_u8, 170_u8]),
                (0.78, 0.23, [82, 220, 238]),
                (0.31, 0.78, [181, 126, 255]),
                (0.82, 0.76, [255, 190, 96]),
            ];
            let spot_radius = width.max(height) * 0.78;
            let alpha = (source_alpha.clamp(0.0, 1.0) * intensity * 255.0).round() as u8;
            for (cx, cy, accent) in spots {
                let point = |channel: u8, base: u8| {
                    (f32::from(channel) * 0.58 + f32::from(base) * 0.42).round() as u8
                };
                let color = Color::from_rgba8(
                    point(accent[0], tint.0),
                    point(accent[1], tint.1),
                    point(accent[2], tint.2),
                    alpha,
                );
                let gradient = vello::peniko::Gradient::new_radial(
                    (x + width * cx, y + height * cy),
                    spot_radius,
                )
                .with_stops([
                    (0.0, color),
                    (0.62, Color::from_rgba8(tint.0, tint.1, tint.2, alpha / 3)),
                    (1.0, Color::from_rgba8(tint.0, tint.1, tint.2, 0)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &panel);
            }
        }
        if spec.specular_border > 0.0 || spec.border_width > 0.0 {
            let alpha = (spec.specular_border.clamp(15.0, 100.0) / 100.0 * 180.0) as u8;
            let roughness = if spec.roughness.is_finite() {
                spec.roughness.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let iridescence = if spec.iridescence.is_finite() {
                spec.iridescence.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let angle = if spec.light_angle.is_finite() {
                f64::from(spec.light_angle.rem_euclid(360.0)).to_radians()
            } else {
                0.0_f64
            };
            let half_extent = f64::from(width.hypot(height) * 0.5);
            let direction = (angle.cos() * half_extent, angle.sin() * half_extent);
            let center = (f64::from(x + width * 0.5), f64::from(y + height * 0.5));
            let highlight_spread = 0.08 + f64::from(roughness) * 0.32;
            let edge_color = |red: u8, green: u8, blue: u8| {
                let blend = iridescence;
                let channel = |white: u8, color: u8| {
                    (f32::from(white) + (f32::from(color) - f32::from(white)) * blend).round() as u8
                };
                Color::from_rgba8(
                    channel(255, red),
                    channel(255, green),
                    channel(255, blue),
                    alpha / 3,
                )
            };
            let left_edge = edge_color(111, 203, 255);
            let right_edge = edge_color(255, 142, 218);
            let center_alpha = (f32::from(alpha) * (1.0 - roughness * 0.35)) as u8;
            let highlight = vello::peniko::Gradient::new_linear(
                (center.0 - direction.0, center.1 - direction.1),
                (center.0 + direction.0, center.1 + direction.1),
            )
            .with_stops([
                (0.0, left_edge),
                (
                    (0.5 - highlight_spread) as f32,
                    Color::from_rgba8(255, 255, 255, center_alpha / 2),
                ),
                (0.5, Color::from_rgba8(255, 255, 255, center_alpha)),
                (
                    (0.5 + highlight_spread) as f32,
                    Color::from_rgba8(255, 255, 255, center_alpha / 2),
                ),
                (1.0, right_edge),
            ]);
            scene.stroke(
                &vello::kurbo::Stroke::new(spec.border_width.max(1.0) as f64),
                Affine::IDENTITY,
                &highlight,
                None,
                &panel,
            );
        }
    }
}

/// Paints the active-drop highlight for a compatible drag position.
pub(super) fn paint_drop_preview(
    scene: &mut Scene,
    preview: crate::view::DropPreview,
    position: crate::event::DropPosition,
    bounds: [f32; 4],
    theme: &Theme,
) {
    let [x, y, width, height] = bounds;
    match preview {
        crate::view::DropPreview::None => {}
        crate::view::DropPreview::Outline => {
            let target = RoundedRect::new(
                f64::from(x + 1.0),
                f64::from(y + 1.0),
                f64::from(x + width - 1.0),
                f64::from(y + height - 1.0),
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
        crate::view::DropPreview::Highlight => {
            let target = RoundedRect::new(
                f64::from(x + 1.0),
                f64::from(y + 1.0),
                f64::from(x + width - 1.0),
                f64::from(y + height - 1.0),
                theme.control_radius,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.accent.with_alpha(0.14),
                None,
                &target,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.5),
                Affine::IDENTITY,
                theme.accent,
                None,
                &target,
            );
        }
        crate::view::DropPreview::Ghost => {
            let target = RoundedRect::new(
                f64::from(x + 1.0),
                f64::from(y + 1.0),
                f64::from(x + width - 1.0),
                f64::from(y + height - 1.0),
                theme.control_radius,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.accent.with_alpha(0.08),
                None,
                &target,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                theme.accent.with_alpha(0.65),
                None,
                &target,
            );
        }
        crate::view::DropPreview::Dock => {
            let inset_x = width * 0.24;
            let inset_y = height * 0.24;
            let (left, top, right, bottom) = match position {
                crate::event::DropPosition::Left => (x, y, x + inset_x, y + height),
                crate::event::DropPosition::Right => {
                    (x + width - inset_x, y, x + width, y + height)
                }
                crate::event::DropPosition::Top | crate::event::DropPosition::Before => {
                    (x, y, x + width, y + inset_y)
                }
                crate::event::DropPosition::Bottom | crate::event::DropPosition::After => {
                    (x, y + height - inset_y, x + width, y + height)
                }
                crate::event::DropPosition::Inside => (
                    x + inset_x,
                    y + inset_y,
                    x + width - inset_x,
                    y + height - inset_y,
                ),
            };
            // Dock zones can be narrow near a target's edge. Scale the inset
            // to the zone itself so small panes never produce inverted
            // rounded bounds.
            let zone_width = (right - left).max(0.0);
            let zone_height = (bottom - top).max(0.0);
            let zone_inset_x = zone_width.min(2.0) * 0.25;
            let zone_inset_y = zone_height.min(2.0) * 0.25;
            let radius = theme.control_radius.min(f64::from(
                ((zone_width - zone_inset_x * 2.0).min(zone_height - zone_inset_y * 2.0) * 0.5)
                    .max(0.0),
            ));
            let target = RoundedRect::new(
                f64::from(left + zone_inset_x),
                f64::from(top + zone_inset_y),
                f64::from(right - zone_inset_x),
                f64::from(bottom - zone_inset_y),
                radius,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.accent.with_alpha(0.18),
                None,
                &target,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.5),
                Affine::IDENTITY,
                theme.accent,
                None,
                &target,
            );
        }
        crate::view::DropPreview::InsertionMarker => match position {
            crate::event::DropPosition::Before => {
                let marker_y = f64::from(y + 2.0);
                let marker = vello::kurbo::Line::new(
                    (f64::from(x + 7.0), marker_y),
                    (f64::from(x + width - 7.0), marker_y),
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
                let marker_y = f64::from(y + height - 2.0);
                let marker = vello::kurbo::Line::new(
                    (f64::from(x + 7.0), marker_y),
                    (f64::from(x + width - 7.0), marker_y),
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
                    f64::from(x + width - 1.0),
                    f64::from(y + height - 1.0),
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
            crate::event::DropPosition::Left
            | crate::event::DropPosition::Right
            | crate::event::DropPosition::Top
            | crate::event::DropPosition::Bottom => {}
        },
    }
}

/// Converts 8-bit RGB into hue (0–360), saturation and value (0–1).
pub(super) fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = f32::from(rgb[0]) / 255.0;
    let g = f32::from(rgb[1]) / 255.0;
    let b = f32::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let saturation = if max <= 0.0 { 0.0 } else { delta / max };
    let hue = if delta <= 0.0 {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= f32::EPSILON {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    (hue, saturation, max)
}

/// Converts hue (0–360), saturation and value (0–1) into 8-bit RGB.
pub(super) fn hsv_to_rgb(hue: f32, saturation: f32, value: f32) -> [u8; 3] {
    let chroma = value * saturation;
    let hue_sector = (hue / 60.0).rem_euclid(6.0);
    let secondary = chroma * (1.0 - (hue_sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hue_sector as u32 {
        0 => (chroma, secondary, 0.0),
        1 => (secondary, chroma, 0.0),
        2 => (0.0, chroma, secondary),
        3 => (0.0, secondary, chroma),
        4 => (secondary, 0.0, chroma),
        _ => (chroma, 0.0, secondary),
    };
    let channel = |channel: f32| {
        ((channel + value - chroma) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [channel(r), channel(g), channel(b)]
}

/// Glyph-ink diagnostics for one plain text node, measured in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextRasterDiagnostics {
    pub raster_size: [u32; 2],
    pub ink_pixels: u64,
    pub clipped_pixels: u64,
    /// Maximum raster overflow past the text image edges, ordered left, top,
    /// right, bottom. `None` means no glyph ink was clipped.
    pub clipped_bounds_px: Option<[u32; 4]>,
    /// Alpha-weighted visible glyph center inside the text raster.
    pub ink_centroid_px: Option<[f32; 2]>,
    /// Visible glyph center minus the raster center; zero means centered.
    pub ink_center_delta_px: Option<[f32; 2]>,
}

impl WidgetRenderer {
    /// Measures glyph ink for a plain text node against its painted bounds:
    /// ink pixel count, clipped ink, and the alpha-weighted visible center.
    /// Used by headless measurement reports to catch clipped or off-center
    /// text without opening a window or reading GPU output back.
    pub(crate) fn diagnose_text_raster(
        &mut self,
        node: &crate::view::ViewNode,
        bounds: [f32; 4],
    ) -> Option<TextRasterDiagnostics> {
        let (text, font_size) = match &node.kind {
            crate::view::ViewKind::Text(text) | crate::view::ViewKind::SelectableText(text) => {
                (text.clone(), self.theme.body_font_size)
            }
            crate::view::ViewKind::Title(text) => (text.clone(), self.theme.title_font_size),
            crate::view::ViewKind::Caption(text) => (text.clone(), self.theme.caption_font_size),
            crate::view::ViewKind::TextSized { text, size, .. }
            | crate::view::ViewKind::TextWeighted { text, size, .. } => {
                (text.clone(), *size as f32)
            }
            _ => return None,
        };
        if text.trim().is_empty() || !(bounds[2] > 0.0 && bounds[3] > 0.0) {
            return None;
        }
        let scale = self.scale_factor;
        let font_size = (font_size * scale).round().max(1.0);
        let width = (bounds[2] * scale).ceil().max(1.0) as u32;
        let height = (bounds[3] * scale).ceil().max(font_size) as u32;
        const MAX_CENTROID_PIXELS: u64 = 16 * 1024 * 1024;
        if u64::from(width) * u64::from(height) > MAX_CENTROID_PIXELS {
            return None;
        }
        let mut ink_pixels = 0u64;
        let mut clipped_pixels = 0u64;
        let mut clipped_left = u32::MAX;
        let mut clipped_top = u32::MAX;
        let mut clipped_right = 0u32;
        let mut clipped_bottom = 0u32;
        let mut total_weight = 0f64;
        let mut weighted_x = 0f64;
        let mut weighted_y = 0f64;
        let font_family = self.font_family.clone();
        let attrs = ui_font_attrs_with(font_family.as_deref());
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * 1.35),
        );
        buffer.set_size(Some((bounds[2] * scale).max(1.0)), Some(bounds[3] * scale));
        buffer.set_wrap(Wrap::WordOrGlyph);
        buffer.set_text(&text, &attrs, Shaping::Advanced, None);
        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            TextColor::rgba(255, 255, 255, 255),
            |sample_x, sample_y, run_width, run_height, sample_color| {
                let [_, _, _, alpha] = sample_color.as_rgba();
                if alpha == 0 {
                    return;
                }
                let area = u64::from(run_width) * u64::from(run_height);
                ink_pixels += area;
                let left = i64::from(sample_x).max(0);
                let top = i64::from(sample_y).max(0);
                let right = (i64::from(sample_x) + i64::from(run_width)).min(i64::from(width));
                let bottom = (i64::from(sample_y) + i64::from(run_height)).min(i64::from(height));
                if right > left && bottom > top {
                    let visible = (u64::try_from(right - left).unwrap_or(0))
                        .saturating_mul(u64::try_from(bottom - top).unwrap_or(0));
                    if visible < area {
                        clipped_pixels += area - visible;
                        clipped_left = clipped_left.min(u32::try_from(left).unwrap_or(0));
                        clipped_top = clipped_top.min(u32::try_from(top).unwrap_or(0));
                        clipped_right = clipped_right.max(u32::try_from(right).unwrap_or(0));
                        clipped_bottom = clipped_bottom.max(u32::try_from(bottom).unwrap_or(0));
                    }
                }
                let weight = f64::from(alpha);
                let center_x = f64::from(sample_x) + f64::from(run_width) * 0.5;
                let center_y = f64::from(sample_y) + f64::from(run_height) * 0.5;
                total_weight += weight;
                weighted_x += weight * center_x;
                weighted_y += weight * center_y;
            },
        );
        let clipped_bounds_px = (clipped_pixels > 0).then(|| {
            [
                clipped_left.min(width),
                clipped_top.min(height),
                clipped_right.min(width),
                clipped_bottom.min(height),
            ]
        });
        let ink_centroid_px = (total_weight > 0.0).then(|| {
            [
                (weighted_x / total_weight) as f32,
                (weighted_y / total_weight) as f32,
            ]
        });
        let ink_center_delta_px = ink_centroid_px.map(|center| {
            [
                center[0] - width as f32 * 0.5,
                center[1] - height as f32 * 0.5,
            ]
        });
        Some(TextRasterDiagnostics {
            raster_size: [width, height],
            ink_pixels,
            clipped_pixels,
            clipped_bounds_px,
            ink_centroid_px,
            ink_center_delta_px,
        })
    }
}
