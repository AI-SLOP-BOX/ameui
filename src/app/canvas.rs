use super::*;

use super::canvas_text::{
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
            .expect("canvas text system lock must not be poisoned")
            .ensure_fonts(app_fonts);
        engine.bind_queue_arc(Arc::clone(&queue));
        Self {
            gpu: super::gpu_ready::GpuHandles::new(device, queue),
            engine,
            theme,
            texture_draws: Cell::new(0),
            texture_bytes_referenced: Cell::new(0),
            draw_errors: Vec::new(),
        }
    }

    /// The theme Ame is currently painting with, so host canvases can follow
    /// accent and surface colors instead of hard-coding RGB values.
    pub fn theme(&self) -> &crate::theme::Theme {
        self.theme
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
        let (width_px, height_px) = measure_canvas_text(text, (font_size * scale).max(1.0), family);
        (width_px as f32 / scale, height_px as f32 / scale)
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
            (font_size * scale).max(1.0),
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
        let physical_size = (font_size * scale as f32).max(1.0);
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

    /// The same device used by Ame and Vello for this window.
    pub fn device(&self) -> &vello::wgpu::Device {
        &self.gpu.device
    }

    /// The same queue used by Ame and Vello for this window.
    pub fn queue(&self) -> &vello::wgpu::Queue {
        &self.gpu.queue
    }

    /// A clone of the shared device `Arc`, safe to move to a worker thread.
    /// Repeated calls return clones of the same allocation (`Arc::ptr_eq`).
    pub fn device_arc(&self) -> Arc<vello::wgpu::Device> {
        self.gpu.device_arc()
    }

    /// A clone of the shared queue `Arc`, safe to move to a worker thread.
    /// Repeated calls return clones of the same allocation (`Arc::ptr_eq`).
    pub fn queue_arc(&self) -> Arc<vello::wgpu::Queue> {
        self.gpu.queue_arc()
    }

    /// Register a rendered texture for use by this Vello renderer.
    ///
    /// Accepts `Rgba8Unorm` (SDR) and `Rgba16Float` (HDR wide range). Vello
    /// 0.11's image atlas is `Rgba8Unorm` only, so an HDR source is tone-mapped
    /// on the GPU into an `Rgba8Unorm` staging texture before registration.
    /// This is a GPU-to-GPU copy with no CPU readback, not a zero-copy atlas
    /// reference. The source must include `COPY_SRC`; HDR sources must also
    /// include `TEXTURE_BINDING` so the tone-map pass can sample them.
    pub fn register_texture(
        &mut self,
        texture: vello::wgpu::Texture,
    ) -> Result<CanvasTexture, String> {
        self.engine
            .register_canvas_texture(texture)
            .map(|image| CanvasTexture { image })
    }

    /// Composite a wide-range (`Rgba16Float`) texture directly into this
    /// frame, bypassing Vello's SDR image atlas entirely. `rect` is in
    /// physical pixels of the render target. The source keeps its own
    /// texture allocation; only one GPU tone-map/blit pass runs, and there is
    /// no CPU readback or staging copy.
    pub fn composite_hdr_texture(
        &mut self,
        texture: &vello::wgpu::Texture,
        rect: [f32; 4],
    ) -> Result<(), String> {
        crate::core::engine::validate_canvas_texture(texture, None)?;
        if !crate::core::hdr_overlay::layer_rect_is_valid(rect) {
            return Err("HDR overlay rect must be finite with positive size".to_owned());
        }
        self.engine
            .queue_hdr_layer(crate::core::hdr_overlay::HdrOverlayLayer {
                texture: texture.clone(),
                rect,
                direct_sdr: false,
                scissor: None,
            });
        Ok(())
    }

    /// Zero-copy direct GPU texture compositing for video frames, 3D viewports,
    /// and Ae-style composited layers inside a `Canvas` slot.
    ///
    /// Accepts `Rgba8Unorm` (direct passthrough, no Reinhard tone-mapping) or
    /// `Rgba16Float` (HDR tone-mapped) and automatically clips to `bounds.clip_*`.
    pub fn composite_gpu_texture(
        &mut self,
        texture: &vello::wgpu::Texture,
        bounds: CanvasBounds,
    ) -> Result<(), String> {
        crate::core::engine::validate_canvas_texture(texture, None)?;
        let scale = if bounds.scale_factor.is_finite() && bounds.scale_factor > 0.0 {
            bounds.scale_factor
        } else {
            1.0
        };
        let rect = [
            bounds.x * scale,
            bounds.y * scale,
            bounds.width * scale,
            bounds.height * scale,
        ];
        if !crate::core::hdr_overlay::layer_rect_is_valid(rect) {
            return Err("GPU overlay rect must be finite with positive size".to_owned());
        }
        let scissor = [
            (bounds.clip_x * scale).max(0.0).floor() as u32,
            (bounds.clip_y * scale).max(0.0).floor() as u32,
            (bounds.clip_width * scale).max(0.0).ceil() as u32,
            (bounds.clip_height * scale).max(0.0).ceil() as u32,
        ];
        let direct_sdr = texture.format() != vello::wgpu::TextureFormat::Rgba16Float;
        self.engine
            .queue_hdr_layer(crate::core::hdr_overlay::HdrOverlayLayer {
                texture: texture.clone(),
                rect,
                direct_sdr,
                scissor: Some(scissor),
            });
        Ok(())
    }

    /// Explicit zero-copy registration. This always fails with a reason:
    /// Vello 0.11's image atlas is `Rgba8Unorm` only and it exposes no
    /// external-texture reference API, so a silent fallback to a tone-mapped
    /// copy would be dishonest. Use [`Self::register_texture`] for the
    /// supported GPU-to-GPU SDR/HDR paths.
    pub fn register_texture_zero_copy(
        &mut self,
        _texture: vello::wgpu::Texture,
    ) -> Result<CanvasTexture, String> {
        Err(crate::core::engine::ZERO_COPY_UNSUPPORTED_REASON.to_owned())
    }

    /// Replace a registered image's backing texture and return its prior
    /// texture for reuse. The dimensions and format must stay the same.
    ///
    /// For HDR (`Rgba16Float`) inputs the returned texture is the previous
    /// `Rgba8Unorm` staging texture, not the previous HDR source; keep a clone
    /// of the HDR texture on the host side when ping-ponging sources.
    pub fn replace_texture(
        &mut self,
        handle: &CanvasTexture,
        texture: vello::wgpu::Texture,
    ) -> Result<vello::wgpu::Texture, String> {
        self.engine.replace_canvas_texture(&handle.image, texture)
    }

    /// Borrow-based texture registration that keeps the caller's `wgpu::Texture`
    /// handle intact on error (#105).
    pub fn try_register_texture(
        &mut self,
        texture: &vello::wgpu::Texture,
    ) -> Result<CanvasTexture, String> {
        self.engine
            .register_canvas_texture(texture.clone())
            .map(|image| CanvasTexture { image })
    }

    /// Borrow-based in-place texture update (#105). On `Err`, both `handle` and
    /// the caller's `texture` remain intact so the host can retry without
    /// reallocating, and the error is queued for `App::on_canvas_draw_error`.
    pub fn update_texture(
        &mut self,
        handle: &mut CanvasTexture,
        texture: &vello::wgpu::Texture,
    ) -> Result<(), String> {
        match self.engine.replace_canvas_texture(&handle.image, texture.clone()) {
            Ok(_previous) => Ok(()),
            Err(err) => {
                self.draw_errors.push(err.clone());
                Err(err)
            }
        }
    }

    /// Queue a canvas draw error to be surfaced via `App::on_canvas_draw_error`
    /// and `AmeEvent::CanvasDrawError` (#105).
    pub fn report_error(&mut self, error: impl Into<String>) {
        self.draw_errors.push(error.into());
    }

    pub(crate) fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.draw_errors)
    }

    /// Creates a 2D texture configured specifically for offscreen rendering and Canvas composition.
    ///
    /// The texture format is `Rgba8Unorm` and usages include `COPY_SRC`, `RENDER_ATTACHMENT`,
    /// and `TEXTURE_BINDING` plus any additional requested usages.
    pub fn create_render_target(
        &self,
        width: u32,
        height: u32,
        label: Option<&str>,
        extra_usages: vello::wgpu::TextureUsages,
    ) -> vello::wgpu::Texture {
        let usage = vello::wgpu::TextureUsages::COPY_SRC
            | vello::wgpu::TextureUsages::RENDER_ATTACHMENT
            | vello::wgpu::TextureUsages::TEXTURE_BINDING
            | extra_usages;
        self.gpu.device.create_texture(&vello::wgpu::TextureDescriptor {
            label,
            size: vello::wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: vello::wgpu::TextureDimension::D2,
            format: vello::wgpu::TextureFormat::Rgba8Unorm,
            usage,
            view_formats: &[],
        })
    }

    /// Creates a 2D HDR texture (`Rgba16Float`) for wide-range Canvas content.
    ///
    /// Includes `COPY_SRC` and `TEXTURE_BINDING` (required by
    /// [`Self::register_texture`]'s GPU tone-map pass) plus `RENDER_ATTACHMENT`
    /// and any extra usages. Register it with `register_texture` to composite
    /// it into a Vello scene; values above `1.0` are tone-mapped, not clipped
    /// before the copy.
    pub fn create_hdr_render_target(
        &self,
        width: u32,
        height: u32,
        label: Option<&str>,
        extra_usages: vello::wgpu::TextureUsages,
    ) -> vello::wgpu::Texture {
        let usage = vello::wgpu::TextureUsages::COPY_SRC
            | vello::wgpu::TextureUsages::RENDER_ATTACHMENT
            | vello::wgpu::TextureUsages::TEXTURE_BINDING
            | extra_usages;
        self.gpu.device.create_texture(&vello::wgpu::TextureDescriptor {
            label,
            size: vello::wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: vello::wgpu::TextureDimension::D2,
            format: vello::wgpu::TextureFormat::Rgba16Float,
            usage,
            view_formats: &[],
        })
    }

    /// Synchronizes a managed render target texture and its CanvasTexture handle across resizes.
    ///
    /// If the existing texture matches the requested `(width, height)`, this reuses it without reallocating.
    /// If the size changed (or if uninitialized), it reallocates with the correct flags, unregisters the old handle,
    /// and registers the new texture.
    pub fn sync_render_target<'b>(
        &mut self,
        target: &'b mut Option<(vello::wgpu::Texture, CanvasTexture)>,
        width: u32,
        height: u32,
        label: Option<&str>,
        extra_usages: vello::wgpu::TextureUsages,
    ) -> Result<(&'b vello::wgpu::Texture, &'b CanvasTexture), String> {
        let width = width.max(1);
        let height = height.max(1);
        let needs_recreate = match target.as_ref() {
            Some((texture, handle)) => {
                texture.width() != width
                    || texture.height() != height
                    || handle.size() != (width, height)
            }
            None => true,
        };

        if needs_recreate {
            if let Some((_, old_handle)) = target.take() {
                self.unregister_texture(old_handle);
            }
            let texture = self.create_render_target(width, height, label, extra_usages);
            let handle = self.register_texture(texture)?;
            let new_texture = self.create_render_target(width, height, label, extra_usages);
            // Replace the backing texture so we have a standalone Texture handle for rendering
            let prior_texture = self.replace_texture(&handle, new_texture)?;
            *target = Some((prior_texture, handle));
        }

        let (texture, handle) = target
            .as_ref()
            .ok_or_else(|| "render target failed to initialize".to_owned())?;
        Ok((texture, handle))
    }

    /// Unregister an image and release its current GPU texture.
    pub fn unregister_texture(&mut self, handle: CanvasTexture) {
        self.engine.unregister_canvas_texture(handle.image);
    }

    /// Draw a registered texture stretched to the logical canvas bounds.
    /// The renderer already clips this call to the slot and its ancestor clips.
    pub fn draw_texture(
        &self,
        scene: &mut vello::Scene,
        handle: &CanvasTexture,
        bounds: CanvasBounds,
    ) {
        self.draw_texture_in_rect(
            scene,
            handle,
            f64::from(bounds.x),
            f64::from(bounds.y),
            f64::from(bounds.width),
            f64::from(bounds.height),
        );
    }

    /// Draw a registered GPU texture into an arbitrary logical rect `(x, y, width, height)`.
    pub fn draw_texture_in_rect(
        &self,
        scene: &mut vello::Scene,
        handle: &CanvasTexture,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    ) {
        let (pixel_width, pixel_height) = handle.size();
        if pixel_width == 0
            || pixel_height == 0
            || !x.is_finite()
            || !y.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return;
        }
        self.texture_draws
            .set(self.texture_draws.get().saturating_add(1));
        self.texture_bytes_referenced.set(
            self.texture_bytes_referenced.get().saturating_add(
                (pixel_width as usize)
                    .saturating_mul(pixel_height as usize)
                    .saturating_mul(4),
            ),
        );
        let transform = vello::kurbo::Affine::translate((x, y))
            * vello::kurbo::Affine::scale_non_uniform(
                width / f64::from(pixel_width),
                height / f64::from(pixel_height),
            );
        scene.draw_image(
            &vello::peniko::ImageBrush::new(handle.image.clone()),
            transform,
        );
    }

    pub(crate) fn texture_usage(&self) -> (usize, usize) {
        (
            self.texture_draws.get(),
            self.texture_bytes_referenced.get(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello::wgpu::*;

    #[test]
    fn composite_gpu_texture_selects_direct_sdr_scales_scissor_and_rejects_degenerate_bounds() {
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            eprintln!("no wgpu adapter; CanvasContext::composite_gpu_texture GPU pin skipped");
            return;
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let mut engine = crate::core::engine::Engine::new(device).expect("engine");
        let theme = crate::theme::Theme::default();
        let mut canvas = CanvasContext::new(device, queue, &mut engine, &theme, &[]);

        let bad_tex = canvas.create_render_target(16, 16, Some("bad"), TextureUsages::empty());
        let bad_bounds = CanvasBounds {
            x: 0.0, y: 0.0, width: 0.0, height: 16.0,
            clip_x: 0.0, clip_y: 0.0, clip_width: 16.0, clip_height: 16.0, scale_factor: 1.0,
        };
        assert!(canvas.composite_gpu_texture(&bad_tex, bad_bounds).is_err());

        let (w, h) = (64u32, 64u32);
        let sdr_tex = canvas.create_render_target(w, h, Some("sdr"), TextureUsages::COPY_DST);
        let sdr_pixels = vec![180u8, 90, 45, 255].repeat((w * h) as usize);
        queue.write_texture(
            sdr_tex.as_image_copy(),
            &sdr_pixels,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        let bounds = CanvasBounds {
            x: 0.0, y: 0.0, width: 32.0, height: 32.0,
            clip_x: 8.0, clip_y: 8.0, clip_width: 16.0, clip_height: 16.0,
            scale_factor: 2.0,
        };
        canvas.composite_gpu_texture(&sdr_tex, bounds).expect("valid SDR composite");

        let dst = device.create_texture(&TextureDescriptor {
            label: Some("canvas composite target"),
            size: Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let dst_view = dst.create_view(&TextureViewDescriptor::default());
        engine
            .render_to_texture(device, queue, &vello::Scene::new(), &dst_view, w, h, vello::peniko::Color::BLACK)
            .expect("render_to_texture");

        let readback = device.create_buffer(&BufferDescriptor {
            label: Some("canvas composite readback"),
            size: (w * h * 4) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            dst.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &readback,
                layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            },
            Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |res| { let _ = tx.send(res); });
        let _ = device.poll(PollType::wait_indefinitely());
        rx.recv().unwrap().unwrap();
        let data = slice.get_mapped_range().unwrap();
        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let idx = ((y * w + x) * 4) as usize;
            [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]
        };
        assert_eq!(pixel(24, 24), [180, 90, 45, 255], "scaled scissor [16..48] must show direct SDR pixel");
        assert_eq!(pixel(4, 4), [0, 0, 0, 255], "outside scaled scissor must stay black");
    }
}
