use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::widgets) struct TooltipBubbleMetrics {
    pub(in crate::widgets) width: f32,
    pub(in crate::widgets) height: f32,
    pub(in crate::widgets) text_height: f32,
}

impl WidgetRenderer {
    pub(in crate::widgets) fn tooltip_bubble_metrics(
        &mut self,
        text: &str,
        font_size: f32,
        viewport_height: u32,
    ) -> TooltipBubbleMetrics {
        let (text_width, _) = self.measure_text(text, font_size);
        let width = (text_width + 20.0).clamp(96.0, 320.0);
        let content_width = (width - 20.0).max(1.0);
        // Measure after width clamping: using the unwrapped height here lets
        // long tooltip text paint outside its bubble after WordOrGlyph wraps.
        let (_, wrapped_text_height) = self.measure_text_wrapped(text, font_size, content_width);
        let max_height = (viewport_height as f32 - 8.0).max(24.0);
        let height = (wrapped_text_height + 14.0).min(max_height);
        TooltipBubbleMetrics {
            width,
            height,
            text_height: (height - 14.0).max(1.0),
        }
    }

    pub(in crate::widgets) fn paint_tooltip_bubble(
        &mut self,
        scene: &mut Scene,
        text: &str,
        anchor: [f32; 4],
        viewport: crate::app::Viewport,
        theme: &Theme,
    ) {
        let [anchor_x, anchor_y, anchor_width, anchor_height] = anchor;
        let font_size = theme.typography.caption_size as f32;
        let metrics = self.tooltip_bubble_metrics(text, font_size, viewport.height);
        let bubble_width = metrics.width;
        let bubble_height = metrics.height;
        let max_x = (viewport.width as f32 - bubble_width - 4.0).max(4.0);
        let bubble_x = (anchor_x + (anchor_width - bubble_width) * 0.5).clamp(4.0, max_x);
        let preferred_y = if anchor_y >= bubble_height + 8.0 {
            anchor_y - bubble_height - 8.0
        } else {
            anchor_y + anchor_height + 8.0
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
            text,
            bubble_x + 10.0,
            bubble_y + 7.0,
            bubble_width - 20.0,
            metrics.text_height,
            font_size,
            theme.text,
            Wrap::WordOrGlyph,
        );
    }

    pub(in crate::widgets) fn paint_visible_generic_tooltip(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport: crate::app::Viewport,
    ) {
        let Some(identity) = self.visible_tooltip.as_ref() else {
            return;
        };
        let Some(bounds) = self
            .tooltip_bounds
            .iter()
            .rev()
            .find(|bounds| &bounds.identity == identity)
            .cloned()
        else {
            return;
        };
        self.paint_tooltip_bubble(
            scene,
            &bounds.text,
            [bounds.x, bounds.y, bounds.width, bounds.height],
            viewport,
            theme,
        );
    }

    pub(in crate::widgets) fn paint_notification_toasts(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport: crate::app::Viewport,
    ) {
        let mut top = 42.0_f32;
        let right = (viewport.width as f32 - 20.0).max(20.0);
        let now = Instant::now();
        let mut toasts = self
            .toast_bounds
            .iter()
            .filter(|toast| {
                self.active_toasts
                    .get(&toast.identity)
                    .is_some_and(|active| active.expires_at > now)
            })
            .map(|toast| (toast.message.clone(), toast.is_error))
            .collect::<Vec<_>>();
        toasts.extend(
            self.global_toasts
                .iter()
                .filter(|toast| toast.expires_at > now)
                .map(|toast| (toast.message.clone(), toast.is_error)),
        );
        for (message, is_error) in toasts.into_iter().rev().take(4) {
            let width = self
                .measure_text(&message, theme.typography.body_size as f32)
                .0
                .clamp(160.0, 360.0)
                + 36.0;
            let width = width.min((viewport.width as f32 - 32.0).max(1.0));
            let text_height = self
                .measure_text(&message, theme.typography.body_size as f32)
                .1
                .max(theme.typography.body_size as f32);
            let height = (text_height + 24.0).clamp(52.0, 92.0);
            let left = (right - width).max(16.0);
            let card = RoundedRect::new(
                f64::from(left),
                f64::from(top),
                f64::from(left + width),
                f64::from(top + height),
                12.0,
            );
            let shadow = RoundedRect::new(
                f64::from(left + 1.0),
                f64::from(top + 3.0),
                f64::from(left + width + 1.0),
                f64::from(top + height + 3.0),
                12.0,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgba8(0, 0, 0, 70),
                None,
                &shadow,
            );
            scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &card);
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                theme.surface_border,
                None,
                &card,
            );
            let accent = if is_error {
                theme.destructive_button
            } else {
                theme.accent
            };
            let accent_bar = RoundedRect::new(
                f64::from(left),
                f64::from(top + 10.0),
                f64::from(left + 3.0),
                f64::from(top + height - 10.0),
                1.5,
            );
            scene.fill(Fill::NonZero, Affine::IDENTITY, accent, None, &accent_bar);
            self.draw_text(
                scene,
                &message,
                left + 16.0,
                top + 10.0,
                (width - 28.0).max(1.0),
                (height - 16.0).max(1.0),
                theme.typography.body_size as f32,
                theme.text,
                Wrap::WordOrGlyph,
            );
            top += height + 10.0;
        }
    }

    pub(in crate::widgets) fn draw_pointer_drag_ghost(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
    ) {
        let Some((source_width, source_height, current_x, current_y, payload)) = self
            .pending_pointer_drag
            .as_ref()
            .filter(|drag| drag.active && !drag.suspended)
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
            14.0,
            self.theme.text,
            Wrap::WordOrGlyph,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn paint_portal_layers(
        &mut self,
        scene: &mut Scene,
        layout: &LayoutTree,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        viewport: crate::app::Viewport,
        canvas_painter: &mut dyn FnMut(&str, &mut Scene, crate::app::CanvasBounds),
    ) -> Result<(), String> {
        let safe_left = self.viewport_insets.left as f32;
        let safe_top = self.viewport_insets.top as f32 + 28.0;
        let safe_right = (viewport.width as f32 - self.viewport_insets.right as f32).max(safe_left);
        let safe_bottom =
            (viewport.height as f32 - self.viewport_insets.bottom as f32).max(safe_top);
        let portals = self.portal_layers.clone();
        for (portal, _layer_id) in portals {
            let ViewKind::Portal {
                anchor_id,
                placement,
            } = portal.kind
            else {
                continue;
            };
            let Some(anchor) = self.portal_anchor_bounds.get(&anchor_id).copied() else {
                continue;
            };
            let Some(child) = portal.children.first() else {
                continue;
            };
            let child_layout_id = *self
                .layout_nodes
                .get(&child.id)
                .ok_or_else(|| format!("missing portal child layout for {:?}", child.id))?;
            let child_layout = layout.layout(child_layout_id)?;
            let width = child_layout
                .size
                .width
                .min((safe_right - safe_left).max(0.0));
            let height = child_layout
                .size
                .height
                .min((safe_bottom - safe_top).max(0.0));
            let anchor_right = anchor[0] + anchor[2];
            let anchor_bottom = anchor[1] + anchor[3];
            let placement = match (placement, self.layout_direction) {
                (crate::view::PortalPlacement::Start, crate::app::LayoutDirection::RightToLeft) => {
                    crate::view::PortalPlacement::End
                }
                (crate::view::PortalPlacement::End, crate::app::LayoutDirection::RightToLeft) => {
                    crate::view::PortalPlacement::Start
                }
                (placement, _) => placement,
            };
            let (mut x, mut y) = match placement {
                crate::view::PortalPlacement::Below => (anchor[0], anchor_bottom),
                crate::view::PortalPlacement::Above => (anchor[0], anchor[1] - height),
                crate::view::PortalPlacement::Start => (anchor[0] - width, anchor[1]),
                crate::view::PortalPlacement::End => (anchor_right, anchor[1]),
            };
            match placement {
                crate::view::PortalPlacement::Below
                    if y + height > safe_bottom && anchor[1] - height >= safe_top =>
                {
                    y = anchor[1] - height;
                }
                crate::view::PortalPlacement::Above
                    if y < safe_top && anchor_bottom + height <= safe_bottom =>
                {
                    y = anchor_bottom;
                }
                crate::view::PortalPlacement::Start
                    if x < safe_left && anchor_right + width <= safe_right =>
                {
                    x = anchor_right;
                }
                crate::view::PortalPlacement::End
                    if x + width > safe_right && anchor[0] - width >= safe_left =>
                {
                    x = anchor[0] - width;
                }
                _ => {}
            }
            x = x.clamp(safe_left, (safe_right - width).max(safe_left));
            y = y.clamp(safe_top, (safe_bottom - height).max(safe_top));
            let client_clip = Rect::new(
                f64::from(safe_left),
                f64::from(safe_top),
                f64::from(safe_right),
                f64::from(safe_bottom),
            );
            scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &client_clip);
            self.active_clips.push(super::ClipBounds {
                x: safe_left,
                y: safe_top,
                width: safe_right - safe_left,
                height: safe_bottom - safe_top,
            });
            let paint_result = self.paint_node(
                scene,
                layout,
                child,
                states,
                theme,
                assets,
                state_context,
                x - child_layout.location.x,
                y - child_layout.location.y,
                canvas_painter,
            );
            self.active_clips.pop();
            scene.pop_layer();
            paint_result?;
        }
        Ok(())
    }
}
