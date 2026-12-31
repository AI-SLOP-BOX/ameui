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
        for (c, channel) in src.iter().take(3).enumerate() {
            let blended = f32::from(*channel) * sa + f32::from(self.rgba[idx + c]) * inv;
            self.rgba[idx + c] = blended.round().clamp(0.0, 255.0) as u8;
        }
        let da = f32::from(self.rgba[idx + 3]) / 255.0;
        let out_a = sa + da * inv;
        self.rgba[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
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

mod c_api;
mod primitives;
mod primitives_ext;

pub use c_api::*;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_ext;
