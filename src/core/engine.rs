use std::num::NonZeroUsize;

use vello::{AaConfig, Renderer, RendererOptions, Scene, peniko::Color, util::RenderSurface};

/// Owns Vello's renderer and a scene that paints the window with Ame's starter color.
pub struct Engine {
    renderer: Renderer,
}

impl Engine {
    pub fn new(device: &vello::wgpu::Device) -> Result<Self, vello::Error> {
        let renderer = Renderer::new(
            device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: [AaConfig::Area].into_iter().collect(),
                num_init_threads: NonZeroUsize::new(1),
                pipeline_cache: None,
            },
        )?;

        Ok(Self { renderer })
    }

    /// Draws the scene into Vello's surface texture, then presents it to the window.
    pub fn render(
        &mut self,
        context: &vello::util::RenderContext,
        surface: &mut RenderSurface<'static>,
        scene: &Scene,
        background: Color,
    ) -> Result<bool, RenderError> {
        let device = &context.devices[surface.dev_id];
        let width = surface.config.width;
        let height = surface.config.height;

        self.render_to_texture(
            &device.device,
            &device.queue,
            scene,
            &surface.target_view,
            width,
            height,
            background,
        )?;

        let frame = match surface.surface.get_current_texture() {
            vello::wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            vello::wgpu::CurrentSurfaceTexture::Outdated
            | vello::wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
                context.configure_surface(surface);
                return Ok(false);
            }
            vello::wgpu::CurrentSurfaceTexture::Occluded
            | vello::wgpu::CurrentSurfaceTexture::Timeout => return Ok(false),
            vello::wgpu::CurrentSurfaceTexture::Lost => return Err(RenderError::SurfaceLost),
            vello::wgpu::CurrentSurfaceTexture::Validation => {
                return Err(RenderError::SurfaceValidation);
            }
        };

        let mut encoder =
            device
                .device
                .create_command_encoder(&vello::wgpu::CommandEncoderDescriptor {
                    label: Some("ame-ui surface blit"),
                });
        surface.blitter.copy(
            &device.device,
            &mut encoder,
            &surface.target_view,
            &frame
                .texture
                .create_view(&vello::wgpu::TextureViewDescriptor::default()),
        );
        device.queue.submit([encoder.finish()]);
        device.queue.present(frame);
        Ok(true)
    }

    /// Reconfigures a surface after wgpu reports it was lost. A lost surface
    /// is recoverable while the device remains valid; device loss itself
    /// requires recreating the render context and renderer.
    pub fn recover_surface(
        &self,
        context: &vello::util::RenderContext,
        surface: &mut RenderSurface<'static>,
    ) {
        context.configure_surface(surface);
    }

    /// Renders a Vello scene into an existing `Rgba8Unorm` storage texture.
    /// This is also the rendering primitive used by isolated visual previews.
    #[allow(clippy::too_many_arguments)]
    pub fn render_to_texture(
        &mut self,
        device: &vello::wgpu::Device,
        queue: &vello::wgpu::Queue,
        scene: &Scene,
        target: &vello::wgpu::TextureView,
        width: u32,
        height: u32,
        background: Color,
    ) -> Result<(), RenderError> {
        self.renderer.render_to_texture(
            device,
            queue,
            scene,
            target,
            &vello::RenderParams {
                base_color: background,
                width,
                height,
                antialiasing_method: AaConfig::Area,
            },
        )?;
        Ok(())
    }

    /// Registers a host-rendered texture as a Vello image resource.
    ///
    /// The texture must be created on this renderer's device, use
    /// `Rgba8Unorm`, and include `COPY_SRC`. Vello copies it into its image
    /// atlas on frames that use it; this stays GPU-side but is not zero-copy.
    pub fn register_canvas_texture(
        &mut self,
        texture: vello::wgpu::Texture,
    ) -> Result<vello::peniko::ImageData, String> {
        validate_canvas_texture(&texture, None)?;
        Ok(self.renderer.register_texture(texture))
    }

    /// Replaces the GPU texture backing a registered canvas image and returns
    /// the previous texture for reuse. Dimensions must match the registration.
    pub fn replace_canvas_texture(
        &mut self,
        image: &vello::peniko::ImageData,
        texture: vello::wgpu::Texture,
    ) -> Result<vello::wgpu::Texture, String> {
        validate_canvas_texture(&texture, Some((image.width, image.height)))?;
        let source = vello::wgpu::TexelCopyTextureInfoBase {
            texture,
            mip_level: 0,
            origin: vello::wgpu::Origin3d::ZERO,
            aspect: vello::wgpu::TextureAspect::All,
        };
        self.renderer
            .override_image(image, Some(source))
            .map(|previous| previous.texture)
            .ok_or_else(|| "canvas texture is not registered with this renderer".to_owned())
    }

    /// Releases a texture previously registered with this renderer.
    pub fn unregister_canvas_texture(&mut self, image: vello::peniko::ImageData) {
        self.renderer.unregister_texture(image);
    }
}

fn validate_canvas_texture(
    texture: &vello::wgpu::Texture,
    expected_size: Option<(u32, u32)>,
) -> Result<(), String> {
    if texture.width() == 0 || texture.height() == 0 {
        return Err("canvas texture dimensions must be non-zero".to_owned());
    }
    if texture.format() != vello::wgpu::TextureFormat::Rgba8Unorm {
        return Err("canvas texture format must be Rgba8Unorm".to_owned());
    }
    if !texture
        .usage()
        .contains(vello::wgpu::TextureUsages::COPY_SRC)
    {
        return Err("canvas texture usage must include COPY_SRC".to_owned());
    }
    if let Some((width, height)) = expected_size
        && (texture.width(), texture.height()) != (width, height)
    {
        return Err(format!(
            "canvas texture size changed from {width}x{height} to {}x{}; register a new canvas image",
            texture.width(),
            texture.height()
        ));
    }
    Ok(())
}

#[derive(Debug)]
pub enum RenderError {
    Vello(vello::Error),
    SurfaceLost,
    SurfaceValidation,
}

impl From<vello::Error> for RenderError {
    fn from(error: vello::Error) -> Self {
        Self::Vello(error)
    }
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Vello(error) => write!(formatter, "Vello render failed: {error}"),
            Self::SurfaceLost => formatter.write_str("window surface was lost"),
            Self::SurfaceValidation => formatter.write_str("window surface validation failed"),
        }
    }
}

impl std::error::Error for RenderError {}
