use std::cell::Cell;

/// Base writing direction for an app's layout and built-in text widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutDirection {
    #[default]
    LeftToRight,
    RightToLeft,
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

impl CanvasBounds {
    /// Creates a world-to-canvas mapping using this slot's logical dimensions.
    pub fn transform(&self, camera: crate::canvas::Camera2D) -> crate::canvas::CanvasTransform {
        camera.transform(self.width as f64, self.height as f64)
    }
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

/// GPU access available while an application records a Canvas slot.
/// Textures must be created from this context's device to share the renderer.
pub struct CanvasContext<'a> {
    device: &'a vello::wgpu::Device,
    queue: &'a vello::wgpu::Queue,
    engine: &'a mut crate::core::engine::Engine,
    texture_draws: Cell<usize>,
    texture_bytes_referenced: Cell<usize>,
}

impl<'a> CanvasContext<'a> {
    /// Build a canvas context for a custom renderer using its own Vello engine.
    pub fn new(
        device: &'a vello::wgpu::Device,
        queue: &'a vello::wgpu::Queue,
        engine: &'a mut crate::core::engine::Engine,
    ) -> Self {
        Self {
            device,
            queue,
            engine,
            texture_draws: Cell::new(0),
            texture_bytes_referenced: Cell::new(0),
        }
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
    /// True while Space is held with the pointer over a canvas and no text
    /// editor owning keyboard input. Apps can use this for temporary pan tools.
    pub space_pressed: bool,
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
