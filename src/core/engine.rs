use std::num::NonZeroUsize;

use vello::{AaConfig, Renderer, RendererOptions, Scene, peniko::Color, util::RenderSurface};

/// Owns Vello's renderer and a scene that paints the window with Ame's starter color.
pub struct Engine {
    renderer: Renderer,
    scene: Scene,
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

        let mut scene = Scene::new();
        scene.fill(
            vello::peniko::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            Color::from_rgb8(24, 27, 38),
            None,
            &vello::kurbo::Rect::new(0.0, 0.0, 1_000_000.0, 1_000_000.0),
        );

        Ok(Self { renderer, scene })
    }

    /// Draws the scene into Vello's surface texture, then presents it to the window.
    pub fn render(
        &mut self,
        context: &vello::util::RenderContext,
        surface: &mut RenderSurface<'static>,
    ) -> Result<(), RenderError> {
        let device = &context.devices[surface.dev_id];
        let width = surface.config.width;
        let height = surface.config.height;

        self.renderer.render_to_texture(
            &device.device,
            &device.queue,
            &self.scene,
            &surface.target_view,
            &vello::RenderParams {
                base_color: Color::from_rgb8(24, 27, 38),
                width,
                height,
                antialiasing_method: AaConfig::Area,
            },
        )?;

        let frame = match surface.surface.get_current_texture() {
            vello::wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            vello::wgpu::CurrentSurfaceTexture::Outdated
            | vello::wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
                context.configure_surface(surface);
                return Ok(());
            }
            vello::wgpu::CurrentSurfaceTexture::Occluded
            | vello::wgpu::CurrentSurfaceTexture::Timeout => return Ok(()),
            vello::wgpu::CurrentSurfaceTexture::Lost => return Err(RenderError::SurfaceLost),
            vello::wgpu::CurrentSurfaceTexture::Validation => {
                return Err(RenderError::SurfaceValidation);
            }
        };

        let mut encoder = device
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
        Ok(())
    }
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
