use super::*;

impl WidgetRenderer {
    pub fn create_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<taffy::NodeId, String> {
        self.create_layout_node_in_parent(layout, node, false)
    }
}
