use super::{ClipRect, FfiCanvas};

impl FfiCanvas {
    pub(super) fn fill_rect(
        &mut self,
        clip: ClipRect,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        src: [u8; 4],
    ) {
        if ![x, y, w, h].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let x0 = (x.floor() as i32).max(clip.x0);
        let y0 = (y.floor() as i32).max(clip.y0);
        let x1 = ((x + w).ceil() as i32).min(clip.x1);
        let y1 = ((y + h).ceil() as i32).min(clip.y1);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend_pixel(px, py, clip, src);
            }
        }
    }

    pub(super) fn stroke_rect(
        &mut self,
        clip: ClipRect,
        rect: [f32; 4],
        thickness: f32,
        src: [u8; 4],
    ) {
        let [x, y, w, h] = rect;
        if ![x, y, w, h, thickness].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let t = thickness.max(1.0).min(w).min(h);
        // Top and bottom edges
        self.fill_rect(clip, x, y, w, t, src);
        if h > t {
            self.fill_rect(clip, x, y + h - t, w, t, src);
        }
        // Left and right inner edges (avoid double-blending corners on translucent strokes)
        let inner_h = h - 2.0 * t;
        if inner_h > 0.0 {
            self.fill_rect(clip, x, y + t, t, inner_h, src);
            if w > t {
                self.fill_rect(clip, x + w - t, y + t, t, inner_h, src);
            }
        }
    }

    pub(super) fn fill_rounded_rect(
        &mut self,
        clip: ClipRect,
        rect: [f32; 4],
        radius: f32,
        src: [u8; 4],
    ) {
        let [x, y, w, h] = rect;
        if ![x, y, w, h, radius].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
        if r <= 0.0 {
            self.fill_rect(clip, x, y, w, h, src);
            return;
        }
        let x0 = (x.floor() as i32).max(clip.x0);
        let y0 = (y.floor() as i32).max(clip.y0);
        let x1 = ((x + w).ceil() as i32).min(clip.x1);
        let y1 = ((y + h).ceil() as i32).min(clip.y1);
        let inner_x0 = x + r;
        let inner_x1 = x + w - r;
        let inner_y0 = y + r;
        let inner_y1 = y + h - r;
        let r_sq = r * r;
        for py in y0..y1 {
            let cy = py as f32 + 0.5;
            let dy = if cy < inner_y0 {
                inner_y0 - cy
            } else if cy > inner_y1 {
                cy - inner_y1
            } else {
                0.0
            };
            for px in x0..x1 {
                let cx = px as f32 + 0.5;
                let dx = if cx < inner_x0 {
                    inner_x0 - cx
                } else if cx > inner_x1 {
                    cx - inner_x1
                } else {
                    0.0
                };
                if dx * dx + dy * dy <= r_sq {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn stroke_rounded_rect(
        &mut self,
        clip: ClipRect,
        rect: [f32; 4],
        radius: f32,
        thickness: f32,
        src: [u8; 4],
    ) {
        let [x, y, w, h] = rect;
        if ![x, y, w, h, radius, thickness]
            .into_iter()
            .all(f32::is_finite)
            || w <= 0.0
            || h <= 0.0
        {
            return;
        }
        let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
        if r <= 0.0 {
            self.stroke_rect(clip, rect, thickness, src);
            return;
        }
        let t = thickness.max(1.0).min(w * 0.5).min(h * 0.5);
        let half_w = w * 0.5;
        let half_h = h * 0.5;
        let center_x = x + half_w;
        let center_y = y + half_h;
        let x0 = (x.floor() as i32).max(clip.x0);
        let y0 = (y.floor() as i32).max(clip.y0);
        let x1 = ((x + w).ceil() as i32).min(clip.x1);
        let y1 = ((y + h).ceil() as i32).min(clip.y1);
        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            let qy = (fy - center_y).abs() - (half_h - r);
            for px in x0..x1 {
                let fx = px as f32 + 0.5;
                let qx = (fx - center_x).abs() - (half_w - r);
                let out_x = qx.max(0.0);
                let out_y = qy.max(0.0);
                let sd = (out_x * out_x + out_y * out_y).sqrt() + qx.max(qy).min(0.0) - r;
                if sd <= 0.0 && sd >= -t {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn fill_circle(
        &mut self,
        clip: ClipRect,
        cx: f32,
        cy: f32,
        radius: f32,
        src: [u8; 4],
    ) {
        if ![cx, cy, radius].into_iter().all(f32::is_finite) || radius <= 0.0 {
            return;
        }
        let x0 = ((cx - radius).floor() as i32).max(clip.x0);
        let y0 = ((cy - radius).floor() as i32).max(clip.y0);
        let x1 = ((cx + radius).ceil() as i32).min(clip.x1);
        let y1 = ((cy + radius).ceil() as i32).min(clip.y1);
        let r_sq = radius * radius;
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                if dx * dx + dy * dy <= r_sq {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn stroke_circle(
        &mut self,
        clip: ClipRect,
        circle: [f32; 3],
        thickness: f32,
        src: [u8; 4],
    ) {
        let [cx, cy, radius] = circle;
        if ![cx, cy, radius, thickness].into_iter().all(f32::is_finite) || radius <= 0.0 {
            return;
        }
        let half = thickness.max(1.0) * 0.5;
        let outer = radius + half;
        let inner = (radius - half).max(0.0);
        let x0 = ((cx - outer).floor() as i32).max(clip.x0);
        let y0 = ((cy - outer).floor() as i32).max(clip.y0);
        let x1 = ((cx + outer).ceil() as i32).min(clip.x1);
        let y1 = ((cy + outer).ceil() as i32).min(clip.y1);
        let outer_sq = outer * outer;
        let inner_sq = inner * inner;
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let dist_sq = dx * dx + dy * dy;
                if dist_sq <= outer_sq && dist_sq >= inner_sq {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn draw_line(
        &mut self,
        clip: ClipRect,
        seg: [f32; 4],
        thickness: f32,
        src: [u8; 4],
    ) {
        let [x0, y0, x1, y1] = seg;
        if ![x0, y0, x1, y1, thickness].into_iter().all(f32::is_finite) {
            return;
        }
        let half = (thickness.max(1.0)) * 0.5;
        let min_x = (x0.min(x1) - half).floor() as i32;
        let min_y = (y0.min(y1) - half).floor() as i32;
        let max_x = (x0.max(x1) + half).ceil() as i32;
        let max_y = (y0.max(y1) + half).ceil() as i32;
        let bx0 = min_x.max(clip.x0);
        let by0 = min_y.max(clip.y0);
        let bx1 = max_x.min(clip.x1);
        let by1 = max_y.min(clip.y1);
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;
        let half_sq = half * half;
        for py in by0..by1 {
            let fy = py as f32 + 0.5;
            for px in bx0..bx1 {
                let fx = px as f32 + 0.5;
                let t = if len_sq <= f32::EPSILON {
                    0.0
                } else {
                    (((fx - x0) * vx + (fy - y0) * vy) / len_sq).clamp(0.0, 1.0)
                };
                let dx = fx - (x0 + vx * t);
                let dy = fy - (y0 + vy * t);
                if dx * dx + dy * dy <= half_sq {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn fill_ellipse(
        &mut self,
        clip: ClipRect,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        src: [u8; 4],
    ) {
        if ![cx, cy, rx, ry].into_iter().all(f32::is_finite) || rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let x0 = ((cx - rx).floor() as i32).max(clip.x0);
        let y0 = ((cy - ry).floor() as i32).max(clip.y0);
        let x1 = ((cx + rx).ceil() as i32).min(clip.x1);
        let y1 = ((cy + ry).ceil() as i32).min(clip.y1);
        let inv_rx = 1.0 / rx;
        let inv_ry = 1.0 / ry;
        for py in y0..y1 {
            let ny = ((py as f32 + 0.5) - cy) * inv_ry;
            let ny2 = ny * ny;
            for px in x0..x1 {
                let nx = ((px as f32 + 0.5) - cx) * inv_rx;
                if nx * nx + ny2 <= 1.0 {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn stroke_ellipse(
        &mut self,
        clip: ClipRect,
        radii: [f32; 4],
        thickness: f32,
        src: [u8; 4],
    ) {
        let [cx, cy, rx, ry] = radii;
        if ![cx, cy, rx, ry, thickness].into_iter().all(f32::is_finite) || rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let t = thickness.max(1.0);
        if rx <= t || ry <= t {
            self.fill_ellipse(clip, cx, cy, rx, ry, src);
            return;
        }
        let ix = rx - t;
        let iy = ry - t;
        let inv_rx = 1.0 / rx;
        let inv_ry = 1.0 / ry;
        let inv_ix = 1.0 / ix;
        let inv_iy = 1.0 / iy;
        let x0 = ((cx - rx).floor() as i32).max(clip.x0);
        let y0 = ((cy - ry).floor() as i32).max(clip.y0);
        let x1 = ((cx + rx).ceil() as i32).min(clip.x1);
        let y1 = ((cy + ry).ceil() as i32).min(clip.y1);
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let oy = dy * inv_ry;
            let iy_n = dy * inv_iy;
            let oy2 = oy * oy;
            let iy2 = iy_n * iy_n;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let ox = dx * inv_rx;
                if ox * ox + oy2 > 1.0 {
                    continue;
                }
                let ix_n = dx * inv_ix;
                if ix_n * ix_n + iy2 >= 1.0 {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn fill_triangle(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if !p.into_iter().all(f32::is_finite) {
            return;
        }
        let [x0, y0, x1, y1, x2, y2] = p;
        let edge = |ax: f32, ay: f32, bx: f32, by: f32, px: f32, py: f32| {
            (px - ax) * (by - ay) - (py - ay) * (bx - ax)
        };
        if edge(x0, y0, x1, y1, x2, y2).abs() <= f32::EPSILON {
            return;
        }
        let bx0 = (x0.min(x1).min(x2).floor() as i32).max(clip.x0);
        let by0 = (y0.min(y1).min(y2).floor() as i32).max(clip.y0);
        let bx1 = (x0.max(x1).max(x2).ceil() as i32).min(clip.x1);
        let by1 = (y0.max(y1).max(y2).ceil() as i32).min(clip.y1);
        for py in by0..by1 {
            let fy = py as f32 + 0.5;
            for px in bx0..bx1 {
                let fx = px as f32 + 0.5;
                let w0 = edge(x1, y1, x2, y2, fx, fy);
                let w1 = edge(x2, y2, x0, y0, fx, fy);
                let w2 = edge(x0, y0, x1, y1, fx, fy);
                if (w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0) || (w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0) {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn stroke_triangle(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if !p.into_iter().all(f32::is_finite) {
            return;
        }
        let [x0, y0, x1, y1, x2, y2] = p;
        self.draw_line(clip, [x0, y0, x1, y1], 1.0, src);
        self.draw_line(clip, [x1, y1, x2, y2], 1.0, src);
        self.draw_line(clip, [x2, y2, x0, y0], 1.0, src);
    }

    pub(super) fn stroke_arc(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, radius, start_rad, end_rad, thickness] = p;
        if ![cx, cy, radius, start_rad, end_rad, thickness]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let sweep = end_rad - start_rad;
        if sweep.abs() <= 1e-6 {
            return;
        }
        let t = thickness.max(1.0);
        let half_t = t * 0.5;
        let inner_r = (radius - half_t).max(0.0);
        let outer_r = radius + half_t;
        let inner_r2 = inner_r * inner_r;
        let outer_r2 = outer_r * outer_r;
        let full_circle = sweep.abs() >= std::f32::consts::TAU - 1e-5;
        let (a_start, a_sweep) = if sweep >= 0.0 {
            (start_rad.rem_euclid(std::f32::consts::TAU), sweep)
        } else {
            (end_rad.rem_euclid(std::f32::consts::TAU), -sweep)
        };

        let x0 = ((cx - outer_r).floor() as i32).max(clip.x0);
        let y0 = ((cy - outer_r).floor() as i32).max(clip.y0);
        let x1 = ((cx + outer_r).ceil() as i32).min(clip.x1);
        let y1 = ((cy + outer_r).ceil() as i32).min(clip.y1);
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let dy2 = dy * dy;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let d2 = dx * dx + dy2;
                if d2 < inner_r2 || d2 > outer_r2 {
                    continue;
                }
                if !full_circle {
                    let angle = dy.atan2(dx).rem_euclid(std::f32::consts::TAU);
                    let rel = (angle - a_start).rem_euclid(std::f32::consts::TAU);
                    if rel > a_sweep {
                        continue;
                    }
                }
                self.blend_pixel(px, py, clip, src);
            }
        }
    }

    pub(super) fn fill_pie(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, radius, start_rad, end_rad, _] = p;
        if ![cx, cy, radius, start_rad, end_rad]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let sweep = end_rad - start_rad;
        if sweep.abs() <= 1e-6 {
            return;
        }
        let r2 = radius * radius;
        let full_circle = sweep.abs() >= std::f32::consts::TAU - 1e-5;
        let (a_start, a_sweep) = if sweep >= 0.0 {
            (start_rad.rem_euclid(std::f32::consts::TAU), sweep)
        } else {
            (end_rad.rem_euclid(std::f32::consts::TAU), -sweep)
        };
        let x0 = ((cx - radius).floor() as i32).max(clip.x0);
        let y0 = ((cy - radius).floor() as i32).max(clip.y0);
        let x1 = ((cx + radius).ceil() as i32).min(clip.x1);
        let y1 = ((cy + radius).ceil() as i32).min(clip.y1);
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let dy2 = dy * dy;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                if dx * dx + dy2 > r2 {
                    continue;
                }
                if !full_circle {
                    let angle = dy.atan2(dx).rem_euclid(std::f32::consts::TAU);
                    let rel = (angle - a_start).rem_euclid(std::f32::consts::TAU);
                    if rel > a_sweep {
                        continue;
                    }
                }
                self.blend_pixel(px, py, clip, src);
            }
        }
    }

    pub(super) fn stroke_quad_bezier(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if !p.into_iter().all(f32::is_finite) {
            return;
        }
        let [x0, y0, cx, cy, x1, y1] = p;
        let chord_len = ((cx - x0).hypot(cy - y0) + (x1 - cx).hypot(y1 - cy)).max(0.0);
        let steps = (chord_len.ceil() as usize).clamp(8, 64);
        let mut prev_x = x0;
        let mut prev_y = y0;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let x = u * u * x0 + 2.0 * u * t * cx + t * t * x1;
            let y = u * u * y0 + 2.0 * u * t * cy + t * t * y1;
            self.draw_line(clip, [prev_x, prev_y, x, y], 1.0, src);
            prev_x = x;
            prev_y = y;
        }
    }

    pub(super) fn stroke_pie(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, radius, start_rad, end_rad, thickness] = p;
        if ![cx, cy, radius, start_rad, end_rad, thickness]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let sweep = end_rad - start_rad;
        if sweep.abs() <= 1e-6 {
            return;
        }
        self.stroke_arc(clip, p, src);
        let full_circle = sweep.abs() >= std::f32::consts::TAU - 1e-5;
        if !full_circle {
            let t = thickness.max(1.0);
            let sx = cx + radius * start_rad.cos();
            let sy = cy + radius * start_rad.sin();
            let ex = cx + radius * end_rad.cos();
            let ey = cy + radius * end_rad.sin();
            self.draw_line(clip, [cx, cy, sx, sy], t, src);
            self.draw_line(clip, [cx, cy, ex, ey], t, src);
        }
    }

    pub(super) fn fill_ring(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, inner_r, outer_r, start_rad, end_rad] = p;
        if ![cx, cy, inner_r, outer_r, start_rad, end_rad]
            .into_iter()
            .all(f32::is_finite)
            || outer_r <= 0.0
        {
            return;
        }
        let ir = inner_r.max(0.0);
        if ir >= outer_r {
            return;
        }
        let sweep = end_rad - start_rad;
        if sweep.abs() <= 1e-6 {
            return;
        }
        let ir2 = ir * ir;
        let or2 = outer_r * outer_r;
        let full_circle = sweep.abs() >= std::f32::consts::TAU - 1e-5;
        let (a_start, a_sweep) = if sweep >= 0.0 {
            (start_rad.rem_euclid(std::f32::consts::TAU), sweep)
        } else {
            (end_rad.rem_euclid(std::f32::consts::TAU), -sweep)
        };
        let x0 = ((cx - outer_r).floor() as i32).max(clip.x0);
        let y0 = ((cy - outer_r).floor() as i32).max(clip.y0);
        let x1 = ((cx + outer_r).ceil() as i32).min(clip.x1);
        let y1 = ((cy + outer_r).ceil() as i32).min(clip.y1);
        for py in y0..y1 {
            let dy = (py as f32 + 0.5) - cy;
            let dy2 = dy * dy;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - cx;
                let d2 = dx * dx + dy2;
                if d2 < ir2 || d2 > or2 {
                    continue;
                }
                if !full_circle {
                    let angle = dy.atan2(dx).rem_euclid(std::f32::consts::TAU);
                    let rel = (angle - a_start).rem_euclid(std::f32::consts::TAU);
                    if rel > a_sweep {
                        continue;
                    }
                }
                self.blend_pixel(px, py, clip, src);
            }
        }
    }

    pub(super) fn stroke_ring(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, inner_r, outer_r, thickness, _] = p;
        if ![cx, cy, inner_r, outer_r, thickness]
            .into_iter()
            .all(f32::is_finite)
            || outer_r <= 0.0
        {
            return;
        }
        let ir = inner_r.max(0.0);
        if ir >= outer_r {
            return;
        }
        let t = thickness.max(1.0);
        self.stroke_circle(clip, [cx, cy, outer_r], t, src);
        if ir > 0.0 {
            self.stroke_circle(clip, [cx, cy, ir], t, src);
        }
    }
}
