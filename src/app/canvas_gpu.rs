use super::*;

impl<'a> CanvasContext<'a> {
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
    fn record_error<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
        if let Err(ref err) = result {
            self.draw_errors.push(err.clone());
        }
        result
    }

    /// On `Err`, the error is also queued for `App::on_canvas_draw_error` (#125).
    pub fn register_texture(
        &mut self,
        texture: vello::wgpu::Texture,
    ) -> Result<CanvasTexture, String> {
        let res = self
            .engine
            .register_canvas_texture(texture)
            .map(|image| CanvasTexture { image });
        self.record_error(res)
    }

    /// Composite a wide-range (`Rgba16Float`) texture directly into this
    /// frame, bypassing Vello's SDR image atlas entirely. `rect` is in
    /// physical pixels of the render target. The source keeps its own
    /// texture allocation; only one GPU tone-map/blit pass runs, and there is
    /// no CPU readback or staging copy.
    ///
    /// On `Err`, the error is also queued for `App::on_canvas_draw_error` (#125).
    pub fn composite_hdr_texture(
        &mut self,
        texture: &vello::wgpu::Texture,
        rect: [f32; 4],
    ) -> Result<(), String> {
        if let Err(err) = crate::core::engine::validate_canvas_texture(texture, None) {
            return self.record_error(Err(err));
        }
        if !crate::core::hdr_overlay::layer_rect_is_valid(rect) {
            return self.record_error(Err(
                "HDR overlay rect must be finite with positive size".to_owned()
            ));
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
    /// On `Err`, the error is also queued for `App::on_canvas_draw_error` (#125).
    pub fn composite_gpu_texture(
        &mut self,
        texture: &vello::wgpu::Texture,
        bounds: CanvasBounds,
    ) -> Result<(), String> {
        if let Err(err) = crate::core::engine::validate_canvas_texture(texture, None) {
            return self.record_error(Err(err));
        }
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
            return self.record_error(Err(
                "GPU overlay rect must be finite with positive size".to_owned()
            ));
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
    /// On `Err`, the error is also queued for `App::on_canvas_draw_error` (#125).
    pub fn replace_texture(
        &mut self,
        handle: &CanvasTexture,
        texture: vello::wgpu::Texture,
    ) -> Result<vello::wgpu::Texture, String> {
        let res = self.engine.replace_canvas_texture(&handle.image, texture);
        self.record_error(res)
    }

    /// Borrow-based texture registration that keeps the caller's `wgpu::Texture`
    /// handle intact on error (#105). On `Err`, the error is also queued for
    /// `App::on_canvas_draw_error` (#125).
    pub fn try_register_texture(
        &mut self,
        texture: &vello::wgpu::Texture,
    ) -> Result<CanvasTexture, String> {
        let res = self
            .engine
            .register_canvas_texture(texture.clone())
            .map(|image| CanvasTexture { image });
        self.record_error(res)
    }

    /// Borrow-based in-place texture update (#105). On `Err`, both `handle` and
    /// the caller's `texture` remain intact so the host can retry without
    /// reallocating, and the error is queued for `App::on_canvas_draw_error`.
    pub fn update_texture(
        &mut self,
        handle: &mut CanvasTexture,
        texture: &vello::wgpu::Texture,
    ) -> Result<(), String> {
        match self
            .engine
            .replace_canvas_texture(&handle.image, texture.clone())
        {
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
        self.gpu
            .device
            .create_texture(&vello::wgpu::TextureDescriptor {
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
        self.gpu
            .device
            .create_texture(&vello::wgpu::TextureDescriptor {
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
