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
    pub fn world_to_screen(&self, wx: f32, wy: f32) -> [f32; 2] {
        [wx * self.zoom + self.pan_x, wy * self.zoom + self.pan_y]
    }

    pub fn screen_to_world(&self, sx: f32, sy: f32) -> [f32; 2] {
        let z = self.zoom.max(1e-5);
        [(sx - self.pan_x) / z, (sy - self.pan_y) / z]
    }

    /// Zooms by `factor` while keeping the world point under `(anchor_sx, anchor_sy)` fixed.
    pub fn zoom_at(&mut self, anchor_sx: f32, anchor_sy: f32, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let [wx, wy] = self.screen_to_world(anchor_sx, anchor_sy);
        self.zoom = (self.zoom * factor).clamp(self.min_zoom, self.max_zoom);
        self.pan_x = anchor_sx - wx * self.zoom;
        self.pan_y = anchor_sy - wy * self.zoom;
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
        let w = world_rect[2].max(1.0);
        let h = world_rect[3].max(1.0);
        let avail_w = (viewport[0] - 2.0 * margin).max(1.0);
        let avail_h = (viewport[1] - 2.0 * margin).max(1.0);
        self.zoom = (avail_w / w).min(avail_h / h).clamp(self.min_zoom, self.max_zoom);
        let cx = world_rect[0] + w * 0.5;
        let cy = world_rect[1] + h * 0.5;
        self.pan_x = viewport[0] * 0.5 - cx * self.zoom;
        self.pan_y = viewport[1] * 0.5 - cy * self.zoom;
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
}
