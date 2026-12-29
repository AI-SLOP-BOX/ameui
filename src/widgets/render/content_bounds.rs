use super::*;

impl WidgetRenderer {
    pub fn content_bottom(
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
                | ViewKind::HorizontalVirtualList { .. }
        ) {
            return Ok(bottom);
        }

        node.children
            .iter()
            .try_fold(bottom, |current_bottom, child| {
                Ok(current_bottom.max(self.content_bottom(layout, child, y)?))
            })
    }

    pub fn content_left(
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
        if matches!(
            node.kind,
            ViewKind::ScrollView { .. }
                | ViewKind::HorizontalScrollView { .. }
                | ViewKind::VirtualList { .. }
                | ViewKind::HorizontalVirtualList { .. }
        ) {
            return Ok(x);
        }
        node.children.iter().try_fold(x, |current, child| {
            Ok(current.min(self.content_left(layout, child, x)?))
        })
    }

    pub fn content_right(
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
                | ViewKind::HorizontalVirtualList { .. }
        ) {
            return Ok(right);
        }
        node.children.iter().try_fold(right, |current, child| {
            Ok(current.max(self.content_right(layout, child, x)?))
        })
    }
}
