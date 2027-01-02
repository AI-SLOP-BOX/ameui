use super::*;

pub(super) mod cursor;
pub(super) mod events;
mod gpu;
pub(super) mod text;
pub(super) mod vector_text;

pub(crate) use events::canvas_button_action_at;

use self::text::{
    canvas_text_system, elide_canvas_text_with_overflow, measure_canvas_text, rasterize_canvas_text,
};

/// Logical-pixel geometry for a host-rendered canvas slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub clip_x: f32,
    pub clip_y: f32,
    pub clip_width: f32,
    pub clip_height: f32,
    pub scale_factor: f32,
}

/// A GPU texture registered with one Vello renderer for Canvas use.
///
/// SDR (`Rgba8Unorm`) sources are copied GPU-to-GPU into Vello's `Rgba8Unorm`
/// image atlas when sampled. HDR (`Rgba16Float`) sources are first tone-mapped
/// by a GPU render pass into an `Rgba8Unorm` staging texture, which is then
/// copied into that atlas; there is no CPU readback on either path.
#[derive(Debug)]
pub struct CanvasTexture {
    image: vello::peniko::ImageData,
}

impl CanvasTexture {
    /// Dimensions of the registered texture in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.image.width, self.image.height)
    }

    /// The Vello image resource to draw into the scene.
    pub fn image_data(&self) -> &vello::peniko::ImageData {
        &self.image
    }
}

/// Vertical placement of a text line box inside a host canvas rectangle,
/// used by `CanvasContext::draw_text_in_rect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CanvasTextVAlign {
    /// The line box's top edge sits at the rectangle's top (draw_text behavior).
    #[default]
    Top,
    /// The line box is centered in the rectangle.
    Center,
    /// The line box's bottom edge sits at the rectangle's bottom.
    Bottom,
}

/// GPU access available while an application records a Canvas slot.
/// Textures must be created from this context's device to share the renderer.
///
/// The device and queue are held as `Arc`s so they can be cloned onto
/// background worker threads (see [`Self::device_arc`] / [`Self::queue_arc`]
/// and [`crate::app::App::on_gpu_ready`]).
pub struct CanvasContext<'a> {
    gpu: super::gpu_ready::GpuHandles,
    engine: &'a mut crate::core::engine::Engine,
    theme: &'a crate::theme::Theme,
    texture_draws: Cell<usize>,
    texture_bytes_referenced: Cell<usize>,
    draw_errors: Vec<String>,
    dynamic_tooltip: std::cell::RefCell<Option<Option<String>>>,
}

impl<'a> CanvasContext<'a> {
    /// Build a canvas context for a custom renderer using its own Vello engine.
    pub fn new(
        device: &'a vello::wgpu::Device,
        queue: &'a vello::wgpu::Queue,
        engine: &'a mut crate::core::engine::Engine,
        theme: &'a crate::theme::Theme,
        app_fonts: &[&[u8]],
    ) -> Self {
        #[cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]
        Self::with_arcs(
            Arc::new(device.clone()),
            Arc::new(queue.clone()),
            engine,
            theme,
            app_fonts,
        )
    }

    /// Build a context from handles the app already owns as `Arc`s, for example
    /// the pair delivered to [`crate::app::App::on_gpu_ready`]. Every call to
    /// [`Self::device_arc`] then returns a clone of these same allocations.
    pub fn with_arcs(
        device: Arc<vello::wgpu::Device>,
        queue: Arc<vello::wgpu::Queue>,
        engine: &'a mut crate::core::engine::Engine,
        theme: &'a crate::theme::Theme,
        app_fonts: &[&[u8]],
    ) -> Self {
        canvas_text_system()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .ensure_fonts(app_fonts);
        engine.bind_queue_arc(Arc::clone(&queue));
        Self {
            gpu: super::gpu_ready::GpuHandles::new(device, queue),
            engine,
            theme,
            texture_draws: Cell::new(0),
            texture_bytes_referenced: Cell::new(0),
            draw_errors: Vec::new(),
            dynamic_tooltip: std::cell::RefCell::new(None),
        }
    }

    /// The theme Ame is currently painting with, so host canvases can follow
    /// accent and surface colors instead of hard-coding RGB values.
    pub fn theme(&self) -> &crate::theme::Theme {
        self.theme
    }

    /// Sets or clears a dynamic native tooltip for this canvas slot during
    /// rendering (REQ-724). Passing `Some(text)` schedules AmeUI's standard
    /// delayed tooltip near the pointer; passing `None` clears it.
    pub fn set_tooltip(&self, text: Option<&str>) {
        *self.dynamic_tooltip.borrow_mut() = Some(text.map(str::to_owned));
    }

    pub(crate) fn take_tooltip(&self) -> Option<Option<String>> {
        self.dynamic_tooltip.borrow_mut().take()
    }

    /// Measures a single-line text run in logical pixels at this canvas slot's
    /// scale factor. Returns `(width, height)` where height covers the full
    /// line box (about 1.35× the font size, matching built-in text). Pass the
    /// same `family` as `draw_text` so measurement matches the painted glyphs.
    pub fn measure_text(
        &self,
        text: &str,
        font_size: f32,
        bounds: &CanvasBounds,
        family: Option<&str>,
    ) -> (f32, f32) {
        let scale = f64::from(bounds.scale_factor).max(0.1) as f32;
        let (width_px, height_px) =
            measure_canvas_text(text, scaled_canvas_font_size(font_size, scale), family);
        (width_px as f32 / scale, height_px as f32 / scale)
    }

    /// Measures a single-line text run in logical pixels without requiring a
    /// `CanvasBounds` (assuming a 1.0 logical scale).
    pub fn measure_text_unscaled(
        &self,
        text: &str,
        font_size: f32,
        family: Option<&str>,
    ) -> (f32, f32) {
        let (width_px, height_px) = measure_canvas_text(text, font_size.max(1.0), family);
        (width_px as f32, height_px as f32)
    }

    /// Elides `text` with a trailing `…` so it fits `max_width` logical
    /// pixels at `font_size`, measured with the same font `draw_text` uses.
    /// Returns the text unchanged when it fits, an empty string for
    /// non-positive widths, and at least `…` when nothing else fits.
    pub fn elide_text(
        &self,
        text: &str,
        max_width: f32,
        font_size: f32,
        bounds: &CanvasBounds,
        family: Option<&str>,
    ) -> String {
        self.elide_text_with_overflow(
            text,
            max_width,
            font_size,
            bounds,
            family,
            crate::view::TextOverflow::Ellipsis,
        )
    }

    pub fn elide_text_with_overflow(
        &self,
        text: &str,
        max_width: f32,
        font_size: f32,
        bounds: &CanvasBounds,
        family: Option<&str>,
        overflow: crate::view::TextOverflow,
    ) -> String {
        let scale = f64::from(bounds.scale_factor).max(0.1) as f32;
        elide_canvas_text_with_overflow(
            text,
            max_width * scale,
            scaled_canvas_font_size(font_size, scale),
            family,
            overflow,
        )
    }

    /// Draws a single-line text run into a Canvas scene at logical canvas
    /// coordinates. `x`/`y` place the top-left of the line box; `font_size`
    /// is in logical pixels. Glyphs rasterize at the slot's scale factor so
    /// they stay crisp on HiDPI, and the renderer's slot clip already bounds
    /// the output. Pass `family: None` for the default UI font.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &self,
        scene: &mut vello::Scene,
        bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        font_size: f32,
        color: vello::peniko::Color,
        family: Option<&str>,
    ) {
        let scale = f64::from(bounds.scale_factor).max(0.1);
        let physical_size = scaled_canvas_font_size(font_size, scale as f32);
        let rgba = color.to_rgba8().to_u8_array();
        let Some((width_px, height_px, pixels)) =
            rasterize_canvas_text(text, physical_size, rgba, family)
        else {
            return;
        };
        let image = ImageData {
            data: Blob::new(Arc::new(pixels.into_boxed_slice())),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: width_px,
            height: height_px,
        };
        let transform =
            vello::kurbo::Affine::translate((x, y)) * vello::kurbo::Affine::scale(1.0 / scale);
        scene.draw_image(&vello::peniko::ImageBrush::new(image), transform);
    }

    /// Draws a single-line text run at `(x, y)` in logical canvas coordinates,
    /// constrained to `max_width` when provided. When `ellipsis` is `true`,
    /// overflowing text is elided with `…`; otherwise it is clipped at
    /// character boundaries and clipped to `max_width` so mixed CJK/ASCII
    /// strings never overflow the specified width.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_clipped(
        &self,
        scene: &mut vello::Scene,
        bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        font_size: f32,
        color: vello::peniko::Color,
        family: Option<&str>,
        max_width: Option<f32>,
        ellipsis: bool,
    ) {
        let Some(max_w) = max_width else {
            self.draw_text(scene, bounds, text, x, y, font_size, color, family);
            return;
        };
        if !max_w.is_finite() || max_w <= 0.0 {
            return;
        }
        let overflow = if ellipsis {
            crate::view::TextOverflow::Ellipsis
        } else {
            crate::view::TextOverflow::Clip
        };
        let fitted =
            self.elide_text_with_overflow(text, max_w, font_size, bounds, family, overflow);
        if fitted.is_empty() {
            return;
        }
        let line_height = f64::from(self.measure_text(&fitted, font_size, bounds, family).1)
            .max(f64::from(font_size) * 1.5);
        let clip_rect = vello::kurbo::Rect::new(x, y, x + f64::from(max_w), y + line_height);
        scene.push_clip_layer(
            vello::peniko::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            &clip_rect,
        );
        self.draw_text(scene, bounds, &fitted, x, y, font_size, color, family);
        scene.pop_layer();
    }

    /// Draws a single-line text run inside a logical rectangle: the text is
    /// elided with `…` to fit `width`, and the line box is aligned vertically
    /// within `height` per `valign`. This is the clip-name/label primitive —
    /// hosts no longer need to hand-compute ellipses or baseline offsets.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_in_rect(
        &self,
        scene: &mut vello::Scene,
        bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        font_size: f32,
        color: vello::peniko::Color,
        family: Option<&str>,
        valign: CanvasTextVAlign,
    ) {
        self.draw_text_in_rect_with_overflow(
            scene,
            bounds,
            text,
            x,
            y,
            width,
            height,
            font_size,
            color,
            family,
            valign,
            crate::view::TextOverflow::Ellipsis,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_in_rect_with_overflow(
        &self,
        scene: &mut vello::Scene,
        bounds: &CanvasBounds,
        text: &str,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        font_size: f32,
        color: vello::peniko::Color,
        family: Option<&str>,
        valign: CanvasTextVAlign,
        overflow: crate::view::TextOverflow,
    ) {
        let elided =
            self.elide_text_with_overflow(text, width as f32, font_size, bounds, family, overflow);
        if elided.is_empty() {
            return;
        }
        let line_height = f64::from(self.measure_text(&elided, font_size, bounds, family).1);
        let offset_y = match valign {
            CanvasTextVAlign::Top => 0.0,
            CanvasTextVAlign::Center => (height - line_height) / 2.0,
            CanvasTextVAlign::Bottom => height - line_height,
        };
        self.draw_text(
            scene,
            bounds,
            &elided,
            x,
            y + offset_y,
            font_size,
            color,
            family,
        );
    }

    /// Draws a text caret line inside a Canvas scene at logical coordinates.
    pub fn draw_caret(
        &self,
        scene: &mut vello::Scene,
        caret: CanvasCaret,
        color: vello::peniko::Color,
    ) {
        let rect = vello::kurbo::Rect::new(
            caret.x,
            caret.y,
            caret.x + caret.width.max(1.0),
            caret.y + caret.height.max(1.0),
        );
        scene.fill(
            vello::peniko::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            color,
            None,
            &rect,
        );
    }
}

/// Computes the physical pixel font size matching the widget text renderer
/// (`src/widgets/render/text.rs`): `(font_size * scale).round().max(1.0)`.
pub(crate) fn scaled_canvas_font_size(font_size: f32, scale: f32) -> f32 {
    (font_size * scale).round().max(1.0)
}

#[cfg(test)]
#[path = "../tests/canvas_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/canvas_text_tests.rs"]
mod canvas_text_tests;
