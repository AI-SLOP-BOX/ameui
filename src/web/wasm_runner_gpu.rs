use super::*;

pub(super) struct WebGpuState {
    pub(super) surface: vello::wgpu::Surface<'static>,
    pub(super) device: vello::wgpu::Device,
    pub(super) queue: vello::wgpu::Queue,
    pub(super) config: vello::wgpu::SurfaceConfiguration,
    pub(super) renderer: vello::Renderer,
    pub(super) target_texture: vello::wgpu::Texture,
    pub(super) target_view: vello::wgpu::TextureView,
    pub(super) blitter: vello::wgpu::util::TextureBlitter,
}

pub(super) fn create_render_target(
    device: &vello::wgpu::Device,
    width: u32,
    height: u32,
) -> (vello::wgpu::Texture, vello::wgpu::TextureView) {
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("ame-ui web render target"),
        size: vello::wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING
            | vello::wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
    (texture, view)
}

impl WebGpuState {
    pub(super) fn new(
        surface: vello::wgpu::Surface<'static>,
        device: vello::wgpu::Device,
        queue: vello::wgpu::Queue,
        config: vello::wgpu::SurfaceConfiguration,
        renderer: vello::Renderer,
        blitter: vello::wgpu::util::TextureBlitter,
        width: u32,
        height: u32,
    ) -> Self {
        let (target_texture, target_view) = create_render_target(&device, width, height);
        Self {
            surface,
            device,
            queue,
            config,
            renderer,
            target_texture,
            target_view,
            blitter,
        }
    }

    pub(super) fn resize(&mut self, width: u32, height: u32) {
        let width = width.clamp(1, MAX_WEB_DIMENSION);
        let height = height.clamp(1, MAX_WEB_DIMENSION);
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        let (texture, view) = create_render_target(&self.device, width, height);
        self.target_texture = texture;
        self.target_view = view;
    }

    pub(super) fn present_scene(
        &mut self,
        scene: &vello::Scene,
        background: vello::peniko::Color,
    ) -> Result<bool, JsValue> {
        use vello::wgpu;
        let width = self.config.width;
        let height = self.config.height;
        if width == 0 || height == 0 {
            return Ok(false);
        }

        // Vello requires a non-empty resource patch table; mirror the native
        // engine's keepalive so solid-only scenes still rasterize.
        static KEEPALIVE: std::sync::OnceLock<vello::peniko::ImageData> =
            std::sync::OnceLock::new();
        let mut keepalive_scene;
        let active_scene = if scene.encoding().resources.patches.is_empty() {
            let image = KEEPALIVE.get_or_init(|| vello::peniko::ImageData {
                data: vello::peniko::Blob::new(std::sync::Arc::new([0u8; 4])),
                format: vello::peniko::ImageFormat::Rgba8,
                alpha_type: vello::peniko::ImageAlphaType::Alpha,
                width: 1,
                height: 1,
            });
            keepalive_scene = vello::Scene::new();
            keepalive_scene.append(scene, None);
            keepalive_scene.draw_image(image, vello::kurbo::Affine::translate((-16.0, -16.0)));
            &keepalive_scene
        } else {
            scene
        };

        self.renderer
            .render_to_texture(
                &self.device,
                &self.queue,
                active_scene,
                &self.target_view,
                &vello::RenderParams {
                    base_color: background,
                    width,
                    height,
                    antialiasing_method: vello::AaConfig::Area,
                },
            )
            .map_err(|e| JsValue::from_str(&format!("vello render_to_texture failed: {e}")))?;

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                match self.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(frame)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
                    other => {
                        return Err(JsValue::from_str(&format!(
                            "surface unavailable after reconfigure: {other:?}"
                        )));
                    }
                }
            }
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Timeout => {
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                return Err(JsValue::from_str("surface lost during present"));
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err(JsValue::from_str("surface validation error during present"));
            }
        };

        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ame-ui web present blit"),
            });
        self.blitter
            .copy(&self.device, &mut encoder, &self.target_view, &frame_view);
        self.queue.submit([encoder.finish()]);
        self.queue.present(frame);
        Ok(true)
    }
}
