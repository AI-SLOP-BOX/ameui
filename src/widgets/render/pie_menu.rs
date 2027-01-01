//! REQ-459: Vello paint path for the radial `PieMenu` widget.
//!
//! The pure geometry lives in `crate::widgets::pie_menu`. This file only maps
//! the laid-out box onto even sectors, draws item labels, and registers the
//! painted bounds so pointer flick selection can hit-test the same geometry.

use super::*;
use crate::widgets::pie_menu::{PieMenuBounds, pie_item_angles, pie_item_position};
use std::f32::consts::TAU;
use vello::kurbo::BezPath;
use vello::peniko::Fill;

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_pie_menu(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        theme: &Theme,
    ) -> Result<(), String> {
        let ViewKind::PieMenu {
            items,
            radius,
            cancel_threshold,
            action_id,
        } = &node.kind
        else {
            return Ok(());
        };
        let width = bounds.size.width;
        let height = bounds.size.height;
        if !x.is_finite() || !y.is_finite() || !width.is_finite() || !height.is_finite() {
            return Ok(());
        }
        let n = items.len();
        if n == 0 {
            return Ok(());
        }
        let cx = x + width * 0.5;
        let cy = y + height * 0.5;
        let radius = if radius.is_finite() { *radius } else { 96.0 };
        let cancel_threshold = if cancel_threshold.is_finite() {
            *cancel_threshold
        } else {
            12.0
        };
        let r = (radius.min(width * 0.5).min(height * 0.5)).max(1.0);
        let angles = pie_item_angles(n);
        let step = TAU / n as f32;
        let half = step * 0.5;
        let active_index = self.pie_menu_active_index(&node.identity);
        for (index, angle) in angles.iter().copied().enumerate() {
            let a0 = angle - half;
            let a1 = angle + half;
            let mut wedge = BezPath::new();
            wedge.move_to((f64::from(cx), f64::from(cy)));
            let segments = 16usize;
            for step_index in 0..=segments {
                let t = step_index as f32 / segments as f32;
                let sample = a0 + (a1 - a0) * t;
                let (px, py) = pie_item_position(cx, cy, r, sample);
                wedge.line_to((f64::from(px), f64::from(py)));
            }
            wedge.close_path();
            let active = active_index == Some(index);
            let fill = if active {
                theme.accent
            } else {
                theme.input_background
            };
            scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &wedge);
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                theme.surface_border,
                None,
                &wedge,
            );
            let (lx, ly) = pie_item_position(cx, cy, r * 0.62, angle);
            let font_size = (theme.body_font_size * 0.78).max(8.0);
            let (tw, th) = self.measure_text(&items[index], font_size);
            let color = if active {
                theme.accent_text
            } else {
                theme.text
            };
            self.draw_text(
                scene,
                &items[index],
                lx - tw * 0.5,
                ly - th * 0.5,
                tw.max(1.0) + 4.0,
                th.max(1.0) + 2.0,
                font_size,
                color,
                Wrap::None,
            );
        }
        // Center hub masks the wedge tips and gives a stable press target.
        let hub = vello::kurbo::Circle::new((f64::from(cx), f64::from(cy)), f64::from(r * 0.18));
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &hub);
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &hub,
        );
        if let Some(index) = active_index
            && let Some(angle) = angles.get(index).copied()
        {
            let (tx, ty) = pie_item_position(cx, cy, r * 0.86, angle);
            let mut handle = BezPath::new();
            handle.move_to((f64::from(cx), f64::from(cy)));
            handle.line_to((f64::from(tx), f64::from(ty)));
            scene.stroke(
                &vello::kurbo::Stroke::new(2.5),
                Affine::IDENTITY,
                theme.accent,
                None,
                &handle,
            );
            let dot = vello::kurbo::Circle::new((f64::from(tx), f64::from(ty)), 4.0);
            scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &dot);
        }
        if !self.preserve_interaction_metadata {
            self.register_pie_menu_bounds(PieMenuBounds {
                id: node.id,
                identity: node.identity.clone(),
                items: items.clone(),
                x,
                y,
                width,
                height,
                radius: r,
                cancel_threshold,
                action_id: action_id.clone(),
                clips: self.active_clips.clone(),
                paint_transform: self.paint_transform,
            });
        }
        Ok(())
    }
}
