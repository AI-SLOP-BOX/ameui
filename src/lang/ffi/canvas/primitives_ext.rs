use super::{ClipRect, FfiCanvas};

/// Upper bound on dash/dot segments emitted for a single clipped line. The
/// segment is clipped to the canvas first, so this only guards pathological
/// integer-sized requested spans against unbounded CPU loops.
const MAX_DASH_SEGMENTS: u64 = 1_000_000;

/// Liang-Barsky clip of a segment against the clip rectangle expanded by `pad`.
/// Returns the visible parameter interval `[t0, t1]` within `0.0..=1.0`.
fn clip_line_endpoints(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    clip: ClipRect,
    pad: f64,
) -> Option<((f64, f64), (f64, f64))> {
    let min_x = f64::from(clip.x0) - pad;
    let max_x = f64::from(clip.x1) + pad;
    let min_y = f64::from(clip.y0) - pad;
    let max_y = f64::from(clip.y1) + pad;
    let dx = x1 - x0;
    let dy = y1 - y0;
    let eps = 1e-9;
    let inside = |x: f64, y: f64| {
        x.is_finite()
            && y.is_finite()
            && x >= min_x - eps
            && x <= max_x + eps
            && y >= min_y - eps
            && y <= max_y + eps
    };
    let mut candidates: Vec<(f64, f64)> = Vec::with_capacity(4);
    if inside(x0, y0) {
        candidates.push((x0, y0));
    }
    if inside(x1, y1) {
        candidates.push((x1, y1));
    }
    if dx != 0.0 {
        for boundary in [min_x, max_x] {
            let t = (boundary - x0) / dx;
            let y = y0 + dy * t;
            if (0.0..=1.0).contains(&t) && inside(boundary, y) {
                candidates.push((boundary, y));
            }
        }
    }
    if dy != 0.0 {
        for boundary in [min_y, max_y] {
            let t = (boundary - y0) / dy;
            let x = x0 + dx * t;
            if (0.0..=1.0).contains(&t) && inside(x, boundary) {
                candidates.push((x, boundary));
            }
        }
    }
    if candidates.len() < 2 {
        return None;
    }
    let len = dx.hypot(dy);
    if len < 1e-12 || !len.is_finite() {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let mut best = (candidates[0], candidates[0]);
    let mut best_dist = 0.0_f64;
    for (i, &a) in candidates.iter().enumerate() {
        for &b in &candidates[i + 1..] {
            let dist = (b.0 - a.0).powi(2) + (b.1 - a.1).powi(2);
            if dist > best_dist {
                best_dist = dist;
                best = (a, b);
            }
        }
    }
    if best_dist <= 1e-18 {
        return None;
    }
    let (a, b) = best;
    let along = (b.0 - a.0) * ux + (b.1 - a.1) * uy;
    Some(if along >= 0.0 { (a, b) } else { (b, a) })
}

impl FfiCanvas {
    pub(super) fn point_to_segment_dist(
        px: f32,
        py: f32,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    ) -> f32 {
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len2 = vx * vx + vy * vy;
        let t = if len2 <= 1e-12 {
            0.0
        } else {
            (((px - x0) * vx + (py - y0) * vy) / len2).clamp(0.0, 1.0)
        };
        let dx = px - (x0 + t * vx);
        let dy = py - (y0 + t * vy);
        (dx * dx + dy * dy).sqrt()
    }

    pub(super) fn fill_capsule(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x0, y0, x1, y1, radius, _] = p;
        if ![x0, y0, x1, y1, radius].into_iter().all(f32::is_finite) || radius <= 0.0 {
            return;
        }
        let min_x = ((x0.min(x1) - radius).floor() as i32).max(clip.x0);
        let min_y = ((y0.min(y1) - radius).floor() as i32).max(clip.y0);
        let max_x = ((x0.max(x1) + radius).ceil() as i32).min(clip.x1);
        let max_y = ((y0.max(y1) + radius).ceil() as i32).min(clip.y1);
        for py in min_y..max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..max_x {
                let fx = px as f32 + 0.5;
                if Self::point_to_segment_dist(fx, fy, x0, y0, x1, y1) <= radius {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn stroke_capsule(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x0, y0, x1, y1, radius, thickness] = p;
        if ![x0, y0, x1, y1, radius, thickness]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let half_t = thickness.max(1.0) * 0.5;
        let pad = radius + half_t;
        let min_x = ((x0.min(x1) - pad).floor() as i32).max(clip.x0);
        let min_y = ((y0.min(y1) - pad).floor() as i32).max(clip.y0);
        let max_x = ((x0.max(x1) + pad).ceil() as i32).min(clip.x1);
        let max_y = ((y0.max(y1) + pad).ceil() as i32).min(clip.y1);
        for py in min_y..max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..max_x {
                let fx = px as f32 + 0.5;
                let d = Self::point_to_segment_dist(fx, fy, x0, y0, x1, y1);
                if (d - radius).abs() <= half_t {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn draw_cross(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, half_size, thickness, _, _] = p;
        if ![cx, cy, half_size, thickness]
            .into_iter()
            .all(f32::is_finite)
            || half_size <= 0.0
        {
            return;
        }
        let t = thickness.max(1.0);
        self.draw_line(clip, [cx - half_size, cy, cx + half_size, cy], t, src);
        self.draw_line(clip, [cx, cy - half_size, cx, cy + half_size], t, src);
    }

    pub(super) fn fill_diamond(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, hw, hh, _, _] = p;
        if ![cx, cy, hw, hh].into_iter().all(f32::is_finite) || hw <= 0.0 || hh <= 0.0 {
            return;
        }
        let min_x = ((cx - hw).floor() as i32).max(clip.x0);
        let min_y = ((cy - hh).floor() as i32).max(clip.y0);
        let max_x = ((cx + hw).ceil() as i32).min(clip.x1);
        let max_y = ((cy + hh).ceil() as i32).min(clip.y1);
        for py in min_y..max_y {
            let ay = ((py as f32 + 0.5) - cy).abs() / hh;
            for px in min_x..max_x {
                let ax = ((px as f32 + 0.5) - cx).abs() / hw;
                if ax + ay <= 1.0 {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn stroke_diamond(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, hw, hh, thickness, _] = p;
        if ![cx, cy, hw, hh, thickness].into_iter().all(f32::is_finite) || hw <= 0.0 || hh <= 0.0 {
            return;
        }
        let t = thickness.max(1.0);
        self.draw_line(clip, [cx, cy - hh, cx + hw, cy], t, src);
        self.draw_line(clip, [cx + hw, cy, cx, cy + hh], t, src);
        self.draw_line(clip, [cx, cy + hh, cx - hw, cy], t, src);
        self.draw_line(clip, [cx - hw, cy, cx, cy - hh], t, src);
    }

    pub(super) fn fill_polygon_points(&mut self, clip: ClipRect, pts: &[(f32, f32)], src: [u8; 4]) {
        if pts.len() < 3 {
            return;
        }
        let mut min_xf = f32::INFINITY;
        let mut min_yf = f32::INFINITY;
        let mut max_xf = f32::NEG_INFINITY;
        let mut max_yf = f32::NEG_INFINITY;
        for &(x, y) in pts {
            if !x.is_finite() || !y.is_finite() {
                return;
            }
            min_xf = min_xf.min(x);
            min_yf = min_yf.min(y);
            max_xf = max_xf.max(x);
            max_yf = max_yf.max(y);
        }
        let min_x = (min_xf.floor() as i32).max(clip.x0);
        let min_y = (min_yf.floor() as i32).max(clip.y0);
        let max_x = (max_xf.ceil() as i32).min(clip.x1);
        let max_y = (max_yf.ceil() as i32).min(clip.y1);
        let n = pts.len();
        for py in min_y..max_y {
            let y = py as f32 + 0.5;
            for px in min_x..max_x {
                let x = px as f32 + 0.5;
                let mut inside = false;
                let mut j = n - 1;
                for i in 0..n {
                    let (xi, yi) = pts[i];
                    let (xj, yj) = pts[j];
                    let intersects =
                        ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi);
                    if intersects {
                        inside = !inside;
                    }
                    j = i;
                }
                if inside {
                    self.blend_pixel(px, py, clip, src);
                }
            }
        }
    }

    pub(super) fn stroke_polyline_closed(
        &mut self,
        clip: ClipRect,
        pts: &[(f32, f32)],
        thickness: f32,
        src: [u8; 4],
    ) {
        if pts.len() < 2 {
            return;
        }
        let t = thickness.max(1.0);
        let n = pts.len();
        for i in 0..n {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % n];
            self.draw_line(clip, [x0, y0, x1, y1], t, src);
        }
    }

    pub(super) fn draw_x_cross(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, half_size, thickness, _, _] = p;
        if ![cx, cy, half_size, thickness]
            .into_iter()
            .all(f32::is_finite)
            || half_size <= 0.0
        {
            return;
        }
        let t = thickness.max(1.0);
        self.draw_line(
            clip,
            [
                cx - half_size,
                cy - half_size,
                cx + half_size,
                cy + half_size,
            ],
            t,
            src,
        );
        self.draw_line(
            clip,
            [
                cx - half_size,
                cy + half_size,
                cx + half_size,
                cy - half_size,
            ],
            t,
            src,
        );
    }

    pub(super) fn draw_checkmark(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, size, thickness, _, _] = p;
        if ![cx, cy, size, thickness].into_iter().all(f32::is_finite) || size <= 0.0 {
            return;
        }
        let t = thickness.max(1.0);
        let x0 = cx - size * 0.45;
        let y0 = cy + size * 0.02;
        let xm = cx - size * 0.12;
        let ym = cy + size * 0.35;
        let x1 = cx + size * 0.45;
        let y1 = cy - size * 0.35;
        self.draw_line(clip, [x0, y0, xm, ym], t, src);
        self.draw_line(clip, [xm, ym, x1, y1], t, src);
    }

    pub(super) fn hexagon_points(
        cx: f32,
        cy: f32,
        radius: f32,
        rotation_rad: f32,
    ) -> [(f32, f32); 6] {
        let mut pts = [(0.0f32, 0.0f32); 6];
        for (i, pt) in pts.iter_mut().enumerate() {
            let a = rotation_rad + (i as f32) * (std::f32::consts::TAU / 6.0);
            *pt = (cx + radius * a.cos(), cy + radius * a.sin());
        }
        pts
    }

    pub(super) fn fill_hexagon(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, radius, rotation_rad, _, _] = p;
        if ![cx, cy, radius, rotation_rad]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let pts = Self::hexagon_points(cx, cy, radius, rotation_rad);
        self.fill_polygon_points(clip, &pts, src);
    }

    pub(super) fn stroke_hexagon(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, radius, rotation_rad, thickness, _] = p;
        if ![cx, cy, radius, rotation_rad, thickness]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let pts = Self::hexagon_points(cx, cy, radius, rotation_rad);
        self.stroke_polyline_closed(clip, &pts, thickness, src);
    }

    pub(super) fn star_points(
        cx: f32,
        cy: f32,
        outer_radius: f32,
        inner_radius: f32,
        rotation_rad: f32,
    ) -> [(f32, f32); 10] {
        let mut pts = [(0.0f32, 0.0f32); 10];
        for (i, pt) in pts.iter_mut().enumerate() {
            let r = if i % 2 == 0 {
                outer_radius
            } else {
                inner_radius
            };
            let a = rotation_rad + (i as f32) * (std::f32::consts::TAU / 10.0);
            *pt = (cx + r * a.cos(), cy + r * a.sin());
        }
        pts
    }

    pub(super) fn fill_star(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, outer_r, inner_r, rotation_rad, _] = p;
        if ![cx, cy, outer_r, inner_r, rotation_rad]
            .into_iter()
            .all(f32::is_finite)
            || outer_r <= 0.0
            || inner_r <= 0.0
        {
            return;
        }
        let pts = Self::star_points(cx, cy, outer_r, inner_r, rotation_rad);
        self.fill_polygon_points(clip, &pts, src);
    }

    pub(super) fn stroke_star(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, outer_r, inner_r, rotation_rad, thickness] = p;
        if ![cx, cy, outer_r, inner_r, rotation_rad, thickness]
            .into_iter()
            .all(f32::is_finite)
            || outer_r <= 0.0
            || inner_r <= 0.0
        {
            return;
        }
        let pts = Self::star_points(cx, cy, outer_r, inner_r, rotation_rad);
        self.stroke_polyline_closed(clip, &pts, thickness, src);
    }

    pub(super) fn regular_polygon_points(
        cx: f32,
        cy: f32,
        radius: f32,
        rotation_rad: f32,
        sides: usize,
    ) -> Vec<(f32, f32)> {
        let mut pts = Vec::with_capacity(sides);
        for i in 0..sides {
            let a = rotation_rad + (i as f32) * (std::f32::consts::TAU / sides as f32);
            pts.push((cx + radius * a.cos(), cy + radius * a.sin()));
        }
        pts
    }

    pub(super) fn fill_regular_polygon(
        &mut self,
        clip: ClipRect,
        p: [f32; 6],
        sides: usize,
        src: [u8; 4],
    ) {
        let [cx, cy, radius, rotation_rad, _, _] = p;
        if ![cx, cy, radius, rotation_rad]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let pts = Self::regular_polygon_points(cx, cy, radius, rotation_rad, sides);
        self.fill_polygon_points(clip, &pts, src);
    }

    pub(super) fn stroke_regular_polygon(
        &mut self,
        clip: ClipRect,
        p: [f32; 6],
        sides: usize,
        src: [u8; 4],
    ) {
        let [cx, cy, radius, rotation_rad, thickness, _] = p;
        if ![cx, cy, radius, rotation_rad, thickness]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let pts = Self::regular_polygon_points(cx, cy, radius, rotation_rad, sides);
        self.stroke_polyline_closed(clip, &pts, thickness, src);
    }

    pub(super) fn draw_arrow(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x0, y0, x1, y1, head_size, thickness] = p;
        if ![x0, y0, x1, y1, head_size, thickness]
            .into_iter()
            .all(f32::is_finite)
            || head_size <= 0.0
        {
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = dx.hypot(dy);
        if !len.is_finite() || len < 1e-4 {
            return;
        }
        let ux = dx / len;
        let uy = dy / len;
        let head_len = head_size.min(len);
        let base_x = x1 - ux * head_len;
        let base_y = y1 - uy * head_len;
        let half_w = head_len * 0.55;
        let px = -uy * half_w;
        let py = ux * half_w;
        self.draw_line(clip, [x0, y0, base_x, base_y], thickness.max(1.0), src);
        self.fill_triangle(
            clip,
            [x1, y1, base_x + px, base_y + py, base_x - px, base_y - py],
            src,
        );
    }

    pub(super) fn draw_dashed_line(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x0, y0, x1, y1, thickness, dash_len] = p;
        if ![x0, y0, x1, y1, thickness, dash_len]
            .into_iter()
            .all(f32::is_finite)
        {
            return;
        }
        let x0d = f64::from(x0);
        let y0d = f64::from(y0);
        let dx = f64::from(x1) - x0d;
        let dy = f64::from(y1) - y0d;
        let len = dx.hypot(dy);
        if !len.is_finite() || len < 1e-4 {
            return;
        }
        let t = thickness.max(1.0);
        let step = f64::from(dash_len.max(1.0));
        let Some(((cx0, cy0), (cx1, cy1))) = clip_line_endpoints(
            x0d,
            y0d,
            f64::from(x1),
            f64::from(y1),
            clip,
            f64::from(t) * 0.5,
        ) else {
            return;
        };
        let clipped_dx = cx1 - cx0;
        let clipped_dy = cy1 - cy0;
        let clipped_len = clipped_dx.hypot(clipped_dy);
        if !clipped_len.is_finite() || clipped_len < 1e-4 {
            return;
        }
        let ux = clipped_dx / clipped_len;
        let uy = clipped_dy / clipped_len;
        let original_ux = dx / len;
        let original_uy = dy / len;
        let phase = ((cx0 - x0d) * original_ux + (cy0 - y0d) * original_uy).rem_euclid(step * 2.0);
        let period = step * 2.0;
        let start_rel = -phase;
        let segments = (((clipped_len - start_rel) / period).ceil().max(0.0) as u64)
            .saturating_add(1)
            .min(MAX_DASH_SEGMENTS);
        for index in 0..segments {
            let period_at = start_rel + index as f64 * period;
            let dash_start = period_at.max(0.0);
            let dash_end = (period_at + step).min(clipped_len);
            if dash_end <= dash_start {
                continue;
            }
            self.draw_line(
                clip,
                [
                    (cx0 + ux * dash_start) as f32,
                    (cy0 + uy * dash_start) as f32,
                    (cx0 + ux * dash_end) as f32,
                    (cy0 + uy * dash_end) as f32,
                ],
                t,
                src,
            );
        }
    }

    pub(super) fn parallelogram_points(p: [f32; 6]) -> Option<[(f32, f32); 4]> {
        let [x, y, w, h, skew_x, _] = p;
        if ![x, y, w, h, skew_x].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some([
            (x + skew_x, y),
            (x + w + skew_x, y),
            (x + w, y + h),
            (x, y + h),
        ])
    }

    pub(super) fn fill_parallelogram(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if let Some(pts) = Self::parallelogram_points(p) {
            self.fill_polygon_points(clip, &pts, src);
        }
    }

    pub(super) fn stroke_parallelogram(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if !p[5].is_finite() {
            return;
        }
        if let Some(pts) = Self::parallelogram_points(p) {
            self.stroke_polyline_closed(clip, &pts, p[5], src);
        }
    }

    pub(super) fn trapezoid_points(p: [f32; 6]) -> Option<[(f32, f32); 4]> {
        let [cx, top_y, top_w, bottom_y, bottom_w, _] = p;
        if ![cx, top_y, top_w, bottom_y, bottom_w]
            .into_iter()
            .all(f32::is_finite)
            || top_w < 0.0
            || bottom_w < 0.0
            || (top_w == 0.0 && bottom_w == 0.0)
            || (bottom_y - top_y).abs() < 1e-4
        {
            return None;
        }
        let th = top_w * 0.5;
        let bh = bottom_w * 0.5;
        Some([
            (cx - th, top_y),
            (cx + th, top_y),
            (cx + bh, bottom_y),
            (cx - bh, bottom_y),
        ])
    }

    pub(super) fn fill_trapezoid(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if let Some(pts) = Self::trapezoid_points(p) {
            self.fill_polygon_points(clip, &pts, src);
        }
    }

    pub(super) fn stroke_trapezoid(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if !p[5].is_finite() {
            return;
        }
        if let Some(pts) = Self::trapezoid_points(p) {
            self.stroke_polyline_closed(clip, &pts, p[5], src);
        }
    }

    pub(super) fn draw_double_arrow(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x0, y0, x1, y1, head_size, thickness] = p;
        if ![x0, y0, x1, y1, head_size, thickness]
            .into_iter()
            .all(f32::is_finite)
            || head_size <= 0.0
        {
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = dx.hypot(dy);
        if !len.is_finite() || len < 1e-4 {
            return;
        }
        let ux = dx / len;
        let uy = dy / len;
        let head_len = head_size.min(len * 0.5);
        let base0_x = x0 + ux * head_len;
        let base0_y = y0 + uy * head_len;
        let base1_x = x1 - ux * head_len;
        let base1_y = y1 - uy * head_len;
        let half_w = head_len * 0.55;
        let px = -uy * half_w;
        let py = ux * half_w;
        if len > head_len * 2.0 {
            self.draw_line(
                clip,
                [base0_x, base0_y, base1_x, base1_y],
                thickness.max(1.0),
                src,
            );
        }
        self.fill_triangle(
            clip,
            [
                x0,
                y0,
                base0_x + px,
                base0_y + py,
                base0_x - px,
                base0_y - py,
            ],
            src,
        );
        self.fill_triangle(
            clip,
            [
                x1,
                y1,
                base1_x + px,
                base1_y + py,
                base1_x - px,
                base1_y - py,
            ],
            src,
        );
    }

    pub(super) fn draw_dotted_line(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x0, y0, x1, y1, radius, spacing] = p;
        if ![x0, y0, x1, y1, radius, spacing]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let x0d = f64::from(x0);
        let y0d = f64::from(y0);
        let dx = f64::from(x1) - x0d;
        let dy = f64::from(y1) - y0d;
        let len = dx.hypot(dy);
        if !len.is_finite() {
            return;
        }
        if len < 1e-4 {
            self.fill_circle(clip, x0, y0, radius, src);
            return;
        }
        let step = f64::from(spacing.max(radius * 2.0).max(1.0));
        let Some(((cx0, cy0), (cx1, cy1))) = clip_line_endpoints(
            x0d,
            y0d,
            f64::from(x1),
            f64::from(y1),
            clip,
            f64::from(radius),
        ) else {
            return;
        };
        let clipped_dx = cx1 - cx0;
        let clipped_dy = cy1 - cy0;
        let clipped_len = clipped_dx.hypot(clipped_dy);
        if !clipped_len.is_finite() {
            return;
        }
        let ux = clipped_dx / clipped_len;
        let uy = clipped_dy / clipped_len;
        let original_ux = dx / len;
        let original_uy = dy / len;
        let phase = ((cx0 - x0d) * original_ux + (cy0 - y0d) * original_uy).rem_euclid(step);
        let start_rel = -phase;
        let count = (((clipped_len - start_rel) / step).floor().max(0.0) as u64)
            .saturating_add(1)
            .min(MAX_DASH_SEGMENTS);
        for index in 0..count {
            let d = start_rel + index as f64 * step;
            if d < -f64::from(radius) {
                continue;
            }
            self.fill_circle(
                clip,
                (cx0 + ux * d) as f32,
                (cy0 + uy * d) as f32,
                radius,
                src,
            );
        }
    }

    pub(super) fn draw_chevron(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, size, angle_rad, thickness, _] = p;
        if ![cx, cy, size, angle_rad, thickness]
            .into_iter()
            .all(f32::is_finite)
            || size <= 0.0
        {
            return;
        }
        let ux = angle_rad.cos();
        let uy = angle_rad.sin();
        let vx = -uy;
        let vy = ux;
        let tip_x = cx + ux * (size * 0.5);
        let tip_y = cy + uy * (size * 0.5);
        let back_x = cx - ux * (size * 0.5);
        let back_y = cy - uy * (size * 0.5);
        let w1x = back_x + vx * size;
        let w1y = back_y + vy * size;
        let w2x = back_x - vx * size;
        let w2y = back_y - vy * size;
        let t = thickness.max(1.0);
        self.draw_line(clip, [w1x, w1y, tip_x, tip_y], t, src);
        self.draw_line(clip, [w2x, w2y, tip_x, tip_y], t, src);
    }

    pub(super) fn fill_right_triangle(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x, y, w, h, _, _] = p;
        if ![x, y, w, h].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        self.fill_triangle(clip, [x, y, x, y + h, x + w, y + h], src);
    }

    pub(super) fn stroke_right_triangle(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x, y, w, h, thickness, _] = p;
        if ![x, y, w, h, thickness].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let t = thickness.max(1.0);
        self.draw_line(clip, [x, y, x, y + h], t, src);
        self.draw_line(clip, [x, y + h, x + w, y + h], t, src);
        self.draw_line(clip, [x + w, y + h, x, y], t, src);
    }

    pub(super) fn fill_circle_segment(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, radius, start_rad, end_rad, _] = p;
        if ![cx, cy, radius, start_rad, end_rad]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let sweep = end_rad - start_rad;
        if sweep.abs() < 1e-4 {
            return;
        }
        if sweep.abs() >= std::f32::consts::TAU - 1e-4 {
            self.fill_circle(clip, cx, cy, radius, src);
            return;
        }
        let (a0, a1) = if sweep >= 0.0 {
            (start_rad, end_rad)
        } else {
            (end_rad, start_rad)
        };
        let span = a1 - a0;
        let segs = ((span * radius).ceil() as usize).clamp(8, 128);
        let p0x = cx + radius * a0.cos();
        let p0y = cy + radius * a0.sin();
        let p1x = cx + radius * a1.cos();
        let p1y = cy + radius * a1.sin();
        if span <= std::f32::consts::PI + 1e-4 {
            let mx = (p0x + p1x) * 0.5;
            let my = (p0y + p1y) * 0.5;
            for i in 0..segs {
                let t0 = i as f32 / segs as f32;
                let t1 = (i + 1) as f32 / segs as f32;
                let ang0 = a0 + span * t0;
                let ang1 = a0 + span * t1;
                self.fill_triangle(
                    clip,
                    [
                        mx,
                        my,
                        cx + radius * ang0.cos(),
                        cy + radius * ang0.sin(),
                        cx + radius * ang1.cos(),
                        cy + radius * ang1.sin(),
                    ],
                    src,
                );
            }
        } else {
            for i in 0..segs {
                let t0 = i as f32 / segs as f32;
                let t1 = (i + 1) as f32 / segs as f32;
                let ang0 = a0 + span * t0;
                let ang1 = a0 + span * t1;
                self.fill_triangle(
                    clip,
                    [
                        cx,
                        cy,
                        cx + radius * ang0.cos(),
                        cy + radius * ang0.sin(),
                        cx + radius * ang1.cos(),
                        cy + radius * ang1.sin(),
                    ],
                    src,
                );
            }
            self.fill_triangle(clip, [cx, cy, p0x, p0y, p1x, p1y], src);
        }
    }

    pub(super) fn fill_ngon(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, radius, sides, rotation_rad, _] = p;
        if ![cx, cy, radius, sides, rotation_rad]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let n = sides.round().clamp(3.0, 64.0) as usize;
        self.fill_regular_polygon(clip, [cx, cy, radius, rotation_rad, 0.0, 0.0], n, src);
    }

    pub(super) fn stroke_ngon(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [cx, cy, radius, sides, rotation_rad, thickness] = p;
        if ![cx, cy, radius, sides, rotation_rad, thickness]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let n = sides.round().clamp(3.0, 64.0) as usize;
        self.stroke_regular_polygon(clip, [cx, cy, radius, rotation_rad, thickness, 0.0], n, src);
    }
}
