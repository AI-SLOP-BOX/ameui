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
}
