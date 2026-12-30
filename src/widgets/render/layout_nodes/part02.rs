use super::*;

impl WidgetRenderer {
    pub(crate) fn create_layout_node_in_parent(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let layout_node = match &node.kind {
            ViewKind::ZStack => self.create_zstack_layout_node(layout, node, parent_is_horizontal),
            ViewKind::Overlay { .. } => {
                self.create_overlay_layout_node(layout, node, parent_is_horizontal)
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
                self.create_ledger_layout_node(layout, node, parent_is_horizontal)
            }
            ViewKind::DeckSwitcher { .. } => {
                self.create_zstack_layout_node(layout, node, parent_is_horizontal)
            }
            ViewKind::Padding { insets } => {
                self.create_padding_layout_node(layout, node, insets, parent_is_horizontal)
            }
            ViewKind::SplitPane {
                axis,
                ratio,
                animation,
                ..
            } => self.create_split_pane_layout_node(
                layout,
                node,
                *axis,
                *ratio,
                animation.clone(),
                parent_is_horizontal,
            ),
            ViewKind::Opacity { .. }
            | ViewKind::Cursor { .. }
            | ViewKind::Tooltip { .. }
            | ViewKind::Scale { .. }
            | ViewKind::Spin { .. }
            | ViewKind::AutoHide
            | ViewKind::BottomSheetPanel { .. }
            | ViewKind::Magnify { .. }
            | ViewKind::Liquid { .. }
            | ViewKind::Pendulum { .. }
            | ViewKind::PressScale { .. }
            | ViewKind::Ripple { .. }
            | ViewKind::DragInertia { .. }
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
                self.create_passthrough_wrapper_layout_node(layout, node, parent_is_horizontal)
            }
            ViewKind::GridSpan {
                column,
                row,
                columns,
                rows,
            } => self.create_grid_span_layout_node(
                layout,
                node,
                [*column, *row],
                [*columns, *rows],
                parent_is_horizontal,
            ),
            ViewKind::Responsive { .. } => {
                self.create_responsive_layout_node(layout, node, parent_is_horizontal)
            }
            ViewKind::ZoomLod {
                min_scale,
                max_scale,
            } => self.create_zoom_lod_layout_node(
                layout,
                node,
                *min_scale,
                *max_scale,
                parent_is_horizontal,
            ),
            ViewKind::AdaptiveGrid { spec } => {
                self.create_adaptive_grid_layout_node(layout, node, spec, parent_is_horizontal)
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
            | ViewKind::Conditional { .. }
            | ViewKind::AnimatedVisibility
            | ViewKind::Static => {
                self.create_stack_or_card_layout_node(layout, node, parent_is_horizontal)
            }
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::TextWeighted { text, .. } => {
                self.create_text_layout_node(layout, node, text, parent_is_horizontal)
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
