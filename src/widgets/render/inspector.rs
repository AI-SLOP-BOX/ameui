use super::*;

impl WidgetRenderer {
    pub(in crate::widgets) fn inspector_ink_center(
        &mut self,
        node: &ViewNode,
        width: f32,
        height: f32,
        x: f32,
        y: f32,
    ) -> Option<Point> {
        use std::hash::{Hash, Hasher};

        let (text, font_size) = match &node.kind {
            ViewKind::Text(text) | ViewKind::SelectableText(text) => {
                (text.as_str(), self.theme.typography.body_size as f32)
            }
            ViewKind::Title(text) => (text.as_str(), self.theme.typography.title_size as f32),
            ViewKind::Caption(text) => (text.as_str(), self.theme.typography.caption_size as f32),
            ViewKind::TextSized { text, size, .. } => (text.as_str(), *size as f32),
            ViewKind::StyledText {
                text, size, role, ..
            } => (
                text.as_str(),
                size.map_or_else(
                    || match role {
                        crate::view::TextRole::Title => self.theme.typography.title_size as f32,
                        crate::view::TextRole::Caption => self.theme.typography.caption_size as f32,
                        crate::view::TextRole::Body | crate::view::TextRole::Accent => {
                            self.theme.typography.body_size as f32
                        }
                    },
                    |size| size as f32,
                ),
            ),
            _ => return None,
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        matches!(&node.kind, ViewKind::SelectableText(_)).hash(&mut hasher);
        font_size.to_bits().hash(&mut hasher);
        x.to_bits().hash(&mut hasher);
        y.to_bits().hash(&mut hasher);
        width.to_bits().hash(&mut hasher);
        height.to_bits().hash(&mut hasher);
        self.scale_factor.to_bits().hash(&mut hasher);
        self.font_family.hash(&mut hasher);
        format!("{:?}", self.layout_direction).hash(&mut hasher);
        for coefficient in self.paint_transform.as_coeffs() {
            coefficient.to_bits().hash(&mut hasher);
        }
        let signature = hasher.finish();

        if let Some(cache) = &self.inspector_ink_center_cache
            && cache.identity == node.identity
            && cache.signature == signature
        {
            return cache.center;
        }

        let scale = self.scale_factor.max(f32::MIN_POSITIVE);
        let center = self
            .diagnose_text_raster(node, [0.0, 0.0, width, height])
            .and_then(|diagnostic| diagnostic.ink_centroid_px)
            .map(|centroid| {
                self.paint_transform
                    * Point::new(
                        f64::from(x + centroid[0] / scale),
                        f64::from(y + centroid[1] / scale),
                    )
            });
        self.inspector_ink_center_cache = Some(InspectorInkCenterCache {
            identity: node.identity.clone(),
            signature,
            center,
        });
        center
    }

    pub(in crate::widgets) fn mark_inspector_overflows(
        &mut self,
        root: &ViewNode,
        layout: &LayoutTree,
    ) -> Result<(), String> {
        fn visit(
            renderer: &WidgetRenderer,
            layout: &LayoutTree,
            parent: &ViewNode,
            overflowing: &mut std::collections::HashSet<ViewId>,
        ) -> Result<(), String> {
            let parent_layout = renderer.layout_nodes.get(&parent.id).copied();
            let parent_box = parent_layout.map(|id| layout.layout(id)).transpose()?;
            let clips_content = matches!(
                parent.kind,
                ViewKind::ScrollView { .. } | ViewKind::HorizontalScrollView { .. }
            );
            for child in &parent.children {
                if !clips_content
                    && let (Some(parent_id), Some(parent_box), Some(child_id)) = (
                        parent_layout,
                        parent_box,
                        renderer.layout_nodes.get(&child.id).copied(),
                    )
                    && parent_id != child_id
                {
                    let child_box = layout.layout(child_id)?;
                    let overflows = child_box.location.x < -1.0
                        || child_box.location.y < -1.0
                        || child_box.location.x + child_box.size.width
                            > parent_box.size.width + 1.0
                        || child_box.location.y + child_box.size.height
                            > parent_box.size.height + 1.0;
                    if overflows {
                        overflowing.insert(child.id);
                    }
                }
                visit(renderer, layout, child, overflowing)?;
            }
            Ok(())
        }
        let mut overflowing = std::collections::HashSet::new();
        visit(self, layout, root, &mut overflowing)?;
        for node in &mut self.inspector_nodes {
            node.is_overflow = overflowing.contains(&node.id);
        }
        Ok(())
    }
}
