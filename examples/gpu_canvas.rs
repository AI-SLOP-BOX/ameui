//! Minimal example of embedding a host-rendered wgpu texture in an Ame Canvas.

use ame_ui::{
    app::{self, App, CanvasBounds, CanvasContext, Viewport, WindowConfig},
    view::{View, ViewTree},
};
use vello::wgpu;

#[derive(Default)]
struct GpuCanvasApp {
    texture: Option<ame_ui::CanvasTexture>,
}

impl App for GpuCanvasApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame GPU Canvas".to_owned(),
            ..WindowConfig::default()
        }
    }

    fn content_max_width(&self) -> Option<f32> {
        None
    }

    fn view(&mut self) -> View {
        View::canvas("gpu-preview")
    }

    fn draw_canvas(
        &mut self,
        canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: CanvasBounds,
        context: &mut CanvasContext<'_>,
        _viewport: Viewport,
        _tree: &ViewTree,
    ) {
        if canvas_id != "gpu-preview" {
            return;
        }

        if self.texture.is_none() {
            let texture = context.device().create_texture(&wgpu::TextureDescriptor {
                label: Some("Ame host-rendered canvas"),
                size: wgpu::Extent3d {
                    width: 512,
                    height: 288,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let mut encoder =
                context
                    .device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("Ame GPU canvas clear"),
                    });
            {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Ame GPU canvas background"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: 0.055,
                                g: 0.075,
                                b: 0.10,
                                a: 1.0,
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            }
            context.queue().submit([encoder.finish()]);
            self.texture = context.register_texture(texture).ok();
        }

        if let Some(texture) = &self.texture {
            context.draw_texture(scene, texture, bounds);
        }
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run(GpuCanvasApp::default())
}
