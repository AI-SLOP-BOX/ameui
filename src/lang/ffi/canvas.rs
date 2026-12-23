use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

/// Draw command opcode constants for [`AmeDrawCmd::kind`].
pub const AME_DRAW_RECT: u32 = 1;
pub const AME_DRAW_ROUNDED_RECT: u32 = 2;
pub const AME_DRAW_LINE: u32 = 3;
pub const AME_DRAW_CIRCLE: u32 = 4;
pub const AME_DRAW_CLIP_PUSH: u32 = 5;
pub const AME_DRAW_CLIP_POP: u32 = 6;
pub const AME_DRAW_RECT_OUTLINE: u32 = 7;
pub const AME_DRAW_CIRCLE_OUTLINE: u32 = 8;
pub const AME_DRAW_ROUNDED_RECT_OUTLINE: u32 = 9;
pub const AME_DRAW_ELLIPSE: u32 = 10;
pub const AME_DRAW_ELLIPSE_OUTLINE: u32 = 11;
pub const AME_DRAW_TRIANGLE: u32 = 12;
pub const AME_DRAW_TRIANGLE_OUTLINE: u32 = 13;
pub const AME_DRAW_ARC: u32 = 14;
pub const AME_DRAW_PIE: u32 = 15;
pub const AME_DRAW_QUAD_BEZIER: u32 = 16;
pub const AME_DRAW_PIE_OUTLINE: u32 = 17;
pub const AME_DRAW_RING: u32 = 18;
pub const AME_DRAW_RING_OUTLINE: u32 = 19;
pub const AME_DRAW_CAPSULE: u32 = 20;
pub const AME_DRAW_CAPSULE_OUTLINE: u32 = 21;
pub const AME_DRAW_CROSS: u32 = 22;
pub const AME_DRAW_DIAMOND: u32 = 23;
pub const AME_DRAW_DIAMOND_OUTLINE: u32 = 24;
pub const AME_DRAW_X_CROSS: u32 = 25;
pub const AME_DRAW_CHECKMARK: u32 = 26;
pub const AME_DRAW_HEXAGON: u32 = 27;
pub const AME_DRAW_HEXAGON_OUTLINE: u32 = 28;
pub const AME_DRAW_STAR: u32 = 29;
pub const AME_DRAW_STAR_OUTLINE: u32 = 30;
pub const AME_DRAW_PENTAGON: u32 = 31;
pub const AME_DRAW_PENTAGON_OUTLINE: u32 = 32;
pub const AME_DRAW_OCTAGON: u32 = 33;
pub const AME_DRAW_OCTAGON_OUTLINE: u32 = 34;
pub const AME_DRAW_ARROW: u32 = 35;
pub const AME_DRAW_DASHED_LINE: u32 = 36;
pub const AME_DRAW_PARALLELOGRAM: u32 = 37;
pub const AME_DRAW_PARALLELOGRAM_OUTLINE: u32 = 38;
pub const AME_DRAW_TRAPEZOID: u32 = 39;
pub const AME_DRAW_TRAPEZOID_OUTLINE: u32 = 40;
pub const AME_DRAW_DOUBLE_ARROW: u32 = 41;
pub const AME_DRAW_DOTTED_LINE: u32 = 42;
pub const AME_DRAW_CHEVRON: u32 = 43;
pub const AME_DRAW_RIGHT_TRIANGLE: u32 = 44;
pub const AME_DRAW_RIGHT_TRIANGLE_OUTLINE: u32 = 45;
pub const AME_DRAW_CIRCLE_SEGMENT: u32 = 46;
pub const AME_DRAW_REGULAR_POLYGON: u32 = 47;
pub const AME_DRAW_REGULAR_POLYGON_OUTLINE: u32 = 48;

/// Maximum pixel buffer allocation accepted by the C canvas ABI (256 MiB).
const MAX_CANVAS_BYTES: usize = 256 * 1024 * 1024;

/// Fixed-size 32-byte POD draw command for zero-JSON foreign language rendering.
///
/// Field layout of `p` by `kind`:
/// - `AME_DRAW_RECT`: `[x, y, w, h, 0, 0]`
/// - `AME_DRAW_ROUNDED_RECT`: `[x, y, w, h, radius, 0]`
/// - `AME_DRAW_LINE`: `[x0, y0, x1, y1, thickness, 0]`
/// - `AME_DRAW_CIRCLE`: `[cx, cy, radius, 0, 0, 0]`
/// - `AME_DRAW_CLIP_PUSH`: `[x, y, w, h, 0, 0]`
/// - `AME_DRAW_CLIP_POP`: ignored
/// - `AME_DRAW_RECT_OUTLINE`: `[x, y, w, h, thickness, 0]`
/// - `AME_DRAW_CIRCLE_OUTLINE`: `[cx, cy, radius, thickness, 0, 0]`
/// - `AME_DRAW_ROUNDED_RECT_OUTLINE`: `[x, y, w, h, radius, thickness]`
/// - `AME_DRAW_ELLIPSE`: `[cx, cy, rx, ry, 0, 0]`
/// - `AME_DRAW_ELLIPSE_OUTLINE`: `[cx, cy, rx, ry, thickness, 0]`
/// - `AME_DRAW_TRIANGLE`: `[x0, y0, x1, y1, x2, y2]`
/// - `AME_DRAW_TRIANGLE_OUTLINE`: `[x0, y0, x1, y1, x2, y2]` (1px outline)
/// - `AME_DRAW_ARC`: `[cx, cy, radius, start_angle_rad, end_angle_rad, thickness]`
/// - `AME_DRAW_PIE`: `[cx, cy, radius, start_angle_rad, end_angle_rad, 0]`
/// - `AME_DRAW_QUAD_BEZIER`: `[x0, y0, cx, cy, x1, y1]` (1px stroke)
/// - `AME_DRAW_PIE_OUTLINE`: `[cx, cy, radius, start_angle_rad, end_angle_rad, thickness]`
/// - `AME_DRAW_RING`: `[cx, cy, inner_radius, outer_radius, start_angle_rad, end_angle_rad]`
/// - `AME_DRAW_RING_OUTLINE`: `[cx, cy, inner_radius, outer_radius, thickness, 0]`
/// - `AME_DRAW_CAPSULE`: `[x0, y0, x1, y1, radius, 0]`
/// - `AME_DRAW_CAPSULE_OUTLINE`: `[x0, y0, x1, y1, radius, thickness]`
/// - `AME_DRAW_CROSS`: `[cx, cy, half_size, thickness, 0, 0]`
/// - `AME_DRAW_DIAMOND`: `[cx, cy, half_w, half_h, 0, 0]`
/// - `AME_DRAW_DIAMOND_OUTLINE`: `[cx, cy, half_w, half_h, thickness, 0]`
/// - `AME_DRAW_X_CROSS`: `[cx, cy, half_size, thickness, 0, 0]`
/// - `AME_DRAW_CHECKMARK`: `[cx, cy, size, thickness, 0, 0]`
/// - `AME_DRAW_HEXAGON`: `[cx, cy, radius, rotation_rad, 0, 0]`
/// - `AME_DRAW_HEXAGON_OUTLINE`: `[cx, cy, radius, rotation_rad, thickness, 0]`
/// - `AME_DRAW_STAR`: `[cx, cy, outer_radius, inner_radius, rotation_rad, 0]`
/// - `AME_DRAW_STAR_OUTLINE`: `[cx, cy, outer_radius, inner_radius, rotation_rad, thickness]`
/// - `AME_DRAW_PENTAGON`: `[cx, cy, radius, rotation_rad, 0, 0]`
/// - `AME_DRAW_PENTAGON_OUTLINE`: `[cx, cy, radius, rotation_rad, thickness, 0]`
/// - `AME_DRAW_OCTAGON`: `[cx, cy, radius, rotation_rad, 0, 0]`
/// - `AME_DRAW_OCTAGON_OUTLINE`: `[cx, cy, radius, rotation_rad, thickness, 0]`
/// - `AME_DRAW_ARROW`: `[x0, y0, x1, y1, head_size, thickness]`
/// - `AME_DRAW_DASHED_LINE`: `[x0, y0, x1, y1, thickness, dash_len]`
/// - `AME_DRAW_PARALLELOGRAM`: `[x, y, w, h, skew_x, 0]`
/// - `AME_DRAW_PARALLELOGRAM_OUTLINE`: `[x, y, w, h, skew_x, thickness]`
/// - `AME_DRAW_TRAPEZOID`: `[cx, top_y, top_w, bottom_y, bottom_w, 0]`
/// - `AME_DRAW_TRAPEZOID_OUTLINE`: `[cx, top_y, top_w, bottom_y, bottom_w, thickness]`
/// - `AME_DRAW_DOUBLE_ARROW`: `[x0, y0, x1, y1, head_size, thickness]`
/// - `AME_DRAW_DOTTED_LINE`: `[x0, y0, x1, y1, radius, spacing]`
/// - `AME_DRAW_CHEVRON`: `[cx, cy, size, angle_rad, thickness, 0]`
/// - `AME_DRAW_RIGHT_TRIANGLE`: `[x, y, w, h, 0, 0]`
/// - `AME_DRAW_RIGHT_TRIANGLE_OUTLINE`: `[x, y, w, h, thickness, 0]`
/// - `AME_DRAW_CIRCLE_SEGMENT`: `[cx, cy, radius, start_angle_rad, end_angle_rad, 0]`
/// - `AME_DRAW_REGULAR_POLYGON`: `[cx, cy, radius, sides, rotation_rad, 0]`
/// - `AME_DRAW_REGULAR_POLYGON_OUTLINE`: `[cx, cy, radius, sides, rotation_rad, thickness]`
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmeDrawCmd {
    pub kind: u32,
    /// Packed `0xRRGGBBAA` color.
    pub color_rgba: u32,
    pub p: [f32; 6],
}

#[derive(Debug, Clone, Copy)]
struct ClipRect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

/// Opaque CPU RGBA8 canvas surface for fast, zero-JSON C/C++/Zig/Swift/C# drawing.
pub struct FfiCanvas {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    last_command_count: usize,
}

fn checked_rgba_len(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    let bytes = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)?;
    (bytes <= MAX_CANVAS_BYTES).then_some(bytes)
}

#[inline]
fn unpack_rgba(color: u32) -> [u8; 4] {
    [
        ((color >> 24) & 0xFF) as u8,
        ((color >> 16) & 0xFF) as u8,
        ((color >> 8) & 0xFF) as u8,
        (color & 0xFF) as u8,
    ]
}

impl FfiCanvas {
    fn new(width: u32, height: u32) -> Option<Self> {
        let len = checked_rgba_len(width, height)?;
        Some(Self {
            width,
            height,
            rgba: vec![0u8; len],
            last_command_count: 0,
        })
    }

    /// Dimensions of the RGBA8 canvas surface in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Read-only view of the tightly packed RGBA8 pixel buffer.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Number of commands executed by the most recent `ame_canvas_submit_commands`.
    pub fn last_command_count(&self) -> usize {
        self.last_command_count
    }

    /// Upload the canvas RGBA8 buffer directly into an `Rgba8Unorm` / `Rgba8UnormSrgb`
    /// `wgpu::Texture` created with `TextureUsages::COPY_DST`.
    pub fn upload_to_wgpu_texture(
        &self,
        queue: &vello::wgpu::Queue,
        texture: &vello::wgpu::Texture,
    ) -> Result<(), String> {
        use vello::wgpu;
        match texture.format() {
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {}
            other => {
                return Err(format!(
                    "FfiCanvas upload requires Rgba8Unorm/Rgba8UnormSrgb texture, got {other:?}"
                ));
            }
        }
        if !texture.usage().contains(wgpu::TextureUsages::COPY_DST) {
            return Err("FfiCanvas target texture must include TextureUsages::COPY_DST".to_owned());
        }
        let extent = texture.size();
        if extent.width != self.width || extent.height != self.height {
            return Err(format!(
                "FfiCanvas texture size mismatch: canvas is {}x{}, texture is {}x{}",
                self.width, self.height, extent.width, extent.height
            ));
        }
        let bytes_per_row = self
            .width
            .checked_mul(4)
            .ok_or_else(|| "FfiCanvas bytes_per_row overflow".to_owned())?;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &self.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(self.height),
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        Ok(())
    }

    fn full_clip(&self) -> ClipRect {
        ClipRect {
            x0: 0,
            y0: 0,
            x1: i32::try_from(self.width).unwrap_or(i32::MAX),
            y1: i32::try_from(self.height).unwrap_or(i32::MAX),
        }
    }

    #[inline]
    fn blend_pixel(&mut self, x: i32, y: i32, clip: ClipRect, src: [u8; 4]) {
        if x < clip.x0 || y < clip.y0 || x >= clip.x1 || y >= clip.y1 || src[3] == 0 {
            return;
        }
        let Ok(ux) = usize::try_from(x) else { return };
        let Ok(uy) = usize::try_from(y) else { return };
        let w = self.width as usize;
        let idx = (uy * w + ux) * 4;
        if idx + 3 >= self.rgba.len() {
            return;
        }
        if src[3] == 255 {
            self.rgba[idx..idx + 4].copy_from_slice(&src);
            return;
        }
        let sa = f32::from(src[3]) / 255.0;
        let inv = 1.0 - sa;
        for c in 0..3 {
            let blended = f32::from(src[c]) * sa + f32::from(self.rgba[idx + c]) * inv;
            self.rgba[idx + c] = blended.round().clamp(0.0, 255.0) as u8;
        }
        let da = f32::from(self.rgba[idx + 3]) / 255.0;
        let out_a = sa + da * inv;
        self.rgba[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    fn fill_rect(&mut self, clip: ClipRect, x: f32, y: f32, w: f32, h: f32, src: [u8; 4]) {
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

    fn stroke_rect(&mut self, clip: ClipRect, rect: [f32; 4], thickness: f32, src: [u8; 4]) {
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

    fn fill_rounded_rect(&mut self, clip: ClipRect, rect: [f32; 4], radius: f32, src: [u8; 4]) {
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

    fn stroke_rounded_rect(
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

    fn fill_circle(&mut self, clip: ClipRect, cx: f32, cy: f32, radius: f32, src: [u8; 4]) {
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

    fn stroke_circle(&mut self, clip: ClipRect, circle: [f32; 3], thickness: f32, src: [u8; 4]) {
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

    fn draw_line(&mut self, clip: ClipRect, seg: [f32; 4], thickness: f32, src: [u8; 4]) {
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

    fn fill_ellipse(&mut self, clip: ClipRect, cx: f32, cy: f32, rx: f32, ry: f32, src: [u8; 4]) {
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

    fn stroke_ellipse(&mut self, clip: ClipRect, radii: [f32; 4], thickness: f32, src: [u8; 4]) {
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

    fn fill_triangle(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_triangle(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if !p.into_iter().all(f32::is_finite) {
            return;
        }
        let [x0, y0, x1, y1, x2, y2] = p;
        self.draw_line(clip, [x0, y0, x1, y1], 1.0, src);
        self.draw_line(clip, [x1, y1, x2, y2], 1.0, src);
        self.draw_line(clip, [x2, y2, x0, y0], 1.0, src);
    }

    fn stroke_arc(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn fill_pie(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_quad_bezier(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_pie(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn fill_ring(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_ring(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn point_to_segment_dist(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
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

    fn fill_capsule(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_capsule(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn draw_cross(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn fill_diamond(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_diamond(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn fill_polygon_points(&mut self, clip: ClipRect, pts: &[(f32, f32)], src: [u8; 4]) {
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

    fn stroke_polyline_closed(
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

    fn draw_x_cross(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn draw_checkmark(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn hexagon_points(cx: f32, cy: f32, radius: f32, rotation_rad: f32) -> [(f32, f32); 6] {
        let mut pts = [(0.0f32, 0.0f32); 6];
        for (i, pt) in pts.iter_mut().enumerate() {
            let a = rotation_rad + (i as f32) * (std::f32::consts::TAU / 6.0);
            *pt = (cx + radius * a.cos(), cy + radius * a.sin());
        }
        pts
    }

    fn fill_hexagon(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_hexagon(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn star_points(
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

    fn fill_star(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_star(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn regular_polygon_points(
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

    fn fill_regular_polygon(&mut self, clip: ClipRect, p: [f32; 6], sides: usize, src: [u8; 4]) {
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

    fn stroke_regular_polygon(&mut self, clip: ClipRect, p: [f32; 6], sides: usize, src: [u8; 4]) {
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

    fn draw_arrow(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-4 {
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

    fn draw_dashed_line(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x0, y0, x1, y1, thickness, dash_len] = p;
        if ![x0, y0, x1, y1, thickness, dash_len]
            .into_iter()
            .all(f32::is_finite)
        {
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-4 {
            return;
        }
        let ux = dx / len;
        let uy = dy / len;
        let step = dash_len.max(1.0);
        let t = thickness.max(1.0);
        let mut d = 0.0;
        while d < len {
            let end = (d + step).min(len);
            self.draw_line(
                clip,
                [x0 + ux * d, y0 + uy * d, x0 + ux * end, y0 + uy * end],
                t,
                src,
            );
            d += step * 2.0;
        }
    }

    fn parallelogram_points(p: [f32; 6]) -> Option<[(f32, f32); 4]> {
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

    fn fill_parallelogram(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if let Some(pts) = Self::parallelogram_points(p) {
            self.fill_polygon_points(clip, &pts, src);
        }
    }

    fn stroke_parallelogram(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if !p[5].is_finite() {
            return;
        }
        if let Some(pts) = Self::parallelogram_points(p) {
            self.stroke_polyline_closed(clip, &pts, p[5], src);
        }
    }

    fn trapezoid_points(p: [f32; 6]) -> Option<[(f32, f32); 4]> {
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

    fn fill_trapezoid(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if let Some(pts) = Self::trapezoid_points(p) {
            self.fill_polygon_points(clip, &pts, src);
        }
    }

    fn stroke_trapezoid(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        if !p[5].is_finite() {
            return;
        }
        if let Some(pts) = Self::trapezoid_points(p) {
            self.stroke_polyline_closed(clip, &pts, p[5], src);
        }
    }

    fn draw_double_arrow(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-4 {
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

    fn draw_dotted_line(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x0, y0, x1, y1, radius, spacing] = p;
        if ![x0, y0, x1, y1, radius, spacing]
            .into_iter()
            .all(f32::is_finite)
            || radius <= 0.0
        {
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-4 {
            self.fill_circle(clip, x0, y0, radius, src);
            return;
        }
        let ux = dx / len;
        let uy = dy / len;
        let step = spacing.max(radius * 2.0).max(1.0);
        let mut d = 0.0;
        while d <= len + 1e-4 {
            self.fill_circle(clip, x0 + ux * d, y0 + uy * d, radius, src);
            d += step;
        }
    }

    fn draw_chevron(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn fill_right_triangle(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x, y, w, h, _, _] = p;
        if ![x, y, w, h].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        self.fill_triangle(clip, [x, y, x, y + h, x + w, y + h], src);
    }

    fn stroke_right_triangle(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
        let [x, y, w, h, thickness, _] = p;
        if ![x, y, w, h, thickness].into_iter().all(f32::is_finite) || w <= 0.0 || h <= 0.0 {
            return;
        }
        let t = thickness.max(1.0);
        self.draw_line(clip, [x, y, x, y + h], t, src);
        self.draw_line(clip, [x, y + h, x + w, y + h], t, src);
        self.draw_line(clip, [x + w, y + h, x, y], t, src);
    }

    fn fill_circle_segment(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn fill_ngon(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn stroke_ngon(&mut self, clip: ClipRect, p: [f32; 6], src: [u8; 4]) {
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

    fn execute(&mut self, cmds: &[AmeDrawCmd]) {
        let mut clips = vec![self.full_clip()];
        for cmd in cmds {
            let clip = clips.last().copied().unwrap_or_else(|| self.full_clip());
            let src = unpack_rgba(cmd.color_rgba);
            match cmd.kind {
                AME_DRAW_RECT => {
                    self.fill_rect(clip, cmd.p[0], cmd.p[1], cmd.p[2], cmd.p[3], src);
                }
                AME_DRAW_ROUNDED_RECT => {
                    self.fill_rounded_rect(
                        clip,
                        [cmd.p[0], cmd.p[1], cmd.p[2], cmd.p[3]],
                        cmd.p[4],
                        src,
                    );
                }
                AME_DRAW_LINE => {
                    self.draw_line(
                        clip,
                        [cmd.p[0], cmd.p[1], cmd.p[2], cmd.p[3]],
                        cmd.p[4],
                        src,
                    );
                }
                AME_DRAW_CIRCLE => {
                    self.fill_circle(clip, cmd.p[0], cmd.p[1], cmd.p[2], src);
                }
                AME_DRAW_CLIP_PUSH => {
                    let [x, y, w, h] = [cmd.p[0], cmd.p[1], cmd.p[2], cmd.p[3]];
                    if [x, y, w, h].into_iter().all(f32::is_finite) {
                        let next = ClipRect {
                            x0: (x.floor() as i32).max(clip.x0),
                            y0: (y.floor() as i32).max(clip.y0),
                            x1: ((x + w.max(0.0)).ceil() as i32).min(clip.x1),
                            y1: ((y + h.max(0.0)).ceil() as i32).min(clip.y1),
                        };
                        clips.push(next);
                    } else {
                        clips.push(clip);
                    }
                }
                AME_DRAW_CLIP_POP if clips.len() > 1 => {
                    clips.pop();
                }
                AME_DRAW_RECT_OUTLINE => {
                    self.stroke_rect(
                        clip,
                        [cmd.p[0], cmd.p[1], cmd.p[2], cmd.p[3]],
                        cmd.p[4],
                        src,
                    );
                }
                AME_DRAW_CIRCLE_OUTLINE => {
                    self.stroke_circle(clip, [cmd.p[0], cmd.p[1], cmd.p[2]], cmd.p[3], src);
                }
                AME_DRAW_ROUNDED_RECT_OUTLINE => {
                    self.stroke_rounded_rect(
                        clip,
                        [cmd.p[0], cmd.p[1], cmd.p[2], cmd.p[3]],
                        cmd.p[4],
                        cmd.p[5],
                        src,
                    );
                }
                AME_DRAW_ELLIPSE => {
                    self.fill_ellipse(clip, cmd.p[0], cmd.p[1], cmd.p[2], cmd.p[3], src);
                }
                AME_DRAW_ELLIPSE_OUTLINE => {
                    self.stroke_ellipse(
                        clip,
                        [cmd.p[0], cmd.p[1], cmd.p[2], cmd.p[3]],
                        cmd.p[4],
                        src,
                    );
                }
                AME_DRAW_TRIANGLE => {
                    self.fill_triangle(clip, cmd.p, src);
                }
                AME_DRAW_TRIANGLE_OUTLINE => {
                    self.stroke_triangle(clip, cmd.p, src);
                }
                AME_DRAW_ARC => {
                    self.stroke_arc(clip, cmd.p, src);
                }
                AME_DRAW_PIE => {
                    self.fill_pie(clip, cmd.p, src);
                }
                AME_DRAW_QUAD_BEZIER => {
                    self.stroke_quad_bezier(clip, cmd.p, src);
                }
                AME_DRAW_PIE_OUTLINE => {
                    self.stroke_pie(clip, cmd.p, src);
                }
                AME_DRAW_RING => {
                    self.fill_ring(clip, cmd.p, src);
                }
                AME_DRAW_RING_OUTLINE => {
                    self.stroke_ring(clip, cmd.p, src);
                }
                AME_DRAW_CAPSULE => {
                    self.fill_capsule(clip, cmd.p, src);
                }
                AME_DRAW_CAPSULE_OUTLINE => {
                    self.stroke_capsule(clip, cmd.p, src);
                }
                AME_DRAW_CROSS => {
                    self.draw_cross(clip, cmd.p, src);
                }
                AME_DRAW_DIAMOND => {
                    self.fill_diamond(clip, cmd.p, src);
                }
                AME_DRAW_DIAMOND_OUTLINE => {
                    self.stroke_diamond(clip, cmd.p, src);
                }
                AME_DRAW_X_CROSS => {
                    self.draw_x_cross(clip, cmd.p, src);
                }
                AME_DRAW_CHECKMARK => {
                    self.draw_checkmark(clip, cmd.p, src);
                }
                AME_DRAW_HEXAGON => {
                    self.fill_hexagon(clip, cmd.p, src);
                }
                AME_DRAW_HEXAGON_OUTLINE => {
                    self.stroke_hexagon(clip, cmd.p, src);
                }
                AME_DRAW_STAR => {
                    self.fill_star(clip, cmd.p, src);
                }
                AME_DRAW_STAR_OUTLINE => {
                    self.stroke_star(clip, cmd.p, src);
                }
                AME_DRAW_PENTAGON => {
                    self.fill_regular_polygon(clip, cmd.p, 5, src);
                }
                AME_DRAW_PENTAGON_OUTLINE => {
                    self.stroke_regular_polygon(clip, cmd.p, 5, src);
                }
                AME_DRAW_OCTAGON => {
                    self.fill_regular_polygon(clip, cmd.p, 8, src);
                }
                AME_DRAW_OCTAGON_OUTLINE => {
                    self.stroke_regular_polygon(clip, cmd.p, 8, src);
                }
                AME_DRAW_ARROW => {
                    self.draw_arrow(clip, cmd.p, src);
                }
                AME_DRAW_DASHED_LINE => {
                    self.draw_dashed_line(clip, cmd.p, src);
                }
                AME_DRAW_PARALLELOGRAM => {
                    self.fill_parallelogram(clip, cmd.p, src);
                }
                AME_DRAW_PARALLELOGRAM_OUTLINE => {
                    self.stroke_parallelogram(clip, cmd.p, src);
                }
                AME_DRAW_TRAPEZOID => {
                    self.fill_trapezoid(clip, cmd.p, src);
                }
                AME_DRAW_TRAPEZOID_OUTLINE => {
                    self.stroke_trapezoid(clip, cmd.p, src);
                }
                AME_DRAW_DOUBLE_ARROW => {
                    self.draw_double_arrow(clip, cmd.p, src);
                }
                AME_DRAW_DOTTED_LINE => {
                    self.draw_dotted_line(clip, cmd.p, src);
                }
                AME_DRAW_CHEVRON => {
                    self.draw_chevron(clip, cmd.p, src);
                }
                AME_DRAW_RIGHT_TRIANGLE => {
                    self.fill_right_triangle(clip, cmd.p, src);
                }
                AME_DRAW_RIGHT_TRIANGLE_OUTLINE => {
                    self.stroke_right_triangle(clip, cmd.p, src);
                }
                AME_DRAW_CIRCLE_SEGMENT => {
                    self.fill_circle_segment(clip, cmd.p, src);
                }
                AME_DRAW_REGULAR_POLYGON => {
                    self.fill_ngon(clip, cmd.p, src);
                }
                AME_DRAW_REGULAR_POLYGON_OUTLINE => {
                    self.stroke_ngon(clip, cmd.p, src);
                }
                _ => {}
            }
        }
        self.last_command_count = cmds.len();
    }
}

/// Allocate a new RGBA8 canvas surface. Returns null when dimensions are zero or overflow.
#[unsafe(no_mangle)]
pub extern "C" fn ame_canvas_new(width: u32, height: u32) -> *mut FfiCanvas {
    catch_unwind(|| {
        FfiCanvas::new(width, height)
            .map(|canvas| Box::into_raw(Box::new(canvas)))
            .unwrap_or(ptr::null_mut())
    })
    .unwrap_or(ptr::null_mut())
}

/// Destroy a canvas handle; null is accepted.
///
/// # Safety
/// Non-null `canvas` must be a live handle returned by `ame_canvas_new` and freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_free(canvas: *mut FfiCanvas) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !canvas.is_null() {
            // SAFETY: handle was allocated by ame_canvas_new and is freed once.
            drop(unsafe { Box::from_raw(canvas) });
        }
    }));
}

/// Resize the canvas and clear it to transparent black without reallocating the handle.
/// Returns 1 on success, 0 on null, zero dimensions, or overflow.
///
/// # Safety
/// `canvas` must be null or a live mutable handle returned by `ame_canvas_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_resize(canvas: *mut FfiCanvas, width: u32, height: u32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return 0;
        }
        let Some(len) = checked_rgba_len(width, height) else {
            return 0;
        };
        // SAFETY: caller provides a live mutable canvas handle.
        let canvas = unsafe { &mut *canvas };
        canvas.width = width;
        canvas.height = height;
        canvas.rgba.clear();
        canvas.rgba.resize(len, 0);
        canvas.last_command_count = 0;
        1
    }))
    .unwrap_or(0)
}

/// Fill the entire canvas with a packed `0xRRGGBBAA` color. Returns 1 on success, 0 on null.
///
/// # Safety
/// `canvas` must be null or a live mutable handle returned by `ame_canvas_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_clear(canvas: *mut FfiCanvas, color_rgba: u32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return 0;
        }
        // SAFETY: caller provides a live mutable canvas handle.
        let canvas = unsafe { &mut *canvas };
        let px = unpack_rgba(color_rgba);
        for chunk in canvas.rgba.as_chunks_mut::<4>().0 {
            chunk.copy_from_slice(&px);
        }
        canvas.last_command_count = 0;
        1
    }))
    .unwrap_or(0)
}

/// Replace the canvas pixel buffer from a tightly packed RGBA8 slice without JSON overhead.
/// Returns 1 on success, 0 on invalid arguments, dimension overflow, or length mismatch.
///
/// # Safety
/// `canvas` must be null or a live mutable handle; `pixels` must be null or readable
/// for `byte_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_set_rgba(
    canvas: *mut FfiCanvas,
    width: u32,
    height: u32,
    pixels: *const u8,
    byte_len: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() || pixels.is_null() {
            return 0;
        }
        let Some(expected) = checked_rgba_len(width, height) else {
            return 0;
        };
        if byte_len != expected {
            return 0;
        }
        // SAFETY: caller guarantees `pixels` is readable for `byte_len` bytes.
        let slice = unsafe { std::slice::from_raw_parts(pixels, byte_len) };
        let canvas = unsafe { &mut *canvas };
        canvas.width = width;
        canvas.height = height;
        canvas.rgba.resize(expected, 0);
        canvas.rgba.copy_from_slice(slice);
        canvas.last_command_count = 0;
        1
    }))
    .unwrap_or(0)
}

/// Alpha-blend a tightly packed RGBA8 image sprite onto the canvas at `(dst_x, dst_y)`.
/// Pixels outside the canvas bounds are clipped cleanly. Returns 1 on success, 0 on
/// null handle/buffer, zero dimensions, dimension overflow, or length mismatch.
///
/// # Safety
/// `canvas` must be null or a live mutable handle; `src_pixels` must be null or readable
/// for `src_byte_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_blit_rgba(
    canvas: *mut FfiCanvas,
    dst_x: i32,
    dst_y: i32,
    src_w: u32,
    src_h: u32,
    src_pixels: *const u8,
    src_byte_len: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() || src_pixels.is_null() {
            return 0;
        }
        let Some(expected) = checked_rgba_len(src_w, src_h) else {
            return 0;
        };
        if src_byte_len != expected {
            return 0;
        }
        // SAFETY: caller guarantees `src_pixels` is readable for `src_byte_len` bytes.
        let src = unsafe { std::slice::from_raw_parts(src_pixels, src_byte_len) };
        let canvas = unsafe { &mut *canvas };
        let clip = canvas.full_clip();
        let sw = src_w as usize;
        for sy in 0..src_h as usize {
            let Some(ty) = i32::try_from(sy).ok().and_then(|v| dst_y.checked_add(v)) else {
                continue;
            };
            if ty < clip.y0 || ty >= clip.y1 {
                continue;
            }
            for sx in 0..sw {
                let Some(tx) = i32::try_from(sx).ok().and_then(|v| dst_x.checked_add(v)) else {
                    continue;
                };
                if tx < clip.x0 || tx >= clip.x1 {
                    continue;
                }
                let idx = (sy * sw + sx) * 4;
                canvas.blend_pixel(
                    tx,
                    ty,
                    clip,
                    [src[idx], src[idx + 1], src[idx + 2], src[idx + 3]],
                );
            }
        }
        1
    }))
    .unwrap_or(0)
}

/// Alpha-blend a sub-rectangle of a tightly packed RGBA8 sprite onto the canvas,
/// scaling it to `(dst_w, dst_h)` at `(dst_x, dst_y)` with nearest-neighbor sampling.
/// Destination pixels outside the canvas bounds are clipped cleanly. Returns 1 on success,
/// 0 on null handle/buffer, zero dimensions, out-of-bounds source region, overflow, or
/// length mismatch.
///
/// # Safety
/// `canvas` must be null or a live mutable handle; `src_pixels` must be null or readable
/// for `src_byte_len` bytes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn ame_canvas_blit_rgba_region(
    canvas: *mut FfiCanvas,
    src_w: u32,
    src_h: u32,
    src_pixels: *const u8,
    src_byte_len: usize,
    src_x: u32,
    src_y: u32,
    region_w: u32,
    region_h: u32,
    dst_x: i32,
    dst_y: i32,
    dst_w: u32,
    dst_h: u32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() || src_pixels.is_null() {
            return 0;
        }
        if region_w == 0 || region_h == 0 || dst_w == 0 || dst_h == 0 {
            return 0;
        }
        let Some(expected) = checked_rgba_len(src_w, src_h) else {
            return 0;
        };
        if src_byte_len != expected {
            return 0;
        }
        let (Some(src_x_end), Some(src_y_end)) =
            (src_x.checked_add(region_w), src_y.checked_add(region_h))
        else {
            return 0;
        };
        if src_x_end > src_w || src_y_end > src_h {
            return 0;
        }
        // SAFETY: caller guarantees `src_pixels` is readable for `src_byte_len` bytes.
        let src = unsafe { std::slice::from_raw_parts(src_pixels, src_byte_len) };
        let canvas = unsafe { &mut *canvas };
        let clip = canvas.full_clip();
        let sw = src_w as usize;
        let rw = u64::from(region_w);
        let rh = u64::from(region_h);
        let dw = u64::from(dst_w);
        let dh = u64::from(dst_h);
        for dy in 0..dst_h {
            let Some(ty) = i32::try_from(dy).ok().and_then(|v| dst_y.checked_add(v)) else {
                continue;
            };
            if ty < clip.y0 || ty >= clip.y1 {
                continue;
            }
            let sy = (src_y as usize) + ((u64::from(dy) * rh) / dh) as usize;
            for dx in 0..dst_w {
                let Some(tx) = i32::try_from(dx).ok().and_then(|v| dst_x.checked_add(v)) else {
                    continue;
                };
                if tx < clip.x0 || tx >= clip.x1 {
                    continue;
                }
                let sx = (src_x as usize) + ((u64::from(dx) * rw) / dw) as usize;
                let idx = (sy * sw + sx) * 4;
                canvas.blend_pixel(
                    tx,
                    ty,
                    clip,
                    [src[idx], src[idx + 1], src[idx + 2], src[idx + 3]],
                );
            }
        }
        1
    }))
    .unwrap_or(0)
}

/// Copy the tightly packed RGBA8 buffer into a caller-owned output buffer.
/// Returns 1 on success, 0 on null handle/buffer or insufficient `out_byte_len`.
///
/// # Safety
/// `canvas` must be null or a live handle; `out_pixels` must be null or writable
/// for `out_byte_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_copy_rgba(
    canvas: *const FfiCanvas,
    out_pixels: *mut u8,
    out_byte_len: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() || out_pixels.is_null() {
            return 0;
        }
        // SAFETY: caller guarantees `canvas` is live and `out_pixels` is writable for `out_byte_len`.
        let canvas = unsafe { &*canvas };
        if out_byte_len < canvas.rgba.len() {
            return 0;
        }
        let dst = unsafe { std::slice::from_raw_parts_mut(out_pixels, canvas.rgba.len()) };
        dst.copy_from_slice(&canvas.rgba);
        1
    }))
    .unwrap_or(0)
}

/// Execute a flat array of fixed-size `AmeDrawCmd` commands directly into the canvas buffer.
/// Returns 1 on success, 0 on null handle or invalid command pointer.
///
/// # Safety
/// `canvas` must be null or a live mutable handle. When `count > 0`, `cmds` must be
/// non-null, properly aligned, and readable for `count` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_submit_commands(
    canvas: *mut FfiCanvas,
    cmds: *const AmeDrawCmd,
    count: usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return 0;
        }
        if count > 0 && cmds.is_null() {
            return 0;
        }
        let canvas = unsafe { &mut *canvas };
        let slice = if count == 0 {
            &[]
        } else {
            // SAFETY: caller guarantees `cmds` is readable for `count` items.
            unsafe { std::slice::from_raw_parts(cmds, count) }
        };
        canvas.execute(slice);
        1
    }))
    .unwrap_or(0)
}

/// Borrow a read-only pointer to the tightly packed RGBA8 buffer (zero copy).
/// Valid until the next mutating call (`resize` / `set_rgba` / `free`) on this canvas.
///
/// # Safety
/// `canvas` must be null or a live handle; any non-null out-pointers must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_rgba_ptr(
    canvas: *const FfiCanvas,
    out_width: *mut u32,
    out_height: *mut u32,
    out_byte_len: *mut usize,
) -> *const u8 {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return ptr::null();
        }
        let canvas = unsafe { &*canvas };
        if !out_width.is_null() {
            unsafe { *out_width = canvas.width };
        }
        if !out_height.is_null() {
            unsafe { *out_height = canvas.height };
        }
        if !out_byte_len.is_null() {
            unsafe { *out_byte_len = canvas.rgba.len() };
        }
        canvas.rgba.as_ptr()
    }))
    .unwrap_or(ptr::null())
}

/// Return the number of commands executed by the most recent `ame_canvas_submit_commands`.
///
/// # Safety
/// `canvas` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_canvas_command_count(canvas: *const FfiCanvas) -> usize {
    catch_unwind(AssertUnwindSafe(|| {
        if canvas.is_null() {
            return 0;
        }
        unsafe { (*canvas).last_command_count }
    }))
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_cmd_layout_is_32_bytes() {
        assert_eq!(std::mem::size_of::<AmeDrawCmd>(), 32);
    }

    #[test]
    fn ffi_canvas_accessors_match_buffer() {
        let mut canvas = FfiCanvas::new(4, 3).expect("valid dimensions");
        assert_eq!(canvas.size(), (4, 3));
        assert_eq!(canvas.rgba().len(), 4 * 3 * 4);
        assert_eq!(canvas.last_command_count(), 0);
        canvas.execute(&[AmeDrawCmd {
            kind: AME_DRAW_RECT,
            color_rgba: 0x1122_33FF,
            p: [0.0, 0.0, 2.0, 2.0, 0.0, 0.0],
        }]);
        assert_eq!(canvas.last_command_count(), 1);
        assert_eq!(&canvas.rgba()[0..4], &[0x11, 0x22, 0x33, 0xFF]);
    }

    #[test]
    fn canvas_rgba_upload_and_draw_commands_work() {
        unsafe {
            assert!(ame_canvas_new(0, 10).is_null());
            assert!(ame_canvas_new(u32::MAX, u32::MAX).is_null());

            let canvas = ame_canvas_new(16, 16);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_PUSH,
                    color_rgba: 0,
                    p: [2.0, 2.0, 8.0, 8.0, 0.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_RECT,
                    color_rgba: 0xFF00_00FF,
                    p: [0.0, 0.0, 16.0, 16.0, 0.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_POP,
                    color_rgba: 0,
                    p: [0.0; 6],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_CIRCLE,
                    color_rgba: 0x00FF_00FF,
                    p: [12.0, 12.0, 2.0, 0.0, 0.0, 0.0],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );
            assert_eq!(ame_canvas_command_count(canvas), cmds.len());

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            assert!(!ptr.is_null());
            assert_eq!((w, h, len), (16, 16, 16 * 16 * 4));
            let buf = std::slice::from_raw_parts(ptr, len);

            // Clipped outside (0,0) stays black
            assert_eq!(&buf[0..4], &[0, 0, 0, 255]);
            // Inside clip (4,4) is red
            let red_idx = (4 * 16 + 4) * 4;
            assert_eq!(&buf[red_idx..red_idx + 4], &[255, 0, 0, 255]);
            // Circle center (12,12) is green
            let green_idx = (12 * 16 + 12) * 4;
            assert_eq!(&buf[green_idx..green_idx + 4], &[0, 255, 0, 255]);

            // Copy out rejects too-small buffer, succeeds for exact size
            let mut small = [0u8; 4];
            assert_eq!(
                ame_canvas_copy_rgba(canvas, small.as_mut_ptr(), small.len()),
                0
            );
            let mut copied = vec![0u8; len];
            assert_eq!(
                ame_canvas_copy_rgba(canvas, copied.as_mut_ptr(), copied.len()),
                1
            );
            assert_eq!(copied.as_slice(), buf);

            // Bad length rejected
            assert_eq!(ame_canvas_set_rgba(canvas, 2, 2, [1u8; 4].as_ptr(), 4), 0);
            // Valid upload replaces buffer
            let pixels = [42u8; 16];
            assert_eq!(
                ame_canvas_set_rgba(canvas, 2, 2, pixels.as_ptr(), pixels.len()),
                1
            );
            let ptr2 = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            assert_eq!((w, h, len), (2, 2, 16));
            assert_eq!(std::slice::from_raw_parts(ptr2, len), &pixels);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_resize_and_outline_commands_work() {
        unsafe {
            let canvas = ame_canvas_new(4, 4);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_resize(canvas, 0, 4), 0);
            assert_eq!(ame_canvas_resize(canvas, 20, 20), 1);
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                AmeDrawCmd {
                    kind: AME_DRAW_RECT_OUTLINE,
                    color_rgba: 0x0000_FFFF,
                    p: [1.0, 1.0, 6.0, 6.0, 1.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_CIRCLE_OUTLINE,
                    color_rgba: 0xFFFF_00FF,
                    p: [14.5, 14.5, 4.0, 1.0, 0.0, 0.0],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            assert_eq!((w, h, len), (20, 20, 20 * 20 * 4));
            let buf = std::slice::from_raw_parts(ptr, len);

            // Rect outline edge (1,1) is blue, interior (3,3) stays black
            let edge_idx = (20 + 1) * 4;
            assert_eq!(&buf[edge_idx..edge_idx + 4], &[0, 0, 255, 255]);
            let inner_idx = (3 * 20 + 3) * 4;
            assert_eq!(&buf[inner_idx..inner_idx + 4], &[0, 0, 0, 255]);

            // Circle outline center (14,14) stays black, rim (18,14) is yellow
            let center_idx = (14 * 20 + 14) * 4;
            assert_eq!(&buf[center_idx..center_idx + 4], &[0, 0, 0, 255]);
            let rim_idx = (14 * 20 + 18) * 4;
            assert_eq!(&buf[rim_idx..rim_idx + 4], &[255, 255, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_rounded_rect_outline_leaves_corners_and_center_clear() {
        unsafe {
            let canvas = ame_canvas_new(24, 24);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmd = AmeDrawCmd {
                kind: AME_DRAW_ROUNDED_RECT_OUTLINE,
                color_rgba: 0xFF88_00FF,
                p: [2.0, 2.0, 20.0, 20.0, 6.0, 2.0],
            };
            assert_eq!(ame_canvas_submit_commands(canvas, &cmd, 1), 1);

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);

            // Outer bounding corner (2,2) stays black due to corner radius 6
            let corner_idx = (2 * 24 + 2) * 4;
            assert_eq!(&buf[corner_idx..corner_idx + 4], &[0, 0, 0, 255]);
            // Top straight edge midpoint (12,2) is orange
            let edge_idx = (2 * 24 + 12) * 4;
            assert_eq!(&buf[edge_idx..edge_idx + 4], &[255, 136, 0, 255]);
            // Center (12,12) stays black
            let center_idx = (12 * 24 + 12) * 4;
            assert_eq!(&buf[center_idx..center_idx + 4], &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_rounded_rect_line_and_alpha_blend_work() {
        unsafe {
            let canvas = ame_canvas_new(24, 24);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                // Filled rounded rect at (2,2) size 12x12 radius 4
                AmeDrawCmd {
                    kind: AME_DRAW_ROUNDED_RECT,
                    color_rgba: 0x0080_FFFF,
                    p: [2.0, 2.0, 12.0, 12.0, 4.0, 0.0],
                },
                // Horizontal red line along row 20 from x=2 to x=18, thickness 2
                AmeDrawCmd {
                    kind: AME_DRAW_LINE,
                    color_rgba: 0xFF00_00FF,
                    p: [2.0, 20.5, 18.0, 20.5, 2.0, 0.0],
                },
                // Translucent white rect outline (50% alpha) — corners must not double-blend
                AmeDrawCmd {
                    kind: AME_DRAW_RECT_OUTLINE,
                    color_rgba: 0xFFFF_FF80,
                    p: [15.0, 2.0, 6.0, 6.0, 1.0, 0.0],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);

            // Rounded rect outer corner (2,2) stays black; center (8,8) is filled
            let rr_corner = (2 * 24 + 2) * 4;
            assert_eq!(&buf[rr_corner..rr_corner + 4], &[0, 0, 0, 255]);
            let rr_center = (8 * 24 + 8) * 4;
            assert_eq!(&buf[rr_center..rr_center + 4], &[0, 128, 255, 255]);

            // Line midpoint (10,20) is red; outside endpoint (22,20) stays black
            let line_mid = (20 * 24 + 10) * 4;
            assert_eq!(&buf[line_mid..line_mid + 4], &[255, 0, 0, 255]);
            let line_out = (20 * 24 + 22) * 4;
            assert_eq!(&buf[line_out..line_out + 4], &[0, 0, 0, 255]);

            // Translucent stroke corner (15,2) matches straight edge (17,2)
            let stroke_corner = (2 * 24 + 15) * 4;
            let stroke_edge = (2 * 24 + 17) * 4;
            assert_eq!(
                &buf[stroke_corner..stroke_corner + 4],
                &buf[stroke_edge..stroke_edge + 4]
            );
            assert!(buf[stroke_corner] > 0 && buf[stroke_corner] < 200);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_nested_clip_non_finite_and_null_handles_are_safe() {
        unsafe {
            // Null handle guards
            ame_canvas_free(ptr::null_mut());
            assert_eq!(ame_canvas_resize(ptr::null_mut(), 8, 8), 0);
            assert_eq!(ame_canvas_clear(ptr::null_mut(), 0xFFFF_FFFF), 0);
            assert_eq!(
                ame_canvas_set_rgba(ptr::null_mut(), 1, 1, [0u8; 4].as_ptr(), 4),
                0
            );
            assert_eq!(
                ame_canvas_copy_rgba(ptr::null(), [0u8; 4].as_mut_ptr(), 4),
                0
            );
            assert_eq!(
                ame_canvas_submit_commands(ptr::null_mut(), ptr::null(), 0),
                0
            );
            assert!(
                ame_canvas_rgba_ptr(
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut()
                )
                .is_null()
            );
            assert_eq!(ame_canvas_command_count(ptr::null()), 0);

            let canvas = ame_canvas_new(16, 16);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            // Null cmds pointer with non-zero count is rejected
            assert_eq!(ame_canvas_submit_commands(canvas, ptr::null(), 1), 0);

            let cmds = [
                // Nested clips intersect to [4..10, 4..10]
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_PUSH,
                    color_rgba: 0,
                    p: [2.0, 2.0, 8.0, 8.0, 0.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_PUSH,
                    color_rgba: 0,
                    p: [4.0, 4.0, 10.0, 10.0, 0.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_RECT,
                    color_rgba: 0x00FF_FFFF,
                    p: [0.0, 0.0, 16.0, 16.0, 0.0, 0.0],
                },
                // Non-finite inputs are ignored cleanly
                AmeDrawCmd {
                    kind: AME_DRAW_RECT,
                    color_rgba: 0xFF00_00FF,
                    p: [f32::NAN, 0.0, 4.0, 4.0, 0.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_LINE,
                    color_rgba: 0xFF00_00FF,
                    p: [0.0, 0.0, f32::INFINITY, 5.0, 2.0, 0.0],
                },
                // Extra pops cannot pop the root clip
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_POP,
                    color_rgba: 0,
                    p: [0.0; 6],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_POP,
                    color_rgba: 0,
                    p: [0.0; 6],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_POP,
                    color_rgba: 0,
                    p: [0.0; 6],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);

            // (3,3) is inside first clip but outside intersection -> stays black
            let outside = (3 * 16 + 3) * 4;
            assert_eq!(&buf[outside..outside + 4], &[0, 0, 0, 255]);
            // (5,5) is inside intersection -> cyan
            let inside = (5 * 16 + 5) * 4;
            assert_eq!(&buf[inside..inside + 4], &[0, 255, 255, 255]);
            // (11,11) is inside second clip but outside first -> stays black
            let outside2 = (11 * 16 + 11) * 4;
            assert_eq!(&buf[outside2..outside2 + 4], &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_blit_rgba_clips_and_alpha_blends() {
        unsafe {
            assert_eq!(
                ame_canvas_blit_rgba(ptr::null_mut(), 0, 0, 1, 1, [0u8; 4].as_ptr(), 4),
                0
            );
            let canvas = ame_canvas_new(8, 8);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            // Reject mismatched byte length
            assert_eq!(
                ame_canvas_blit_rgba(canvas, 0, 0, 2, 2, [255u8; 4].as_ptr(), 4),
                0
            );

            // 2x2 red sprite, second row 50% alpha, blitted partially off-left at (-1, 2)
            let sprite: [u8; 16] = [
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 128, 255, 255, 255, 0,
            ];
            assert_eq!(
                ame_canvas_blit_rgba(canvas, -1, 2, 2, 2, sprite.as_ptr(), sprite.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);

            // Sprite (1,0) green lands at canvas (0,2); sprite (0,0) red is clipped
            let g_idx = (2 * 8) * 4;
            assert_eq!(&buf[g_idx..g_idx + 4], &[0, 255, 0, 255]);
            // Sprite (1,1) transparent leaves canvas (0,3) black
            let t_idx = (3 * 8) * 4;
            assert_eq!(&buf[t_idx..t_idx + 4], &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_blit_rgba_region_crops_scales_and_validates() {
        unsafe {
            let canvas = ame_canvas_new(8, 8);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            // 2x2 atlas: top-left red, top-right green, bottom-left blue, bottom-right transparent
            let atlas: [u8; 16] = [
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0,
            ];

            // Reject null, zero region/dst, out-of-bounds region, and wrong byte length
            assert_eq!(
                ame_canvas_blit_rgba_region(
                    ptr::null_mut(),
                    2,
                    2,
                    atlas.as_ptr(),
                    atlas.len(),
                    0,
                    0,
                    1,
                    1,
                    0,
                    0,
                    2,
                    2
                ),
                0
            );
            assert_eq!(
                ame_canvas_blit_rgba_region(
                    canvas,
                    2,
                    2,
                    atlas.as_ptr(),
                    atlas.len(),
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    2,
                    2
                ),
                0
            );
            assert_eq!(
                ame_canvas_blit_rgba_region(
                    canvas,
                    2,
                    2,
                    atlas.as_ptr(),
                    atlas.len(),
                    1,
                    0,
                    2,
                    1,
                    0,
                    0,
                    2,
                    2
                ),
                0
            );
            assert_eq!(
                ame_canvas_blit_rgba_region(
                    canvas,
                    2,
                    2,
                    atlas.as_ptr(),
                    4,
                    0,
                    0,
                    1,
                    1,
                    0,
                    0,
                    2,
                    2
                ),
                0
            );

            // Crop top-right green pixel (1,0,1,1) and scale to 3x3 at (2, 1)
            assert_eq!(
                ame_canvas_blit_rgba_region(
                    canvas,
                    2,
                    2,
                    atlas.as_ptr(),
                    atlas.len(),
                    1,
                    0,
                    1,
                    1,
                    2,
                    1,
                    3,
                    3
                ),
                1
            );

            // Crop bottom-left blue pixel (0,1,1,1) and blit partially off-right to (7, 0) size 2x2
            assert_eq!(
                ame_canvas_blit_rgba_region(
                    canvas,
                    2,
                    2,
                    atlas.as_ptr(),
                    atlas.len(),
                    0,
                    1,
                    1,
                    1,
                    7,
                    0,
                    2,
                    2
                ),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);

            // Green scaled region covers (2..5, 1..4)
            for y in 1..4 {
                for x in 2..5 {
                    let i = (y * 8 + x) * 4;
                    assert_eq!(&buf[i..i + 4], &[0, 255, 0, 255]);
                }
            }
            // Outside green region stays black
            let out_i = (8 + 1) * 4;
            assert_eq!(&buf[out_i..out_i + 4], &[0, 0, 0, 255]);
            // Clipped blue pixel lands at (7,0) and (7,1)
            assert_eq!(&buf[(7) * 4..(7) * 4 + 4], &[0, 0, 255, 255]);
            assert_eq!(&buf[(8 + 7) * 4..(8 + 7) * 4 + 4], &[0, 0, 255, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_ellipse_and_triangle_render_and_clip() {
        unsafe {
            let canvas = ame_canvas_new(16, 16);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                // Filled red ellipse centered at (4, 8) with rx=3, ry=5
                AmeDrawCmd {
                    kind: AME_DRAW_ELLIPSE,
                    color_rgba: 0xFF00_00FF,
                    p: [4.0, 8.0, 3.0, 5.0, 0.0, 0.0],
                },
                // Stroked green ellipse centered at (11, 8) with rx=4, ry=5, thickness=1.5
                AmeDrawCmd {
                    kind: AME_DRAW_ELLIPSE_OUTLINE,
                    color_rgba: 0x00FF_00FF,
                    p: [11.0, 8.0, 4.0, 5.0, 1.5, 0.0],
                },
                // Blue triangle (CW winding) in top-left clipped to (0,0,8,4)
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_PUSH,
                    color_rgba: 0,
                    p: [0.0, 0.0, 8.0, 4.0, 0.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_TRIANGLE,
                    color_rgba: 0x0000_FFFF,
                    p: [0.0, 0.0, 8.0, 0.0, 4.0, 8.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_CLIP_POP,
                    color_rgba: 0,
                    p: [0.0; 6],
                },
                // Degenerate collinear triangle should be a no-op
                AmeDrawCmd {
                    kind: AME_DRAW_TRIANGLE,
                    color_rgba: 0xFFFF_FFFF,
                    p: [0.0, 15.0, 8.0, 15.0, 15.0, 15.0],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 16 + x) * 4;
                &buf[i..i + 4]
            };

            // Center of red ellipse is red
            assert_eq!(px(4, 8), &[255, 0, 0, 255]);
            // Center of green ellipse outline stays black (hollow)
            assert_eq!(px(11, 8), &[0, 0, 0, 255]);
            // Edge of green ellipse outline is green
            assert_eq!(px(11, 3), &[0, 255, 0, 255]);
            // Triangle inside clip is blue
            assert_eq!(px(4, 1), &[0, 0, 255, 255]);
            // Triangle below clip stays black
            assert_eq!(px(4, 14), &[0, 0, 0, 255]);
            // Degenerate triangle row stays black
            assert_eq!(px(8, 15), &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_triangle_outline_and_arc_render_and_clip() {
        unsafe {
            let canvas = ame_canvas_new(24, 24);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                // Hollow red triangle outline
                AmeDrawCmd {
                    kind: AME_DRAW_TRIANGLE_OUTLINE,
                    color_rgba: 0xFF00_00FF,
                    p: [2.0, 2.0, 10.0, 2.0, 6.0, 10.0],
                },
                // Green arc covering 0..PI/2 (bottom-right quadrant in screen coords)
                AmeDrawCmd {
                    kind: AME_DRAW_ARC,
                    color_rgba: 0x00FF_00FF,
                    p: [12.0, 12.0, 7.0, 0.0, std::f32::consts::FRAC_PI_2, 2.0],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 24 + x) * 4;
                &buf[i..i + 4]
            };

            // Top edge of triangle outline is red; interior is black
            assert_eq!(px(6, 2), &[255, 0, 0, 255]);
            assert_eq!(px(6, 5), &[0, 0, 0, 255]);
            // Arc hits right-middle (19, 12) and bottom-middle (12, 19), misses top (12, 5)
            assert_eq!(px(19, 12), &[0, 255, 0, 255]);
            assert_eq!(px(12, 19), &[0, 255, 0, 255]);
            assert_eq!(px(12, 5), &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_pie_and_quad_bezier_render_correctly() {
        unsafe {
            let canvas = ame_canvas_new(24, 24);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                // Filled red pie slice covering 0..PI/2 (bottom-right quadrant)
                AmeDrawCmd {
                    kind: AME_DRAW_PIE,
                    color_rgba: 0xFF00_00FF,
                    p: [10.0, 10.0, 8.0, 0.0, std::f32::consts::FRAC_PI_2, 0.0],
                },
                // Blue quadratic bezier curve peaking at (12, 1.5) when control is (12, 0) from (2, 20) to (22, 20)
                AmeDrawCmd {
                    kind: AME_DRAW_QUAD_BEZIER,
                    color_rgba: 0x0000_FFFF,
                    p: [2.5, 20.5, 12.5, 0.5, 22.5, 20.5],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 24 + x) * 4;
                &buf[i..i + 4]
            };

            // Inside bottom-right pie wedge is red; top-left quadrant stays black
            assert_eq!(px(13, 13), &[255, 0, 0, 255]);
            assert_eq!(px(6, 6), &[0, 0, 0, 255]);
            // Bezier endpoints (2,20), (22,20) and midpoint t=0.5 -> (12, 10) are blue
            assert_eq!(px(2, 20), &[0, 0, 255, 255]);
            assert_eq!(px(22, 20), &[0, 0, 255, 255]);
            assert_eq!(px(12, 10), &[0, 0, 255, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_pie_outline_and_ring_render_correctly() {
        unsafe {
            let canvas = ame_canvas_new(24, 24);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                // Red pie outline covering 0..PI/2 from (2.5, 2.5) radius 8, thickness 1.5
                AmeDrawCmd {
                    kind: AME_DRAW_PIE_OUTLINE,
                    color_rgba: 0xFF00_00FF,
                    p: [2.5, 2.5, 8.0, 0.0, std::f32::consts::FRAC_PI_2, 1.5],
                },
                // Green filled ring sector covering PI..2*PI (top half) centered at (12.5, 16.5) inner=3, outer=7
                AmeDrawCmd {
                    kind: AME_DRAW_RING,
                    color_rgba: 0x00FF_00FF,
                    p: [
                        12.5,
                        16.5,
                        3.0,
                        7.0,
                        std::f32::consts::PI,
                        std::f32::consts::TAU,
                    ],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 24 + x) * 4;
                &buf[i..i + 4]
            };

            // Pie outline radial edge at (6, 2) is red; interior (5, 5) stays black
            assert_eq!(px(6, 2), &[255, 0, 0, 255]);
            assert_eq!(px(5, 5), &[0, 0, 0, 255]);
            // Ring sector top band (12, 11) is green; inner hole (12, 16) stays black; bottom (12, 21) stays black
            assert_eq!(px(12, 11), &[0, 255, 0, 255]);
            assert_eq!(px(12, 16), &[0, 0, 0, 255]);
            assert_eq!(px(12, 21), &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_extended_primitives_19_to_24_render_correctly() {
        unsafe {
            let canvas = ame_canvas_new(32, 32);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                // 19: Red ring outline at (8.5, 8.5) inner=3, outer=6, thickness=1.5
                AmeDrawCmd {
                    kind: AME_DRAW_RING_OUTLINE,
                    color_rgba: 0xFF00_00FF,
                    p: [8.5, 8.5, 3.0, 6.0, 1.5, 0.0],
                },
                // 20: Green filled capsule from (18.5, 5.5) to (26.5, 5.5), radius=2.5
                AmeDrawCmd {
                    kind: AME_DRAW_CAPSULE,
                    color_rgba: 0x00FF_00FF,
                    p: [18.5, 5.5, 26.5, 5.5, 2.5, 0.0],
                },
                // 21: Blue outlined capsule from (18.5, 13.5) to (26.5, 13.5), radius=3.0, thickness=1.2
                AmeDrawCmd {
                    kind: AME_DRAW_CAPSULE_OUTLINE,
                    color_rgba: 0x0000_FFFF,
                    p: [18.5, 13.5, 26.5, 13.5, 3.0, 1.2],
                },
                // 22: Yellow cross centered at (8.5, 23.5), half_size=4.0, thickness=1.0
                AmeDrawCmd {
                    kind: AME_DRAW_CROSS,
                    color_rgba: 0xFFFF_00FF,
                    p: [8.5, 23.5, 4.0, 1.0, 0.0, 0.0],
                },
                // 23: Cyan filled diamond centered at (20.5, 24.5), hw=4.0, hh=4.0
                AmeDrawCmd {
                    kind: AME_DRAW_DIAMOND,
                    color_rgba: 0x00FF_FFFF,
                    p: [20.5, 24.5, 4.0, 4.0, 0.0, 0.0],
                },
                // 24: Magenta outlined diamond centered at (28.5, 24.5), hw=3.0, hh=4.0, thickness=1.0
                AmeDrawCmd {
                    kind: AME_DRAW_DIAMOND_OUTLINE,
                    color_rgba: 0xFF00_FFFF,
                    p: [28.5, 24.5, 3.0, 4.0, 1.0, 0.0],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 32 + x) * 4;
                &buf[i..i + 4]
            };

            // Ring outline hits outer (14, 8) and inner (11, 8), leaves center (8, 8) black
            assert_eq!(px(14, 8), &[255, 0, 0, 255]);
            assert_eq!(px(11, 8), &[255, 0, 0, 255]);
            assert_eq!(px(8, 8), &[0, 0, 0, 255]);
            // Filled capsule center (22, 5) is green
            assert_eq!(px(22, 5), &[0, 255, 0, 255]);
            // Outlined capsule top edge (22, 10) is blue, center (22, 13) is black
            assert_eq!(px(22, 10), &[0, 0, 255, 255]);
            assert_eq!(px(22, 13), &[0, 0, 0, 255]);
            // Cross center (8, 23) and arms (5, 23), (8, 20) are yellow; corner (5, 20) is black
            assert_eq!(px(8, 23), &[255, 255, 0, 255]);
            assert_eq!(px(5, 23), &[255, 255, 0, 255]);
            assert_eq!(px(8, 20), &[255, 255, 0, 255]);
            assert_eq!(px(5, 20), &[0, 0, 0, 255]);
            // Filled diamond center (20, 24) is cyan; corner (16, 20) is black
            assert_eq!(px(20, 24), &[0, 255, 255, 255]);
            assert_eq!(px(16, 20), &[0, 0, 0, 255]);
            // Outlined diamond top vertex (28, 20) is magenta; center (28, 24) is black
            assert_eq!(px(28, 20), &[255, 0, 255, 255]);
            assert_eq!(px(28, 24), &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_extended_primitives_25_to_30_render_correctly() {
        unsafe {
            let canvas = ame_canvas_new(48, 48);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                // 25: Red X-cross centered at (8.5, 8.5), half_size=4.0, thickness=1.5
                AmeDrawCmd {
                    kind: AME_DRAW_X_CROSS,
                    color_rgba: 0xFF00_00FF,
                    p: [8.5, 8.5, 4.0, 1.5, 0.0, 0.0],
                },
                // 26: Green checkmark centered at (24.5, 8.5), size=10.0, thickness=1.5
                AmeDrawCmd {
                    kind: AME_DRAW_CHECKMARK,
                    color_rgba: 0x00FF_00FF,
                    p: [24.5, 8.5, 10.0, 1.5, 0.0, 0.0],
                },
                // 27: Blue filled hexagon centered at (10.5, 24.5), radius=6.0, rot=0.0
                AmeDrawCmd {
                    kind: AME_DRAW_HEXAGON,
                    color_rgba: 0x0000_FFFF,
                    p: [10.5, 24.5, 6.0, 0.0, 0.0, 0.0],
                },
                // 28: Yellow outlined hexagon centered at (26.5, 24.5), radius=6.0, rot=0.0, t=1.5
                AmeDrawCmd {
                    kind: AME_DRAW_HEXAGON_OUTLINE,
                    color_rgba: 0xFFFF_00FF,
                    p: [26.5, 24.5, 6.0, 0.0, 1.5, 0.0],
                },
                // 29: Cyan filled 5-point star centered at (12.5, 39.5), outer=6.0, inner=2.5, rot=-PI/2
                AmeDrawCmd {
                    kind: AME_DRAW_STAR,
                    color_rgba: 0x00FF_FFFF,
                    p: [12.5, 39.5, 6.0, 2.5, -std::f32::consts::FRAC_PI_2, 0.0],
                },
                // 30: Magenta outlined 5-point star centered at (32.5, 39.5), outer=6.0, inner=2.5, rot=-PI/2, t=1.5
                AmeDrawCmd {
                    kind: AME_DRAW_STAR_OUTLINE,
                    color_rgba: 0xFF00_FFFF,
                    p: [32.5, 39.5, 6.0, 2.5, -std::f32::consts::FRAC_PI_2, 1.5],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 48 + x) * 4;
                &buf[i..i + 4]
            };

            // X-cross hits center (8, 8) and diagonal (5, 5), misses side (5, 8)
            assert_eq!(px(8, 8), &[255, 0, 0, 255]);
            assert_eq!(px(5, 5), &[255, 0, 0, 255]);
            assert_eq!(px(5, 8), &[0, 0, 0, 255]);
            // Checkmark hits vertex (23, 12) and misses top-left (20, 5)
            assert_eq!(px(23, 12), &[0, 255, 0, 255]);
            assert_eq!(px(20, 5), &[0, 0, 0, 255]);
            // Filled hexagon hits center (10, 24), misses outside corner (4, 18)
            assert_eq!(px(10, 24), &[0, 0, 255, 255]);
            assert_eq!(px(4, 18), &[0, 0, 0, 255]);
            // Outlined hexagon hits right vertex (32, 24), leaves center (26, 24) black
            assert_eq!(px(32, 24), &[255, 255, 0, 255]);
            assert_eq!(px(26, 24), &[0, 0, 0, 255]);
            // Filled star hits center (12, 39) and top spike (12, 35)
            assert_eq!(px(12, 39), &[0, 255, 255, 255]);
            assert_eq!(px(12, 35), &[0, 255, 255, 255]);
            // Outlined star hits top spike (32, 34), leaves center (32, 39) black
            assert_eq!(px(32, 34), &[255, 0, 255, 255]);
            assert_eq!(px(32, 39), &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_extended_primitives_31_to_36_render_correctly() {
        unsafe {
            let canvas = ame_canvas_new(64, 48);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                // 31: Red filled pentagon centered at (10.5, 10.5), r=6.0, rot=-PI/2
                AmeDrawCmd {
                    kind: AME_DRAW_PENTAGON,
                    color_rgba: 0xFF00_00FF,
                    p: [10.5, 10.5, 6.0, -std::f32::consts::FRAC_PI_2, 0.0, 0.0],
                },
                // 32: Green outlined pentagon centered at (28.5, 10.5), r=6.0, rot=-PI/2, t=1.5
                AmeDrawCmd {
                    kind: AME_DRAW_PENTAGON_OUTLINE,
                    color_rgba: 0x00FF_00FF,
                    p: [28.5, 10.5, 6.0, -std::f32::consts::FRAC_PI_2, 1.5, 0.0],
                },
                // 33: Blue filled octagon centered at (10.5, 28.5), r=6.0, rot=0.0
                AmeDrawCmd {
                    kind: AME_DRAW_OCTAGON,
                    color_rgba: 0x0000_FFFF,
                    p: [10.5, 28.5, 6.0, 0.0, 0.0, 0.0],
                },
                // 34: Yellow outlined octagon centered at (28.5, 28.5), r=6.0, rot=0.0, t=1.5
                AmeDrawCmd {
                    kind: AME_DRAW_OCTAGON_OUTLINE,
                    color_rgba: 0xFFFF_00FF,
                    p: [28.5, 28.5, 6.0, 0.0, 1.5, 0.0],
                },
                // 35: Cyan arrow from (40.5, 12.5) to (58.5, 12.5), head=6.0, t=2.0
                AmeDrawCmd {
                    kind: AME_DRAW_ARROW,
                    color_rgba: 0x00FF_FFFF,
                    p: [40.5, 12.5, 58.5, 12.5, 6.0, 2.0],
                },
                // 36: Magenta dashed line from (40.5, 30.5) to (60.5, 30.5), t=1.5, dash=4.0
                AmeDrawCmd {
                    kind: AME_DRAW_DASHED_LINE,
                    color_rgba: 0xFF00_FFFF,
                    p: [40.5, 30.5, 60.5, 30.5, 1.5, 4.0],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 64 + x) * 4;
                &buf[i..i + 4]
            };

            // Filled pentagon hits center (10, 10)
            assert_eq!(px(10, 10), &[255, 0, 0, 255]);
            // Outlined pentagon hits top vertex (28, 4), leaves center (28, 10) black
            assert_eq!(px(28, 4), &[0, 255, 0, 255]);
            assert_eq!(px(28, 10), &[0, 0, 0, 255]);
            // Filled octagon hits center (10, 28)
            assert_eq!(px(10, 28), &[0, 0, 255, 255]);
            // Outlined octagon hits right vertex (34, 28), leaves center (28, 28) black
            assert_eq!(px(34, 28), &[255, 255, 0, 255]);
            assert_eq!(px(28, 28), &[0, 0, 0, 255]);
            // Arrow hits shaft (45, 12) and arrowhead interior (55, 12)
            assert_eq!(px(45, 12), &[0, 255, 255, 255]);
            assert_eq!(px(55, 12), &[0, 255, 255, 255]);
            // Dashed line hits first dash (42, 30), skips gap (46, 30), hits second dash (50, 30)
            assert_eq!(px(42, 30), &[255, 0, 255, 255]);
            assert_eq!(px(46, 30), &[0, 0, 0, 255]);
            assert_eq!(px(50, 30), &[255, 0, 255, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_extended_primitives_37_to_42_render_correctly() {
        unsafe {
            let canvas = ame_canvas_new(64, 48);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                AmeDrawCmd {
                    kind: AME_DRAW_PARALLELOGRAM,
                    color_rgba: 0xFF00_00FF,
                    p: [4.0, 4.0, 12.0, 10.0, 4.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_PARALLELOGRAM_OUTLINE,
                    color_rgba: 0x00FF_00FF,
                    p: [24.0, 4.0, 12.0, 10.0, 4.0, 1.5],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_TRAPEZOID,
                    color_rgba: 0x0000_FFFF,
                    p: [12.0, 22.0, 8.0, 34.0, 16.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_TRAPEZOID_OUTLINE,
                    color_rgba: 0xFFFF_00FF,
                    p: [32.0, 22.0, 8.0, 34.0, 16.0, 1.5],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_DOUBLE_ARROW,
                    color_rgba: 0x00FF_FFFF,
                    p: [42.5, 12.5, 60.5, 12.5, 5.0, 2.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_DOTTED_LINE,
                    color_rgba: 0xFF00_FFFF,
                    p: [44.5, 30.5, 60.5, 30.5, 1.5, 6.0],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 64 + x) * 4;
                &buf[i..i + 4]
            };

            // Filled parallelogram hits center (12, 9)
            assert_eq!(px(12, 9), &[255, 0, 0, 255]);
            // Outlined parallelogram hits top edge (32, 4), leaves center (32, 9) black
            assert_eq!(px(32, 4), &[0, 255, 0, 255]);
            assert_eq!(px(32, 9), &[0, 0, 0, 255]);
            // Filled trapezoid hits center (12, 28)
            assert_eq!(px(12, 28), &[0, 0, 255, 255]);
            // Outlined trapezoid hits top edge (32, 22), leaves center (32, 28) black
            assert_eq!(px(32, 22), &[255, 255, 0, 255]);
            assert_eq!(px(32, 28), &[0, 0, 0, 255]);
            // Double arrow hits left head (45, 12), shaft (51, 12), right head (57, 12)
            assert_eq!(px(45, 12), &[0, 255, 255, 255]);
            assert_eq!(px(51, 12), &[0, 255, 255, 255]);
            assert_eq!(px(57, 12), &[0, 255, 255, 255]);
            // Dotted line hits first dot (44, 30), skips gap (47, 30), hits second dot (50, 30)
            assert_eq!(px(44, 30), &[255, 0, 255, 255]);
            assert_eq!(px(47, 30), &[0, 0, 0, 255]);
            assert_eq!(px(50, 30), &[255, 0, 255, 255]);

            ame_canvas_free(canvas);
        }
    }

    #[test]
    fn canvas_extended_primitives_43_to_48_render_correctly() {
        unsafe {
            let canvas = ame_canvas_new(64, 48);
            assert!(!canvas.is_null());
            assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

            let cmds = [
                AmeDrawCmd {
                    kind: AME_DRAW_CHEVRON,
                    color_rgba: 0xFF00_00FF,
                    p: [10.5, 10.5, 8.0, 0.0, 2.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_RIGHT_TRIANGLE,
                    color_rgba: 0x00FF_00FF,
                    p: [22.0, 4.0, 12.0, 12.0, 0.0, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_RIGHT_TRIANGLE_OUTLINE,
                    color_rgba: 0x0000_FFFF,
                    p: [40.0, 4.0, 12.0, 12.0, 1.5, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_CIRCLE_SEGMENT,
                    color_rgba: 0xFFFF_00FF,
                    p: [12.0, 32.0, 8.0, 0.0, std::f32::consts::PI, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_REGULAR_POLYGON,
                    color_rgba: 0x00FF_FFFF,
                    p: [32.0, 32.0, 7.0, 7.0, -std::f32::consts::FRAC_PI_2, 0.0],
                },
                AmeDrawCmd {
                    kind: AME_DRAW_REGULAR_POLYGON_OUTLINE,
                    color_rgba: 0xFF00_FFFF,
                    p: [52.0, 32.0, 7.0, 7.0, -std::f32::consts::FRAC_PI_2, 1.5],
                },
            ];
            assert_eq!(
                ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
                1
            );

            let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
            let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
            let buf = std::slice::from_raw_parts(ptr, len);
            let px = |x: usize, y: usize| -> &[u8] {
                let i = (y * 64 + x) * 4;
                &buf[i..i + 4]
            };

            // Chevron tip near (14, 10)
            assert_eq!(px(14, 10), &[255, 0, 0, 255]);
            // Filled right triangle hits bottom-left interior (25, 13), misses top-right (32, 5)
            assert_eq!(px(25, 13), &[0, 255, 0, 255]);
            assert_eq!(px(32, 5), &[0, 0, 0, 255]);
            // Outlined right triangle hits left edge (40, 10), leaves interior (43, 13) black
            assert_eq!(px(40, 10), &[0, 0, 255, 255]);
            assert_eq!(px(43, 13), &[0, 0, 0, 255]);
            // Circle segment (bottom half y >= 32) hits (12, 36), misses top half (12, 28)
            assert_eq!(px(12, 36), &[255, 255, 0, 255]);
            assert_eq!(px(12, 28), &[0, 0, 0, 255]);
            // Filled regular heptagon hits center (32, 32)
            assert_eq!(px(32, 32), &[0, 255, 255, 255]);
            // Outlined regular heptagon hits top vertex (52, 25), leaves center (52, 32) black
            assert_eq!(px(52, 25), &[255, 0, 255, 255]);
            assert_eq!(px(52, 32), &[0, 0, 0, 255]);

            ame_canvas_free(canvas);
        }
    }
}
