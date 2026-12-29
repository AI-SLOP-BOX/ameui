use super::super::*;

impl WidgetRenderer {
    pub(crate) fn upsert_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
        style: FlexStyle,
        children: &[taffy::NodeId],
        parent_is_horizontal: bool,
    ) -> Result<taffy::NodeId, String> {
        let mut style = style;
        style.direction = if self.text_direction.is_rtl() {
            taffy::Direction::Rtl
        } else {
            taffy::Direction::Ltr
        };
        let plain_action_button = matches!(
            &node.kind,
            ViewKind::Button {
                action_value: None,
                swatch_color: None,
                ..
            } if node.children.is_empty()
        );
        let fixed_horizontal_leaf = plain_action_button
            || matches!(
                node.kind,
                ViewKind::Frame { width: Some(_), .. }
                    | ViewKind::Svg { .. }
                    | ViewKind::Image { .. }
                    | ViewKind::Skeleton { .. }
                    | ViewKind::Timeline { .. }
                    | ViewKind::CurveEditor { .. }
                    | ViewKind::GradientPicker { .. }
                    | ViewKind::FontPicker { .. }
                    | ViewKind::Diff { .. }
                    | ViewKind::Badge { .. }
                    | ViewKind::Slider { .. }
                    | ViewKind::Select { .. }
                    | ViewKind::Knob { .. }
                    | ViewKind::Button {
                        swatch_color: Some(_),
                        ..
                    }
            );
        let icon_only_button = matches!(
            &node.kind,
            ViewKind::Button {
                icon_name: Some(_),
                label,
                ..
            } if label.is_empty()
        );
        if parent_is_horizontal && !fixed_horizontal_leaf {
            style.flex_shrink = if icon_only_button { 0.1 } else { 1.0 };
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
        let existing = self
            .retained_layout_nodes
            .get(&node.identity)
            .map(|(node, _)| *node);
        let layout_node = layout.upsert(existing, style, children)?;
        let generation = self.layout_walk_generation;
        if let Some(entry) = self.retained_layout_nodes.get_mut(&node.identity) {
            *entry = (layout_node, generation);
        } else {
            self.retained_layout_nodes
                .insert(node.identity.clone(), (layout_node, generation));
        }
        Ok(layout_node)
    }
}
