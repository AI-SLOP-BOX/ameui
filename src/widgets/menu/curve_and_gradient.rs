use super::*;

impl WidgetRenderer {
    pub(crate) fn curve_target_at(&self, x: f64, y: f64) -> Option<CurveEditorBounds> {
        self.curve_editor_bounds
            .iter()
            .rev()
            .find(|bounds| {
                let (lx, ly) =
                    crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                lx >= f64::from(bounds.x)
                    && ly >= f64::from(bounds.y)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
    }

    pub(crate) fn curve_plot(&self, bounds: &CurveEditorBounds) -> (f64, f64, f64, f64) {
        let (x, y, w, h) = crate::widgets::interaction_helpers::curve_plot_rect(
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
        );
        (f64::from(x), f64::from(y), f64::from(w), f64::from(h))
    }

    /// Applies the named easing preset bound to the curve editor the pointer
    /// landed on. Returns the node id and the preset's canonical JSON points
    /// so the caller can emit the same `CurveChange` notification.
    pub fn click_curve_preset(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let hit = self
            .curve_preset_bounds
            .iter()
            .rev()
            .find(|bounds| {
                let (lx, ly) =
                    crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                lx >= f64::from(bounds.x)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly >= f64::from(bounds.y)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })?
            .clone();
        let points = crate::view::easing_preset_points(hit.preset);
        let json = crate::view::format_curve_json(&points);
        if let Some(editor) = self
            .curve_editor_bounds
            .iter_mut()
            .find(|editor| editor.identity == hit.identity)
        {
            editor.points = points;
        }
        self.invalidate_paint_cache();
        Some((hit.id, json))
    }

    /// Starts a curve point drag when the pointer grabs a control point.
    pub fn begin_curve_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(target) = self.curve_target_at(x, y) else {
            return false;
        };
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let (plot_x, plot_y, plot_w, plot_h) = self.curve_plot(&target);
        let hit = target.points.iter().position(|point| {
            let px = plot_x + plot_w * f64::from(point.x);
            let py = plot_y + plot_h * (1.0 - f64::from(point.y));
            (lx - px).hypot(ly - py) <= 10.0
        });
        if let Some(point_index) = hit {
            self.active_curve_drag = Some((target.identity.clone(), point_index));
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    /// Continues a curve point drag, returning the updated JSON string.
    pub fn update_curve_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let (identity, point_index) = self.active_curve_drag.as_ref()?;
        let bounds = self
            .curve_editor_bounds
            .iter()
            .find(|bounds| &bounds.identity == identity)
            .cloned()?;
        let (plot_x, plot_y, plot_w, plot_h) = self.curve_plot(&bounds);
        let mut points = bounds.points.clone();
        let (current_x, is_first, is_last, min_x, max_x) = {
            let current = points.get(*point_index)?;
            (
                current.x,
                *point_index == 0,
                *point_index == points.len() - 1,
                points
                    .get(point_index.wrapping_sub(1))
                    .map_or(0.0, |point| point.x + 0.005),
                points
                    .get(*point_index + 1)
                    .map_or(1.0, |point| point.x - 0.005),
            )
        };
        if !plot_w.is_finite() || !plot_h.is_finite() || plot_w <= 0.0 || plot_h <= 0.0 {
            return None;
        }
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
        let mut next_x = (((lx - plot_x) / plot_w).clamp(0.0, 1.0)) as f32;
        let next_y = (1.0 - (((ly - plot_y) / plot_h).clamp(0.0, 1.0))) as f32;
        if !next_x.is_finite() || !next_y.is_finite() {
            return None;
        }
        // Endpoints pin to the domain edges; inner points stay between
        // their neighbors so the curve stays monotone in x.
        if is_first || is_last {
            next_x = current_x;
        } else if min_x <= max_x {
            next_x = next_x.clamp(min_x, max_x);
        } else {
            next_x = current_x;
        }
        let point = points.get_mut(*point_index)?;
        point.x = next_x;
        point.y = next_y;
        if let Some(target) = self
            .curve_editor_bounds
            .iter_mut()
            .find(|bounds| &bounds.identity == identity)
        {
            target.points = points.clone();
        }
        self.invalidate_paint_cache();
        let json = crate::view::format_curve_json(&points);
        Some((bounds.id, json))
    }

    /// Ends the curve point drag.
    pub fn end_curve_drag(&mut self) -> bool {
        self.active_curve_drag.take().is_some()
    }

    /// Inserts a control point at empty canvas positions with the
    /// spline-interpolated y, returning the updated JSON string.
    pub fn click_curve_canvas(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let target = self.curve_target_at(x, y)?;
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let (plot_x, plot_y, plot_w, plot_h) = self.curve_plot(&target);
        let hit = target.points.iter().any(|point| {
            let px = plot_x + plot_w * f64::from(point.x);
            let py = plot_y + plot_h * (1.0 - f64::from(point.y));
            (lx - px).hypot(ly - py) <= 10.0
        });
        if hit {
            return None;
        }
        if !plot_w.is_finite() || !plot_h.is_finite() || plot_w <= 0.0 || plot_h <= 0.0 {
            return None;
        }
        let x_fraction = (((lx - plot_x) / plot_w).clamp(0.0, 1.0)) as f32;
        if !x_fraction.is_finite() {
            return None;
        }
        // Endpoints pin the domain; only insert strictly inside.
        if x_fraction <= 0.005 || x_fraction >= 0.995 {
            return None;
        }
        // The clicked y wins; the spline smooths the result on paint.
        let mut points = target.points.clone();
        let insert_at = points
            .iter()
            .position(|point| point.x > x_fraction)
            .unwrap_or(points.len());
        let y_fraction = (1.0 - ((ly - plot_y) / plot_h).clamp(0.0, 1.0)) as f32;
        points.insert(
            insert_at,
            crate::view::CurvePoint::new(x_fraction, y_fraction),
        );
        if let Some(bounds) = self
            .curve_editor_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == target.identity)
        {
            bounds.points = points.clone();
        }
        self.invalidate_paint_cache();
        let json = crate::view::format_curve_json(&points);
        Some((target.id, json))
    }

    /// Starts a gradient stop drag when the pointer grabs a handle.
    pub fn begin_gradient_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(target) = self.gradient_target_at(x, y) else {
            return false;
        };
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let track_x = f64::from(target.x + 12.0);
        let track_w = f64::from((target.width - 24.0).max(1.0));
        let track_y = f64::from(target.y + (target.height - 24.0) / 2.0);
        let in_band = ly >= track_y - 8.0 && ly <= track_y + 24.0 + 8.0;
        if !in_band {
            return false;
        }
        let hit = target.stops.iter().position(|stop| {
            let handle_x = track_x + track_w * f64::from(stop.position / 100.0);
            (lx - handle_x).abs() <= 8.0
        });
        if let Some(stop_index) = hit {
            self.active_gradient_drag = Some((target.identity.clone(), stop_index));
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    pub(crate) fn gradient_target_at(&self, x: f64, y: f64) -> Option<GradientPickerBounds> {
        self.gradient_picker_bounds
            .iter()
            .rev()
            .find(|bounds| {
                let (lx, ly) =
                    crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                lx >= f64::from(bounds.x)
                    && ly >= f64::from(bounds.y)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
    }

    /// Continues a gradient stop drag, returning the updated CSS string.
    pub fn update_gradient_drag(&mut self, x: f64) -> Option<(ViewId, String)> {
        if !x.is_finite() {
            return None;
        }
        let (identity, stop_index) = self.active_gradient_drag.clone()?;
        let bounds = self
            .gradient_picker_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .cloned()?;
        let track_center_world = bounds.paint_transform
            * vello::kurbo::Point::new(
                f64::from(bounds.x + bounds.width * 0.5),
                f64::from(bounds.y + bounds.height * 0.5),
            );
        let (lx, _) = crate::widgets::hit_test::paint_local_point(
            bounds.paint_transform,
            x,
            track_center_world.y,
        );
        let track_x = f64::from(bounds.x + 12.0);
        let track_w = f64::from((bounds.width - 24.0).max(1.0));
        let position = (((lx - track_x) / track_w) * 100.0).clamp(0.0, 100.0) as f32;
        let dragged = stop_index;
        let selected_before = self.gradient_selected_stop.get(&identity).copied();
        let mut indexed: Vec<(usize, crate::view::GradientStop)> =
            bounds.stops.iter().cloned().enumerate().collect();
        let (_, stop) = indexed.get_mut(dragged)?;
        stop.position = position;
        // Keep the stop list sorted while preserving the dragged stop's identity
        // even when multiple stops share the same position.
        indexed.sort_by(|(_, a), (_, b)| a.position.total_cmp(&b.position));
        let new_index = indexed
            .iter()
            .position(|(orig, _)| *orig == dragged)
            .unwrap_or(dragged);
        let selected_after = selected_before.map(|selected| {
            indexed
                .iter()
                .position(|(orig, _)| *orig == selected)
                .unwrap_or(selected)
        });
        let stops: Vec<crate::view::GradientStop> =
            indexed.into_iter().map(|(_, stop)| stop).collect();
        if let Some(target) = self
            .gradient_picker_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == identity)
        {
            target.stops = stops.clone();
            self.active_gradient_drag = Some((identity.clone(), new_index));
        }
        if let Some(selected) = selected_after {
            self.gradient_selected_stop
                .insert(identity.clone(), selected);
        }
        self.invalidate_paint_cache();
        let css = crate::view::format_gradient_css(bounds.angle, &stops);
        Some((bounds.id, css))
    }

    /// Ends the gradient stop drag.
    pub fn end_gradient_drag(&mut self) -> bool {
        self.active_gradient_drag.take().is_some()
    }

    /// Inserts a stop at empty track positions with the interpolated color,
    /// returning the updated CSS string. Clicks on existing handles belong
    /// to drags and are rejected.
    pub fn click_gradient_track(&mut self, x: f64, y: f64) -> Option<(ViewId, String)> {
        let target = self.gradient_target_at(x, y)?;
        let (lx, ly) = crate::widgets::hit_test::paint_local_point(target.paint_transform, x, y);
        let track_x = f64::from(target.x + 12.0);
        let track_w = f64::from((target.width - 24.0).max(1.0));
        let track_y = f64::from(target.y + (target.height - 24.0) / 2.0);
        if ly < track_y || ly > track_y + 24.0 {
            return None;
        }
        let hit = target.stops.iter().any(|stop| {
            let handle_x = track_x + track_w * f64::from(stop.position / 100.0);
            (lx - handle_x).abs() <= 8.0
        });
        if hit {
            return None;
        }
        let position = (((lx - track_x) / track_w) * 100.0).clamp(0.0, 100.0) as f32;
        let mut stops = target.stops.clone();
        let color = {
            let t = f64::from(position) / 100.0;
            let color = crate::widgets::gradient_color_at(&stops, t);
            let rgba = color.to_rgba8();
            if rgba.a == 255 {
                crate::view::rgb_to_hex([rgba.r, rgba.g, rgba.b])
            } else {
                format!("#{:02X}{:02X}{:02X}{:02X}", rgba.r, rgba.g, rgba.b, rgba.a)
            }
        };
        let selected_before = self
            .gradient_selected_stop
            .get(&target.identity)
            .copied()
            .filter(|selected| *selected < stops.len());
        let mut indexed: Vec<(usize, crate::view::GradientStop)> =
            stops.iter().cloned().enumerate().collect();
        indexed.push((stops.len(), crate::view::GradientStop::new(position, color)));
        indexed.sort_by(|(_, a), (_, b)| a.position.total_cmp(&b.position));
        if let Some(selected) = selected_before {
            let moved = indexed
                .iter()
                .position(|(original, _)| *original == selected)
                .unwrap_or(selected);
            self.gradient_selected_stop
                .insert(target.identity.clone(), moved);
        }
        let stops: Vec<crate::view::GradientStop> =
            indexed.into_iter().map(|(_, stop)| stop).collect();
        if let Some(bounds) = self
            .gradient_picker_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == target.identity)
        {
            bounds.stops = stops.clone();
        }
        self.invalidate_paint_cache();
        let css = crate::view::format_gradient_css(target.angle, &stops);
        Some((target.id, css))
    }
}

#[cfg(test)]
mod curve_drag_tests {
    use super::CurveEditorBounds;
    use crate::view::{CurvePoint, NodePath, ViewId};
    use crate::widgets::WidgetRenderer;

    #[test]
    fn update_curve_drag_does_not_panic_when_neighbors_are_closer_than_margin() {
        let mut renderer = WidgetRenderer::new();
        let identity = NodePath::default();
        renderer.curve_editor_bounds.push(CurveEditorBounds {
            id: ViewId(1),
            identity: identity.clone(),
            points: vec![
                CurvePoint::new(0.0, 0.0),
                CurvePoint::new(0.500, 0.3),
                CurvePoint::new(0.502, 0.5),
                CurvePoint::new(0.504, 0.7),
                CurvePoint::new(1.0, 1.0),
            ],
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        renderer.active_curve_drag = Some((identity, 2));
        let updated = renderer.update_curve_drag(120.0, 80.0);
        assert!(updated.is_some());
        assert!(renderer.update_curve_drag(f64::NAN, 80.0).is_none());
    }

    #[test]
    fn update_gradient_drag_tracks_dragged_stop_when_positions_collide() {
        use super::GradientPickerBounds;
        use crate::view::GradientStop;

        let mut renderer = WidgetRenderer::new();
        let identity = NodePath::default();
        renderer.gradient_picker_bounds.push(GradientPickerBounds {
            id: ViewId(2),
            identity: identity.clone(),
            angle: 90,
            stops: vec![
                GradientStop::new(50.0, "#ff0000"),
                GradientStop::new(50.0, "#0000ff"),
            ],
            x: 0.0,
            y: 0.0,
            width: 124.0,
            height: 56.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        // Drag the second stop (#0000ff) to 50.0 -> index must stay 1, not hijack index 0.
        renderer.active_gradient_drag = Some((identity.clone(), 1));
        let (_, css) = renderer.update_gradient_drag(62.0).expect("drag update");
        assert!(css.contains("#ff0000") && css.contains("#0000ff"));
        assert_eq!(renderer.active_gradient_drag, Some((identity, 1)));
    }
}
