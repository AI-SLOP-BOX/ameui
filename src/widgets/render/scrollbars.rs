use super::super::*;

#[cfg(test)]
pub(crate) fn scrollbar_paint_spec(idle_ms: Option<u64>, hovered: bool) -> (f32, f32, f32) {
    scrollbar_paint_spec_with(idle_ms, hovered, crate::view::ScrollbarVisibility::Auto)
}

pub(crate) fn scrollbar_paint_spec_with(
    idle_ms: Option<u64>,
    hovered: bool,
    visibility: crate::view::ScrollbarVisibility,
) -> (f32, f32, f32) {
    if visibility == crate::view::ScrollbarVisibility::Never {
        return (0.0, 0.0, 0.0);
    }
    let style = crate::oklch::ScrollbarStyle::default();
    let opacity = match visibility {
        crate::view::ScrollbarVisibility::Never => 0.0,
        crate::view::ScrollbarVisibility::Always => {
            if hovered {
                0.9
            } else {
                0.55
            }
        }
        crate::view::ScrollbarVisibility::Auto => {
            if hovered {
                crate::oklch::scrollbar_opacity_with(0, &style)
            } else if let Some(ms) = idle_ms {
                crate::oklch::scrollbar_opacity_with(ms, &style)
            } else {
                // Resting affordance for never-scrolled overflowing views (#113).
                0.22
            }
        }
    };
    let thickness = if hovered {
        style.thickness_when_hovered() * 0.5
    } else {
        (style.thickness * 0.25).max(2.0)
    };
    let radius = style.effective_radius().min(thickness * 0.5);
    (opacity, thickness, radius)
}

impl WidgetRenderer {
    fn scrollbar_idle_ms(&self) -> Option<u64> {
        self.last_scroll_event
            .map(|instant| instant.elapsed().as_millis() as u64)
    }

    pub(super) fn paint_horizontal_scrollbar_with(
        &self,
        scene: &mut Scene,
        theme: &Theme,
        thumb_left: f32,
        thumb_bottom: f32,
        thumb_width: f32,
        visibility: crate::view::ScrollbarVisibility,
    ) {
        let hovered = self
            .active_scrollbar
            .as_ref()
            .is_some_and(|active| active.horizontal)
            || self.pointer_position.is_some_and(|(px, py)| {
                px >= f64::from(thumb_left - 4.0)
                    && px <= f64::from(thumb_left + thumb_width + 4.0)
                    && py >= f64::from(thumb_bottom - 14.0)
                    && py <= f64::from(thumb_bottom + 4.0)
            });
        let (opacity, thickness, radius) =
            scrollbar_paint_spec_with(self.scrollbar_idle_ms(), hovered, visibility);
        if opacity <= 0.001 {
            return;
        }
        let thumb = RoundedRect::new(
            f64::from(thumb_left),
            f64::from(thumb_bottom - thickness),
            f64::from(thumb_left + thumb_width),
            f64::from(thumb_bottom),
            f64::from(radius),
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.secondary_text.with_alpha((opacity * 0.55).min(1.0)),
            None,
            &thumb,
        );
    }

    pub(crate) fn vertical_scrollbar_edge_x(&self, x: f32, width: f32) -> f32 {
        match self.physical_edge(crate::rtl_layout::LogicalEdge::End) {
            crate::rtl_layout::PhysicalEdge::Left => x + 2.0,
            _ => x + width - 2.0,
        }
    }

    pub(super) fn paint_vertical_scrollbar_with(
        &self,
        scene: &mut Scene,
        theme: &Theme,
        thumb_edge: f32,
        thumb_top: f32,
        thumb_height: f32,
        visibility: crate::view::ScrollbarVisibility,
    ) {
        let rtl = self.text_direction.is_rtl();
        let hovered = self
            .active_scrollbar
            .as_ref()
            .is_some_and(|active| !active.horizontal)
            || self.pointer_position.is_some_and(|(px, py)| {
                let (strip_left, strip_right) = if rtl {
                    (thumb_edge - 4.0, thumb_edge + 14.0)
                } else {
                    (thumb_edge - 14.0, thumb_edge + 4.0)
                };
                px >= f64::from(strip_left)
                    && px <= f64::from(strip_right)
                    && py >= f64::from(thumb_top - 4.0)
                    && py <= f64::from(thumb_top + thumb_height + 4.0)
            });
        let (opacity, thickness, radius) =
            scrollbar_paint_spec_with(self.scrollbar_idle_ms(), hovered, visibility);
        if opacity <= 0.001 {
            return;
        }
        let (thumb_left, thumb_right) = if rtl {
            (thumb_edge, thumb_edge + thickness)
        } else {
            (thumb_edge - thickness, thumb_edge)
        };
        let thumb = RoundedRect::new(
            f64::from(thumb_left),
            f64::from(thumb_top),
            f64::from(thumb_right),
            f64::from(thumb_top + thumb_height),
            f64::from(radius),
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.secondary_text.with_alpha((opacity * 0.55).min(1.0)),
            None,
            &thumb,
        );
    }

    pub(super) fn collect_scroll_anchor_rows(
        &self,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
    ) -> Vec<crate::caret_scroll::AnchorRow> {
        let items: &[ViewNode] =
            if node.children.len() == 1 && !node.children[0].children.is_empty() {
                &node.children[0].children
            } else {
                &node.children
            };
        let mut boxes = Vec::with_capacity(items.len());
        for child in items {
            if let Some(&layout_node) = self.layout_nodes.get(&child.id)
                && let Ok(b) = layout.layout(layout_node)
            {
                boxes.push((&child.identity, b.location.y, b.size.height));
            }
        }
        let mut rows = Vec::with_capacity(boxes.len());
        for i in 0..boxes.len() {
            let (identity, y_start, height) = boxes[i];
            let span = if let Some((_, next_y, _)) = boxes.get(i + 1) {
                (*next_y - y_start).max(height).max(0.0)
            } else {
                height.max(0.0)
            };
            rows.push(crate::caret_scroll::AnchorRow::new(
                format!("{identity:?}"),
                f64::from(span),
            ));
        }
        rows
    }

    pub(super) fn resolve_scroll_anchor_offset(
        &self,
        scroll_id: &crate::view::NodePath,
        rows: &[crate::caret_scroll::AnchorRow],
        current_offset: f32,
    ) -> f32 {
        if current_offset <= 0.0 || rows.is_empty() {
            return current_offset;
        }
        let Some((anchor, last_offset)) = self.scroll_anchors.get(scroll_id) else {
            return current_offset;
        };
        if (current_offset - *last_offset).abs() > 0.5 {
            return current_offset;
        }
        anchor
            .resolve(rows)
            .map(|resolved| resolved as f32)
            .unwrap_or(current_offset)
    }

    pub(super) fn capture_scroll_anchor(
        &mut self,
        scroll_id: &crate::view::NodePath,
        rows: &[crate::caret_scroll::AnchorRow],
        current_offset: f32,
    ) {
        if rows.is_empty() {
            self.scroll_anchors.remove(scroll_id);
            return;
        }
        if let Some(anchor) =
            crate::caret_scroll::ScrollAnchor::capture(rows, f64::from(current_offset))
        {
            self.scroll_anchors
                .insert(scroll_id.clone(), (anchor, current_offset));
        }
    }
}

#[cfg(test)]
mod scroll_wiring_tests {
    use super::*;

    #[test]
    fn scrollbar_paint_spec_fades_on_idle_and_expands_on_hover() {
        let (active_op, active_w, _) = scrollbar_paint_spec(Some(0), false);
        let (mid_op, _, _) = scrollbar_paint_spec(Some(700), false);
        let (idle_op, _, _) = scrollbar_paint_spec(Some(2000), false);
        let (hover_op, hover_w, _) = scrollbar_paint_spec(Some(2000), true);

        assert!(active_op > mid_op && mid_op > idle_op);
        assert_eq!(idle_op, 0.0);
        assert_eq!(hover_op, active_op);
        assert!(hover_w > active_w);
    }

    #[test]
    fn scroll_anchor_preserves_offset_across_top_insertion() {
        let mut renderer = WidgetRenderer::new();
        let scroll_id = crate::view::NodePath::default();
        let before = vec![
            crate::caret_scroll::AnchorRow::new("row-1", 40.0),
            crate::caret_scroll::AnchorRow::new("row-2", 40.0),
            crate::caret_scroll::AnchorRow::new("row-3", 40.0),
        ];
        renderer.capture_scroll_anchor(&scroll_id, &before, 50.0);

        let after = vec![
            crate::caret_scroll::AnchorRow::new("row-0", 30.0),
            crate::caret_scroll::AnchorRow::new("row-1", 40.0),
            crate::caret_scroll::AnchorRow::new("row-2", 40.0),
            crate::caret_scroll::AnchorRow::new("row-3", 40.0),
        ];
        let resolved = renderer.resolve_scroll_anchor_offset(&scroll_id, &after, 50.0);
        assert!((resolved - 80.0).abs() < 0.01, "resolved = {resolved}");
    }
}
