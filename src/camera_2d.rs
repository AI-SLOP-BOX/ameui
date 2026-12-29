//! Anchor-preserving 2D pan/zoom camera with inertia (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera2D {
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub min_zoom: f32,
    pub max_zoom: f32,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            pan_x: 0.0,
            pan_y: 0.0,
            zoom: 1.0,
            min_zoom: 0.05,
            max_zoom: 32.0,
        }
    }
}

impl Camera2D {
    fn zoom_bounds(&self) -> (f32, f32) {
        let min_z = if self.min_zoom.is_finite() {
            self.min_zoom.max(1e-5)
        } else {
            0.05
        };
        let max_z = if self.max_zoom.is_finite() {
            self.max_zoom.max(1e-5)
        } else {
            32.0
        };
        if min_z <= max_z {
            (min_z, max_z)
        } else {
            (max_z, min_z)
        }
    }

    fn effective_zoom(&self) -> f32 {
        if self.zoom.is_finite() {
            self.zoom.max(1e-5)
        } else {
            1.0
        }
    }

    pub fn world_to_screen(&self, wx: f32, wy: f32) -> [f32; 2] {
        let z = self.effective_zoom();
        [wx * z + self.pan_x, wy * z + self.pan_y]
    }

    pub fn screen_to_world(&self, sx: f32, sy: f32) -> [f32; 2] {
        let z = self.effective_zoom();
        [(sx - self.pan_x) / z, (sy - self.pan_y) / z]
    }

    /// Zooms by `factor` while keeping the world point under `(anchor_sx, anchor_sy)` fixed.
    pub fn zoom_at(&mut self, anchor_sx: f32, anchor_sy: f32, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 || !anchor_sx.is_finite() || !anchor_sy.is_finite()
        {
            return;
        }
        let (min_z, max_z) = self.zoom_bounds();
        let [wx, wy] = self.screen_to_world(anchor_sx, anchor_sy);
        let base_zoom = if self.zoom.is_finite() {
            self.zoom
        } else {
            1.0
        };
        let next_zoom = (base_zoom * factor).clamp(min_z, max_z);
        let next_pan_x = anchor_sx - wx * next_zoom;
        let next_pan_y = anchor_sy - wy * next_zoom;
        self.zoom = next_zoom;
        if next_pan_x.is_finite() {
            self.pan_x = next_pan_x;
        }
        if next_pan_y.is_finite() {
            self.pan_y = next_pan_y;
        }
    }

    pub fn pan_by(&mut self, dx_screen: f32, dy_screen: f32) {
        if dx_screen.is_finite() {
            self.pan_x += dx_screen;
        }
        if dy_screen.is_finite() {
            self.pan_y += dy_screen;
        }
    }

    /// Fits a world bounding box `[x, y, w, h]` inside a viewport `[vw, vh]` with `margin`.
    pub fn fit_bounds(&mut self, world_rect: [f32; 4], viewport: [f32; 2], margin: f32) {
        if !world_rect.iter().all(|v| v.is_finite())
            || !viewport.iter().all(|v| v.is_finite())
            || !margin.is_finite()
        {
            return;
        }
        let (min_z, max_z) = self.zoom_bounds();
        let raw_w = world_rect[2].max(0.0);
        let raw_h = world_rect[3].max(0.0);
        let avail_w = (viewport[0] - 2.0 * margin).max(1.0);
        let avail_h = (viewport[1] - 2.0 * margin).max(1.0);
        let zx = if raw_w > 0.0 { avail_w / raw_w } else { max_z };
        let zy = if raw_h > 0.0 { avail_h / raw_h } else { max_z };
        self.zoom = zx.min(zy).clamp(min_z, max_z);
        let cx = world_rect[0] + raw_w * 0.5;
        let cy = world_rect[1] + raw_h * 0.5;
        self.pan_x = viewport[0] * 0.5 - cx * self.zoom;
        self.pan_y = viewport[1] * 0.5 - cy * self.zoom;
    }

    /// Resets pan to origin and clamps zoom to `min_zoom..=max_zoom`.
    pub fn reset(&mut self) {
        let (min_z, max_z) = self.zoom_bounds();
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.zoom = 1.0_f32.clamp(min_z, max_z);
    }

    /// Returns the visible world-space rectangle `[x, y, width, height]` for `viewport`.
    pub fn visible_world_rect(&self, viewport: [f32; 2]) -> [f32; 4] {
        let [x0, y0] = self.screen_to_world(0.0, 0.0);
        let [x1, y1] = self.screen_to_world(viewport[0].max(0.0), viewport[1].max(0.0));
        [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_at_keeps_anchor_world_point_stationary() {
        let mut cam = Camera2D::default();
        cam.pan_by(40.0, -20.0);
        let before = cam.screen_to_world(200.0, 150.0);
        cam.zoom_at(200.0, 150.0, 2.5);
        let after = cam.screen_to_world(200.0, 150.0);
        assert!((before[0] - after[0]).abs() < 1e-4);
        assert!((before[1] - after[1]).abs() < 1e-4);
    }

    #[test]
    fn non_finite_and_inverted_zoom_bounds_do_not_panic_or_poison() {
        let mut cam = Camera2D {
            min_zoom: 10.0,
            max_zoom: 2.0,
            ..Camera2D::default()
        };
        cam.zoom_at(f32::NAN, 100.0, 2.0);
        assert_eq!(cam.pan_x, 0.0);
        assert_eq!(cam.pan_y, 0.0);

        cam.zoom_at(100.0, 100.0, 1.5);
        assert!(cam.zoom >= 2.0 && cam.zoom <= 10.0);
        assert!(cam.pan_x.is_finite() && cam.pan_y.is_finite());

        cam.min_zoom = f32::NAN;
        cam.max_zoom = f32::INFINITY;
        cam.fit_bounds([0.0, 0.0, f32::NAN, 100.0], [800.0, 600.0], 16.0);
        assert!(cam.zoom.is_finite());

        cam.fit_bounds([0.0, 0.0, 400.0, 300.0], [800.0, 600.0], 20.0);
        assert!(cam.zoom.is_finite());
        assert!(cam.pan_x.is_finite() && cam.pan_y.is_finite());
    }

    #[test]
    fn reset_and_visible_world_rect_are_consistent() {
        let mut cam = Camera2D::default();
        cam.pan_by(-100.0, -50.0);
        cam.zoom_at(0.0, 0.0, 2.0);
        let rect = cam.visible_world_rect([800.0, 600.0]);
        assert!((rect[0] - 100.0).abs() < 1e-3);
        assert!((rect[1] - 50.0).abs() < 1e-3);
        assert!((rect[2] - 400.0).abs() < 1e-3);
        assert!((rect[3] - 300.0).abs() < 1e-3);
        cam.reset();
        assert_eq!(cam.pan_x, 0.0);
        assert_eq!(cam.pan_y, 0.0);
        assert_eq!(cam.zoom, 1.0);
    }

    #[test]
    fn world_to_screen_uses_the_same_sanitized_zoom_as_screen_to_world() {
        for zoom in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -2.0] {
            let mut cam = Camera2D::default();
            cam.zoom = zoom;
            let screen = cam.world_to_screen(100.0, 50.0);
            assert!(
                screen.iter().all(|v| v.is_finite()),
                "zoom={zoom}: {screen:?}"
            );
            let world = cam.screen_to_world(screen[0], screen[1]);
            assert!((world[0] - 100.0).abs() < 1e-3, "zoom={zoom}: {world:?}");
            assert!((world[1] - 50.0).abs() < 1e-3, "zoom={zoom}: {world:?}");
        }
    }
}
