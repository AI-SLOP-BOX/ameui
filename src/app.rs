//! Public entry point for building Ame UI applications.

use std::{
    cell::Cell,
    collections::HashMap,
    ops::Range,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache};
use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

use crate::asset::AssetStore;
use crate::event::AmeEvent;
use crate::theme::Theme;
use crate::view::{View, ViewTree};

pub use crate::state::{State, StateContext, StateStoreError, ViewStateStore};

#[path = "app/window_manager.rs"]
pub(crate) mod window_manager;

pub use window_manager::{WindowCommand, WindowManager};

/// Thread-safe sender for messages delivered to an app on Ame's native event
/// loop. Use it when a background operation must return data to app state.
#[derive(Clone)]
pub struct AppEventSender {
    send: Arc<dyn Fn(String) -> bool + Send + Sync>,
}

impl AppEventSender {
    pub(crate) fn new(send: impl Fn(String) -> bool + Send + Sync + 'static) -> Self {
        Self {
            send: Arc::new(send),
        }
    }

    /// Queues a message for `App::on_event`; returns false if the event loop
    /// has already stopped.
    pub fn send(&self, message: impl Into<String>) -> bool {
        (self.send)(message.into())
    }
}

impl std::fmt::Debug for AppEventSender {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("AppEventSender { .. }")
    }
}

/// Android's NativeActivity handle required when starting the winit event loop.
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;

/// The current drawable area, in platform-independent logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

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
/// The source texture is copied GPU-to-GPU into that renderer's atlas when sampled.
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
pub struct CanvasContext<'a> {
    device: &'a vello::wgpu::Device,
    queue: &'a vello::wgpu::Queue,
    engine: &'a mut crate::core::engine::Engine,
    theme: &'a crate::theme::Theme,
    texture_draws: Cell<usize>,
    texture_bytes_referenced: Cell<usize>,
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
        canvas_text_system()
            .lock()
            .expect("canvas text system lock must not be poisoned")
            .ensure_fonts(app_fonts);
        Self {
            device,
            queue,
            engine,
            theme,
            texture_draws: Cell::new(0),
            texture_bytes_referenced: Cell::new(0),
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
        self.device
    }

    /// The same queue used by Ame and Vello for this window.
    pub fn queue(&self) -> &vello::wgpu::Queue {
        self.queue
    }

    /// Register a rendered texture for use by this Vello renderer.
    pub fn register_texture(
        &mut self,
        texture: vello::wgpu::Texture,
    ) -> Result<CanvasTexture, String> {
        self.engine
            .register_canvas_texture(texture)
            .map(|image| CanvasTexture { image })
    }

    /// Replace a registered image's backing texture and return its prior
    /// texture for reuse. The dimensions and format must stay the same.
    pub fn replace_texture(
        &mut self,
        handle: &CanvasTexture,
        texture: vello::wgpu::Texture,
    ) -> Result<vello::wgpu::Texture, String> {
        self.engine.replace_canvas_texture(&handle.image, texture)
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
        self.device.create_texture(&vello::wgpu::TextureDescriptor {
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
        let (pixel_width, pixel_height) = handle.size();
        if pixel_width == 0
            || pixel_height == 0
            || !bounds.x.is_finite()
            || !bounds.y.is_finite()
            || !bounds.width.is_finite()
            || !bounds.height.is_finite()
            || bounds.width <= 0.0
            || bounds.height <= 0.0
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
        let transform = vello::kurbo::Affine::translate((f64::from(bounds.x), f64::from(bounds.y)))
            * vello::kurbo::Affine::scale_non_uniform(
                f64::from(bounds.width) / f64::from(pixel_width),
                f64::from(bounds.height) / f64::from(pixel_height),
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

/// Shared shaping state for host Canvas text drawing. One font system per
/// process keeps system-font scanning off the frame path; app-registered
/// fonts are loaded into it alongside the system database.
struct CanvasTextSystem {
    font_system: FontSystem,
    swash_cache: SwashCache,
    loaded_fonts: usize,
    parley_font_cx: parley::FontContext,
    parley_layout_cx: parley::LayoutContext<[u8; 4]>,
}

impl CanvasTextSystem {
    fn new() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            loaded_fonts: 0,
            parley_font_cx: parley::FontContext::default(),
            parley_layout_cx: parley::LayoutContext::new(),
        }
    }

    /// Appends any app fonts not yet loaded. Font data arrives in registration
    /// order, so a count check is enough to stay incremental.
    fn ensure_fonts(&mut self, fonts: &[&[u8]]) {
        while self.loaded_fonts < fonts.len() {
            let data = fonts[self.loaded_fonts];
            self.font_system.db_mut().load_font_data(data.to_vec());
            self.parley_font_cx
                .collection
                .register_fonts(data.to_vec().into(), None);
            self.loaded_fonts += 1;
        }
    }

    fn measure_parley(
        &mut self,
        text: &str,
        font_size_px: f32,
        family: Option<&str>,
    ) -> (u32, u32) {
        if text.is_empty() || !font_size_px.is_finite() || font_size_px <= 0.0 {
            return (0, 0);
        }
        let mut builder =
            self.parley_layout_cx
                .ranged_builder(&mut self.parley_font_cx, text, 1.0, true);
        if let Some(family_name) = family {
            builder.push_default(parley::style::FontFamily::named(family_name));
        } else {
            builder.push_default(parley::style::FontFamily::named(
                crate::widgets::DEFAULT_UI_FONT_FAMILY,
            ));
        }
        builder.push_default(parley::style::StyleProperty::FontSize(font_size_px));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        let width = layout.width().ceil().max(1.0) as u32;
        let line_height = font_size_px * 1.35;
        let height = line_height.ceil().max(1.0) as u32;
        (width, height)
    }
}

fn canvas_text_system() -> &'static Mutex<CanvasTextSystem> {
    static SHARED: OnceLock<Mutex<CanvasTextSystem>> = OnceLock::new();
    SHARED.get_or_init(|| Mutex::new(CanvasTextSystem::new()))
}

fn canvas_font_attrs(family: Option<&str>) -> Attrs<'_> {
    match family {
        Some(family) => Attrs::new().family(Family::Name(family)),
        None => Attrs::new().family(Family::Name(crate::widgets::DEFAULT_UI_FONT_FAMILY)),
    }
}

/// Shapes and rasterizes one unwrapped text line into straight-alpha RGBA8
/// pixels at the given physical font size. Returns
/// `(width_px, height_px, pixels)`, or `None` for empty or unpainted input.
pub(crate) fn rasterize_canvas_text(
    text: &str,
    font_size_px: f32,
    color: [u8; 4],
    family: Option<&str>,
) -> Option<(u32, u32, Vec<u8>)> {
    if text.is_empty() || !font_size_px.is_finite() || font_size_px <= 0.0 {
        return None;
    }
    let mut shared = canvas_text_system()
        .lock()
        .expect("canvas text system lock must not be poisoned");
    let CanvasTextSystem {
        font_system,
        swash_cache,
        ..
    } = &mut *shared;
    let line_height = font_size_px * 1.35;
    let mut buffer = Buffer::new(font_system, Metrics::new(font_size_px, line_height));
    buffer.set_size(Some(16_384.0), Some(line_height));
    buffer.set_text(text, &canvas_font_attrs(family), Shaping::Advanced, None);
    // cosmic-text 0.19 no longer shapes in `set_text`; the borrowed-buffer
    // helpers shape lazily, but the plain `Buffer::layout_runs` used here
    // returns nothing until shaping is requested explicitly.
    buffer.shape_until_scroll(font_system, false);
    let shaped_width = buffer
        .layout_runs()
        .map(|run| run.line_w)
        .fold(0.0_f32, f32::max);
    if !(shaped_width.is_finite() && shaped_width > 0.0) {
        return None;
    }
    let width = shaped_width.ceil().max(1.0) as u32;
    let height = line_height.ceil().max(1.0) as u32;
    let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
    buffer.draw(
        font_system,
        swash_cache,
        cosmic_text::Color::rgba(color[0], color[1], color[2], color[3]),
        |pixel_x, pixel_y, glyph_width, glyph_height, pixel_color| {
            let [r, g, b, a] = pixel_color.as_rgba();
            for dy in 0..glyph_height {
                for dx in 0..glyph_width {
                    let target_x = pixel_x + dx as i32;
                    let target_y = pixel_y + dy as i32;
                    if target_x < 0
                        || target_y < 0
                        || target_x >= width as i32
                        || target_y >= height as i32
                    {
                        continue;
                    }
                    let offset = ((target_y as u32 * width + target_x as u32) * 4) as usize;
                    if a >= pixels[offset + 3] {
                        pixels[offset..offset + 4].copy_from_slice(&[r, g, b, a]);
                    }
                }
            }
        },
    );
    // Fully transparent rasters mean the text shaped but painted nothing.
    if pixels.iter().all(|&byte| byte == 0) {
        return None;
    }
    Some((width, height, pixels))
}

/// Measures one unwrapped text line without rasterizing it. Returns
/// `(width_px, height_px)` in physical pixels for the given physical size.
/// `family` must match the rasterize call so measurement fits the glyphs.
pub(crate) fn measure_canvas_text(
    text: &str,
    font_size_px: f32,
    family: Option<&str>,
) -> (u32, u32) {
    if text.is_empty() || !font_size_px.is_finite() || font_size_px <= 0.0 {
        return (0, 0);
    }
    let mut shared = canvas_text_system()
        .lock()
        .expect("canvas text system lock must not be poisoned");
    shared.measure_parley(text, font_size_px, family)
}

/// Elides `text` with a trailing `…` to fit `max_width_px` physical pixels,
/// using the same shaping as `rasterize_canvas_text`. Binary-searches char
/// boundaries for the longest fitting prefix; returns the text unchanged
/// when it fits and at least `…` when even the ellipsis alone is too wide.
#[allow(dead_code)]
pub(crate) fn elide_canvas_text(
    text: &str,
    max_width_px: f32,
    font_size_px: f32,
    family: Option<&str>,
) -> String {
    elide_canvas_text_with_overflow(
        text,
        max_width_px,
        font_size_px,
        family,
        crate::view::TextOverflow::Ellipsis,
    )
}

pub(crate) fn elide_canvas_text_with_overflow(
    text: &str,
    max_width_px: f32,
    font_size_px: f32,
    family: Option<&str>,
    overflow: crate::view::TextOverflow,
) -> String {
    if text.is_empty() || !max_width_px.is_finite() || max_width_px <= 0.0 {
        return String::new();
    }
    if f64::from(measure_canvas_text(text, font_size_px, family).0) <= f64::from(max_width_px) {
        return text.to_owned();
    }
    match overflow {
        crate::view::TextOverflow::Visible => text.to_owned(),
        crate::view::TextOverflow::Clip => {
            let fits = |count: usize| -> bool {
                let prefix: String = text.chars().take(count).collect();
                f64::from(measure_canvas_text(&prefix, font_size_px, family).0)
                    <= f64::from(max_width_px)
            };
            let total = text.chars().count();
            let (mut lo, mut hi) = (0usize, total);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            text.chars().take(lo).collect()
        }
        crate::view::TextOverflow::Ellipsis => {
            let fits = |count: usize| -> bool {
                let prefix: String = text.chars().take(count).collect();
                let trial = format!("{prefix}…");
                f64::from(measure_canvas_text(&trial, font_size_px, family).0)
                    <= f64::from(max_width_px)
            };
            let total = text.chars().count();
            let (mut lo, mut hi) = (0usize, total);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let prefix: String = text.chars().take(lo).collect();
            format!("{prefix}…")
        }
        crate::view::TextOverflow::StartEllipsis => {
            let fits = |count: usize| -> bool {
                let suffix: String = text
                    .chars()
                    .rev()
                    .take(count)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let trial = format!("…{suffix}");
                f64::from(measure_canvas_text(&trial, font_size_px, family).0)
                    <= f64::from(max_width_px)
            };
            let total = text.chars().count();
            let (mut lo, mut hi) = (0usize, total);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let suffix: String = text
                .chars()
                .rev()
                .take(lo)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!("…{suffix}")
        }
        crate::view::TextOverflow::CenterEllipsis => {
            let fits = |count: usize| -> bool {
                let head_len = count / 2;
                let tail_len = count - head_len;
                let head: String = text.chars().take(head_len).collect();
                let tail: String = text
                    .chars()
                    .rev()
                    .take(tail_len)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                let trial = format!("{head}…{tail}");
                f64::from(measure_canvas_text(&trial, font_size_px, family).0)
                    <= f64::from(max_width_px)
            };
            let total = text.chars().count();
            let (mut lo, mut hi) = (0usize, total);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            let head_len = lo / 2;
            let tail_len = lo - head_len;
            let head: String = text.chars().take(head_len).collect();
            let tail: String = text
                .chars()
                .rev()
                .take(tail_len)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!("{head}…{tail}")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPointerPhase {
    Moved,
    Down,
    Up,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPointerKind {
    Mouse,
    Touch,
}

/// Pointer input delivered in logical coordinates relative to a Canvas slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasPointerEvent {
    pub phase: CanvasPointerPhase,
    pub kind: CanvasPointerKind,
    /// Present for native touch pointers; mouse input uses `None`.
    pub pointer_id: Option<u64>,
    pub x: f64,
    pub y: f64,
    pub button: Option<crate::event::PointerButton>,
    pub modifiers: crate::event::KeyModifiers,
    /// Consecutive-click count for `Down`/`Up` phases: 1 for a single click,
    /// 2 for a double click, 3 for a triple click. Clicks count as consecutive
    /// while they stay within 500ms and 2 logical px of the previous press on
    /// the same canvas. Other phases report `1`.
    pub click_count: u32,
    /// True while Space is held with the pointer over a canvas and no text
    /// editor owning keyboard input. Apps can use this for temporary pan tools.
    pub space_pressed: bool,
}

/// The accessibility role of one host-declared canvas content element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasItemRole {
    /// A playable or activatable region (clip, note, marker).
    Button,
    /// A value region with a textual value (fader, gain, temperature).
    Slider,
    /// An on/off region (mute, solo, visibility).
    CheckBox,
    /// A purely visual region (waveform thumbnail, map tile).
    Image,
    /// Descriptive text drawn inside the canvas (track label, ruler number).
    Label,
}

/// One screen-reader-visible element inside a host canvas. Bounds are
/// canvas-local logical pixels, matching `CanvasPointerEvent` coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasAccessibilityItem {
    pub label: String,
    pub role: CanvasItemRole,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Optional textual value (for example a fader's current gain).
    pub value: Option<String>,
    /// Optional tri-state selection for check-box-like regions.
    pub selected: Option<bool>,
}

/// Scroll-wheel input delivered in logical coordinates relative to a Canvas slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasScrollEvent {
    pub x: f64,
    pub y: f64,
    /// Logical-pixel scroll delta; positive values follow the platform event.
    pub delta_x: f64,
    pub delta_y: f64,
    pub modifiers: crate::event::KeyModifiers,
}

/// A native or multi-touch gesture recognized over a Canvas slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CanvasGestureKind {
    /// Relative magnification; positive values zoom in.
    Pinch {
        delta: f64,
        phase: crate::event::TouchPhase,
    },
    /// Logical-pixel movement of a multi-touch or trackpad pan gesture.
    Pan {
        delta_x: f64,
        delta_y: f64,
        phase: crate::event::TouchPhase,
    },
    /// Relative rotation in degrees.
    Rotate {
        delta_degrees: f32,
        phase: crate::event::TouchPhase,
    },
}

/// Gesture input delivered at the last known pointer position in Canvas-local
/// logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasGestureEvent {
    pub x: f64,
    pub y: f64,
    pub gesture: CanvasGestureKind,
    pub modifiers: crate::event::KeyModifiers,
}

/// Keyboard input delivered to a Canvas after it acquires pointer focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasKeyEvent {
    pub key: String,
    pub pressed: bool,
    pub repeat: bool,
    pub modifiers: crate::event::KeyModifiers,
}

/// An IME composition or commit event routed to a focused canvas slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanvasImeEvent {
    /// In-progress composition update (preedit text and character range).
    Preedit {
        text: String,
        cursor_range: Option<(usize, usize)>,
    },
    /// Text committed by the IME (or cleared on commit of empty text).
    Commit(String),
}

/// Caret geometry and styling helper for in-canvas text editors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasCaret {
    pub x: f64,
    pub y: f64,
    pub height: f64,
    pub width: f64,
}

impl Default for CanvasCaret {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            height: 16.0,
            width: 1.5,
        }
    }
}

/// Timing and complexity data for a successfully presented frame.
///
/// The runtime reports this on every presented frame, so applications and
/// development tools can track throughput and identify whether tree building,
/// UI recording, or GPU submission is responsible for a slow frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameMetrics {
    pub frame_index: u64,
    pub frames_per_second: f64,
    pub frame_interval_ms: f64,
    pub tree_build_ms: f64,
    pub ui_record_ms: f64,
    /// CPU time spent in the host's `draw_canvas` callbacks.
    pub canvas_record_ms: f64,
    /// Number of frames reusing the previously built view tree.
    pub reused_view_tree: bool,
    /// Calls to `CanvasContext::draw_texture` in this frame.
    pub canvas_texture_draws: usize,
    /// Source texture bytes referenced by `draw_texture`; this is an estimate,
    /// not a measurement of Vello atlas traffic or GPU execution.
    pub canvas_texture_bytes_referenced: usize,
    /// Canvas slots whose cached scene was replayed instead of re-recorded.
    pub canvas_scenes_reused: usize,
    /// CPU wall time for Vello rendering, queue submission, and presentation.
    /// This is not GPU execution time; timestamp-query profiling is not enabled.
    pub gpu_submit_ms: f64,
    pub node_count: usize,
    /// Cache occupancy tracked by Ame; excludes allocator and GPU driver memory.
    pub cache: CacheMetrics,
    pub slow_frame: bool,
}

/// Accounted CPU-side cache usage for one presented frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheMetrics {
    /// Text measurement and rasterized text-image cache bytes.
    pub text_bytes: usize,
    /// Decoded raster and rasterized SVG cache bytes.
    pub image_bytes: usize,
    /// Decoded app asset cache bytes.
    pub asset_bytes: usize,
    /// Number of entries across the accounted measurement, text, image, and asset caches.
    pub entries: usize,
    /// Retained Vello scene fragments.
    pub scene_entries: usize,
    /// Reusable cosmic-text buffers. Their contents are not byte-accounted.
    pub text_buffers: usize,
}

impl CacheMetrics {
    /// Sum of accounted cache payload bytes, excluding allocator and GPU memory.
    pub fn tracked_bytes(self) -> usize {
        self.text_bytes
            .saturating_add(self.image_bytes)
            .saturating_add(self.asset_bytes)
    }
}

/// Initial native window settings for an Ame application.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowConfig {
    pub title: String,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    /// Hide the platform window frame. The application must provide its own
    /// window controls and drag region when this is enabled.
    pub titlebar_hidden: bool,
    /// Request a transparent native window. Platform compositors may limit
    /// how transparency is presented.
    pub transparent: bool,
    /// Request that the window remain above normal windows. The OS may ignore it.
    pub always_on_top: bool,
}

/// One command in an operating-system menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeMenuItem {
    /// Stable identifier returned to [`App::on_native_menu_action`].
    pub id: String,
    /// Visible command label.
    pub label: String,
    /// Whether the command can currently be selected.
    pub enabled: bool,
}

impl NativeMenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// A titled group of commands displayed in the native application menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeMenu {
    pub title: String,
    pub items: Vec<NativeMenuItem>,
}

impl NativeMenu {
    pub fn new(title: impl Into<String>, items: Vec<NativeMenuItem>) -> Self {
        Self {
            title: title.into(),
            items,
        }
    }
}

/// One command shown in a system-tray context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuItem {
    /// Stable identifier passed to [`App::on_tray_menu_action`].
    pub id: String,
    /// Visible command label.
    pub label: String,
    /// Whether the command can currently be selected.
    pub enabled: bool,
}

impl TrayMenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Static system-tray configuration created when the native event loop starts.
/// Icon bytes are unpremultiplied RGBA pixels, row-major, with dimensions in
/// physical pixels. Tray menus are currently fixed for the lifetime of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemTrayConfig {
    pub tooltip: String,
    pub icon_rgba: Vec<u8>,
    pub icon_width: u32,
    pub icon_height: u32,
    pub items: Vec<TrayMenuItem>,
}

impl SystemTrayConfig {
    pub fn new(
        tooltip: impl Into<String>,
        icon_rgba: Vec<u8>,
        icon_width: u32,
        icon_height: u32,
        items: Vec<TrayMenuItem>,
    ) -> Self {
        Self {
            tooltip: tooltip.into(),
            icon_rgba,
            icon_width,
            icon_height,
            items,
        }
    }
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Ame UI".to_owned(),
            width: 960.0,
            height: 640.0,
            min_width: 320.0,
            min_height: 240.0,
            titlebar_hidden: false,
            transparent: false,
            always_on_top: false,
        }
    }
}

/// Implement this trait to receive normalized events and draw each frame.
pub trait App {
    /// Called when Ame can deliver messages from background work to this app.
    fn on_event_loop_ready(&mut self, _sender: AppEventSender) {}

    /// Use the full viewport for app content instead of reserving Ame's
    /// standard desktop chrome insets. This is intended for custom-chrome and
    /// edge-to-edge window designs; native window decorations remain owned by
    /// the host window configuration.
    fn full_bleed_layout(&self) -> bool {
        false
    }

    /// Insets the drawable content away from native occlusions such as a
    /// display cutout, home indicator, or visible software keyboard. Values
    /// are logical pixels. Mobile hosts should update this as the OS changes
    /// the safe area or keyboard frame; desktop apps normally use zero.
    fn viewport_insets(&self) -> crate::view::EdgeInsets {
        crate::view::EdgeInsets::default()
    }

    /// Choose semantic colors for Ame's built-in widgets.
    fn theme(&self) -> Theme {
        Theme::default()
    }

    /// Primary font family used by Ame's built-in widgets.
    /// When `None`, the default system font for the current OS is used
    /// (e.g. "Hiragino Sans" on macOS, "Yu Gothic UI" on Windows, "Noto Sans CJK JP" on Linux).
    fn font_family(&self) -> Option<&str> {
        None
    }

    /// Font files owned by the app and registered before the first frame.
    /// Return the borrowed bytes from a [`crate::FontRegistry`] stored on the
    /// app; the renderer copies them into its font database during startup.
    fn font_data(&self) -> Vec<&[u8]> {
        Vec::new()
    }

    /// Script-aware font selection for text shaping. Ame apps can declare this
    /// profile in an imported `fonts.ame` file; native apps may build it directly.
    fn font_profile(&self) -> Option<&crate::font::FontProfile> {
        None
    }

    /// Choose the initial title and size of the native window.
    fn window_config(&self) -> WindowConfig {
        WindowConfig::default()
    }

    /// Return whether the current document has unsaved changes. The native
    /// title gains a trailing `*` while this is true; apps still own saving and
    /// close-confirmation policy.
    fn window_modified(&self) -> bool {
        false
    }

    /// Describe native menu-bar groups. Currently installed on macOS and
    /// Windows; Linux requires a GTK-backed host window and is reported as
    /// unsupported by this winit backend.
    fn native_menus(&self) -> Vec<NativeMenu> {
        Vec::new()
    }

    /// Handle a command selected from the native menu bar.
    fn on_native_menu_action(&mut self, _id: &str) {}

    /// Configure an optional desktop system-tray icon. The icon is built on
    /// the native event-loop thread and remains alive until the application
    /// exits. Linux availability depends on a StatusNotifier-compatible host.
    fn system_tray(&self) -> Option<SystemTrayConfig> {
        None
    }

    /// Keep the process alive and hide the main window when the user closes it,
    /// provided a system-tray icon was successfully configured.
    fn close_to_tray(&self) -> bool {
        false
    }

    /// Called when the tray icon is activated. The default runtime behavior
    /// also shows, focuses, and redraws the main window.
    fn on_tray_icon_activated(&mut self) {}

    /// Handle a command selected from the system-tray menu.
    fn on_tray_menu_action(&mut self, _id: &str) {}

    /// Return `true` after an app action requests a graceful event-loop exit.
    /// This is checked after every native input event, so a confirmation UI
    /// can veto a close request and later exit after the user chooses discard.
    fn exit_requested(&self) -> bool {
        false
    }

    /// Decide whether a native close request should immediately end the app.
    /// Return `false` to keep the window alive, for example while showing an
    /// unsaved-changes dialog. A later action can request exit via
    /// [`App::exit_requested`].
    fn on_close_requested(&mut self) -> bool {
        true
    }

    /// Tune scroll feel for this app. The default profile follows the current
    /// desktop OS; applications may adjust it without making the view tree
    /// platform-specific.
    fn scroll_physics(&self) -> crate::platform::ScrollPhysics {
        crate::platform::ScrollPhysics::current()
    }

    /// Maximum width for centered app content. Return `None` for workspaces
    /// such as editors that need to use the full native window width.
    fn content_max_width(&self) -> Option<f32> {
        Some(1240.0)
    }

    /// Opt into periodic frames while the app has animated host-rendered
    /// canvas content. Ame reuses the last UI tree for these frames, so this
    /// does not call `view()` or revalidate bindings. Return `None` when idle;
    /// intervals below 8 ms are clamped to protect the event loop.
    fn canvas_frame_interval(&self) -> Option<Duration> {
        None
    }

    /// Called for every supported normalized window or input event.
    fn on_event(&mut self, _event: &AmeEvent) {}

    /// Handle an app-wide key binding before widget keyboard navigation.
    /// The window layer calls this only for a fresh key press when no text
    /// editor owns focus and IME composition is inactive.
    fn on_shortcut(&mut self, _key: &str, _modifiers: crate::event::KeyModifiers) -> bool {
        false
    }

    /// Whether printable key presses should be preserved as key events while
    /// no text editor is focused, so app-wide shortcuts can receive them.
    fn has_global_shortcuts(&self) -> bool {
        false
    }

    /// Preserve raw key presses for a temporary app-owned key capture, even if
    /// a text control still has focus. The capture must consume those keys.
    fn captures_keyboard_input(&self) -> bool {
        false
    }

    /// Handle an active managed internal drag that was released without
    /// hitting any drop target. Coordinates are physical desktop pixels. Apps
    /// can use this for actions such as detaching a dock tab into a new window.
    fn on_internal_drop_released_outside(
        &mut self,
        _payload: &str,
        _desktop_x: i32,
        _desktop_y: i32,
    ) {
    }

    /// Receives the app's background task manager once the native event loop
    /// is ready. Hosts can spawn scoped work here and connect results to
    /// bindings through [`crate::lang::AmeRuntime::bind_task_result`].
    fn on_task_manager_ready(&mut self, _tasks: crate::task::TaskManager) {}

    /// Observe timing for each successfully presented frame. This callback is
    /// intended for diagnostics; avoid changing UI state from it.
    fn on_frame_metrics(&mut self, _metrics: FrameMetrics) {}

    /// Draw a non-interactive diagnostics HUD over the app's rendered scene.
    fn show_frame_metrics_overlay(&self) -> bool {
        false
    }

    /// Draw layout bounds and hovered-node details for development previews.
    fn show_layout_inspector_overlay(&self) -> bool {
        false
    }

    /// Optional development error shown above the last valid preview frame.
    /// Production apps should leave this unset.
    fn development_error_overlay_message(&self) -> Option<&str> {
        None
    }

    /// Describe the current UI. The runtime rebuilds this tree when a frame is requested.
    fn view(&mut self) -> View {
        View::VStack(Vec::new())
    }

    /// Describe the current UI with access to persistent node-scoped state.
    fn view_with_state(&mut self, _state: &mut ViewStateStore) -> View {
        self.view()
    }

    /// Supplies a tree produced by another frontend, such as JSON or a future
    /// `.ui`/language binding. Returning `Some` bypasses Rust `View` lowering;
    /// named actions are still delivered through [`AmeEvent::ActionInvoked`].
    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        None
    }

    /// Fallible variant for frontends that can fail while producing their tree.
    /// The window runtime uses this method so a malformed update can be reported
    /// without unwinding through the native event loop.
    fn try_shared_view_tree(&mut self) -> Result<Option<ViewTree>, String> {
        Ok(self.shared_view_tree())
    }

    /// Shared-tree variant for runtimes that retain an immutable tree between
    /// frames. Implementations can avoid rebuilding and cloning large trees
    /// when only a redraw was requested.
    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        self.try_shared_view_tree().map(|tree| tree.map(Arc::new))
    }

    /// Receives visible ranges requested by virtual lists in the last rendered
    /// tree. Language runtimes can use these ranges to lower only visible rows.
    fn set_virtual_list_ranges(&mut self, _ranges: &HashMap<String, Range<usize>>) {}

    /// Supplies app-resolved image asset bytes to the renderer. Missing assets
    /// are requested through `AmeEvent::AssetRequested` and can be added later.
    fn asset_store(&self) -> AssetStore {
        AssetStore::default()
    }

    /// Add custom vector content to the supplied scene.
    ///
    /// This escape hatch is temporary while built-in widgets are being connected
    /// to layout and rendering. `tree` is the declarative result of `view()`.
    fn draw(&mut self, _scene: &mut vello::Scene, _viewport: Viewport, _tree: &ViewTree) {}

    /// Draw with access to state retained by each node's structural identity.
    fn draw_with_state(
        &mut self,
        scene: &mut vello::Scene,
        viewport: Viewport,
        tree: &ViewTree,
        _state: &mut ViewStateStore,
    ) {
        self.draw(scene, viewport, tree);
    }

    /// Draws host-owned content at a `Canvas("id")` node in tree order.
    /// Ame clips the supplied scene to the visible slot bounds. The context can
    /// register same-device `Rgba8Unorm` textures for GPU-side composition in
    /// this Vello scene. Vello copies them into its image atlas; this avoids CPU
    /// readback but is not zero-copy.
    fn draw_canvas(
        &mut self,
        _canvas_id: &str,
        _scene: &mut vello::Scene,
        _bounds: CanvasBounds,
        _context: &mut CanvasContext<'_>,
        _viewport: Viewport,
        _tree: &ViewTree,
    ) {
    }

    /// Receive pointer input over a canvas. Coordinates are relative to its
    /// logical bounds. Returning `true` consumes the event; consuming Down
    /// captures subsequent move/up events until release or cancellation.
    /// `Moved` is delivered for hover movement too, not only during drags.
    fn on_canvas_pointer_event(&mut self, _canvas_id: &str, _event: CanvasPointerEvent) -> bool {
        false
    }

    /// Receive scroll-wheel input over a canvas in slot-local logical
    /// coordinates. Returning `true` consumes the wheel delta so underlying
    /// scroll containers do not also scroll.
    fn on_canvas_scroll(&mut self, _canvas_id: &str, _event: CanvasScrollEvent) -> bool {
        false
    }

    /// Receive a native multi-touch gesture (pinch/pan/rotate) over a canvas
    /// at the last known pointer position. Returning `true` consumes it.
    fn on_canvas_gesture(&mut self, _canvas_id: &str, _event: CanvasGestureEvent) -> bool {
        false
    }

    /// Notifies when a canvas acquires or loses pointer focus. Focus is
    /// claimed by consuming a pointer Down on the canvas and is cleared when
    /// a pointer Down lands outside every canvas slot.
    fn on_canvas_focus_changed(&mut self, _canvas_id: &str, _focused: bool) {}

    /// Receive keyboard input while a canvas holds pointer focus. Returning
    /// `true` consumes the key so global shortcuts and focused widgets do not
    /// also act on it.
    fn on_canvas_key_event(&mut self, _canvas_id: &str, _event: CanvasKeyEvent) -> bool {
        false
    }

    /// Receive IME preedit composition and committed text while a canvas
    /// holds pointer focus. Returning `true` consumes the event.
    fn on_canvas_ime_event(&mut self, _canvas_id: &str, _event: CanvasImeEvent) -> bool {
        false
    }

    /// Declares the active text cursor / caret area for IME candidate window
    /// positioning while a canvas holds pointer focus. Returning `Some((x, y, width, height))`
    /// in slot-local logical coordinates enables system IME input and anchors the
    /// candidate popup; returning `None` keeps standard canvas input without IME.
    fn canvas_ime_cursor_area(&self, _canvas_id: &str) -> Option<(f64, f64, f64, f64)> {
        None
    }

    /// Declares the cursor icon to show while the pointer hovers a canvas
    /// slot (for example resize edges inside a timeline). Coordinates are
    /// window-logical pixels, matching the positions delivered through
    /// `on_canvas_pointer_event`. Returning `None` keeps the
    /// widget-determined cursor.
    fn canvas_cursor(
        &self,
        _canvas_id: &str,
        _x: f64,
        _y: f64,
    ) -> Option<winit::window::CursorIcon> {
        None
    }

    /// Declares a canvas slot's content for screen readers: one entry per
    /// meaningful element (clip, note, marker) with canvas-local logical
    /// bounds. Items become read-only labeled regions in the accessibility
    /// tree under the canvas node; activation and value editing stay with the
    /// host's own keyboard/pointer handling. Return an empty `Vec` to keep a
    /// canvas opaque (the default).
    fn canvas_accessibility_items(&self, _canvas_id: &str) -> Vec<CanvasAccessibilityItem> {
        Vec::new()
    }

    /// Whether a canvas slot's recorded scene must be re-recorded this frame.
    /// Returning `false` replays the cached scene and skips the `draw_canvas`
    /// callback entirely, so idle canvases cost neither host CPU time nor
    /// recording work. Ame still re-records whenever the slot's geometry or
    /// scale factor changes. Default: `true` (redraw every frame).
    fn canvas_scene_dirty(&self, _canvas_id: &str) -> bool {
        true
    }
}

/// Adapts a plain painter closure to [`CanvasSlotDispatch`] with the default
/// always-dirty behavior, matching the pre-caching contract.
pub struct ClosureCanvasDispatch<F> {
    draw: F,
}

impl<F> ClosureCanvasDispatch<F> {
    /// Wraps a painter closure; every slot is treated as dirty.
    pub fn new(draw: F) -> Self {
        Self { draw }
    }
}

impl<F: FnMut(&str, &mut vello::Scene, CanvasBounds)> CanvasSlotDispatch
    for ClosureCanvasDispatch<F>
{
    fn draw(&mut self, canvas_id: &str, scene: &mut vello::Scene, bounds: CanvasBounds) {
        (self.draw)(canvas_id, scene, bounds)
    }
}

/// Bridge between the renderer's Canvas slots and the host application.
/// The renderer calls [`Self::scene_dirty`](Self::scene_dirty) before each
/// slot's paint and only invokes [`Self::draw`](Self::draw) for dirty slots.
pub trait CanvasSlotDispatch {
    /// Record the host's content for one canvas slot into `scene`.
    fn draw(&mut self, canvas_id: &str, scene: &mut vello::Scene, bounds: CanvasBounds);

    /// Whether the slot's scene must be re-recorded this frame. Returning
    /// `false` replays the previously recorded scene.
    fn scene_dirty(&self, canvas_id: &str) -> bool {
        let _ = canvas_id;
        true
    }
}

/// Start an Ame application using the native winit event loop.
pub fn run<A: App + 'static>(app: A) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run(app)
}

/// Start an Android application using the `AndroidApp` supplied to
/// `android_main`. Android hosts must pass this handle so winit can bind its
/// event loop to the NativeActivity lifecycle and native surface.
#[cfg(target_os = "android")]
pub fn run_android<A: App + 'static>(
    android_app: AndroidApp,
    app: A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_android(android_app, app)
}

/// Start an Android app whose state is initialized from Ame's event context.
#[cfg(target_os = "android")]
pub fn run_with_android<A: App + 'static>(
    android_app: AndroidApp,
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_with_android(android_app, app_factory)
}

/// Start an app factory with a state context connected to the event loop.
pub fn run_with<A: App + 'static>(
    app: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_with(app)
}

/// Vector geometry and colors available to app implementations.
pub use vello::{kurbo, peniko};

#[cfg(test)]
mod canvas_text_tests {
    use super::{
        elide_canvas_text, elide_canvas_text_with_overflow, measure_canvas_text,
        rasterize_canvas_text,
    };

    #[test]
    fn measure_matches_rasterize_for_the_same_family() {
        let text = "Clip name 01";
        let size = 22.0;
        let measured = measure_canvas_text(text, size, None);
        let (width, height, _) =
            rasterize_canvas_text(text, size, [255, 255, 255, 255], None).expect("rasterizes");
        assert_eq!(measured, (width, height));
        // Naming the default family explicitly must measure identically to
        // None, and the raster must agree with the measurement.
        let family = crate::widgets::DEFAULT_UI_FONT_FAMILY;
        assert_eq!(measure_canvas_text(text, size, Some(family)), measured);
        let (family_width, family_height, _) =
            rasterize_canvas_text(text, size, [255, 255, 255, 255], Some(family))
                .expect("rasterizes with the explicit family");
        assert_eq!((family_width, family_height), measured);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn measure_honors_a_different_family() {
        // Menlo ships with macOS; its digits are wider than the UI font's.
        let text = "0000000000";
        let default = measure_canvas_text(text, 24.0, None).0;
        let menlo = measure_canvas_text(text, 24.0, Some("Menlo")).0;
        assert_ne!(default, menlo, "the family parameter must reach shaping");
    }

    #[test]
    fn ellipsis_keeps_the_longest_fitting_prefix() {
        let text = "A very long clip name that will not fit";
        let size = 20.0;
        let full = measure_canvas_text(text, size, None).0;
        let max = full / 2;
        let elided = elide_canvas_text(text, max as f32, size, None);
        assert!(elided.ends_with('…'), "elided text ends with the ellipsis");
        assert!(elided.chars().count() < text.chars().count());
        let width = measure_canvas_text(&elided, size, None).0;
        assert!(width <= max, "elided width {width} exceeds {max}");
        // One more character would overflow: the kept prefix is maximal.
        let kept = elided.chars().count() - 1;
        let longer: String = text.chars().take(kept + 1).collect();
        let trial = format!("{longer}…");
        assert!(
            measure_canvas_text(&trial, size, None).0 > max,
            "a longer prefix must not fit"
        );
    }

    #[test]
    fn ellipsis_edge_cases() {
        assert_eq!(elide_canvas_text("", 100.0, 20.0, None), "");
        assert_eq!(elide_canvas_text("abc", 0.0, 20.0, None), "");
        assert_eq!(elide_canvas_text("abc", -5.0, 20.0, None), "");
        assert_eq!(elide_canvas_text("ab", 10_000.0, 20.0, None), "ab");
        // Even the ellipsis alone is too wide: keep it as the minimum marker.
        assert_eq!(elide_canvas_text("abcdef", 1.0, 20.0, None), "…");
    }

    #[test]
    fn text_overflow_modes_trim_appropriately() {
        use crate::view::TextOverflow;
        let text = "abcdefghijklmnopqrstuvwxyz";
        let size = 16.0;
        let full = measure_canvas_text(text, size, None).0;
        let half = full / 2;

        let visible =
            elide_canvas_text_with_overflow(text, half as f32, size, None, TextOverflow::Visible);
        assert_eq!(visible, text);

        let clipped =
            elide_canvas_text_with_overflow(text, half as f32, size, None, TextOverflow::Clip);
        assert!(!clipped.contains('…'));
        assert!(measure_canvas_text(&clipped, size, None).0 <= half);

        let end_elided =
            elide_canvas_text_with_overflow(text, half as f32, size, None, TextOverflow::Ellipsis);
        assert!(end_elided.ends_with('…'));
        assert!(measure_canvas_text(&end_elided, size, None).0 <= half);

        let start_elided = elide_canvas_text_with_overflow(
            text,
            half as f32,
            size,
            None,
            TextOverflow::StartEllipsis,
        );
        assert!(start_elided.starts_with('…'));
        assert!(measure_canvas_text(&start_elided, size, None).0 <= half);

        let center_elided = elide_canvas_text_with_overflow(
            text,
            half as f32,
            size,
            None,
            TextOverflow::CenterEllipsis,
        );
        assert!(center_elided.contains('…'));
        assert!(!center_elided.starts_with('…'));
        assert!(!center_elided.ends_with('…'));
        assert!(measure_canvas_text(&center_elided, size, None).0 <= half);
    }
}
