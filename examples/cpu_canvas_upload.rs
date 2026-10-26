//! CPU-generated RGBA frames uploaded to a same-device Ame Canvas texture.
//!
//! This is a safe integration starting point for a host renderer that cannot
//! yet use Ame's wgpu device directly. It also demonstrates timeline scrubbing
//! with pointer coordinates relative to the Canvas slot.

use ame_ui::{
    app::{
        self, App, CanvasBounds, CanvasContext, CanvasPointerEvent, CanvasPointerPhase, Viewport,
        WindowConfig,
    },
    view::{View, ViewTree},
};
use vello::wgpu;

const FRAME_WIDTH: u32 = 640;
const FRAME_HEIGHT: u32 = 360;

#[derive(Default)]
struct CpuCanvasApp {
    image: Option<ame_ui::CanvasTexture>,
    reusable_texture: Option<wgpu::Texture>,
    playhead: f32,
    canvas_width: f32,
}

impl App for CpuCanvasApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame CPU Canvas Upload".to_owned(),
            ..WindowConfig::default()
        }
    }

    fn content_max_width(&self) -> Option<f32> {
        None
    }

    fn view(&mut self) -> View {
        View::canvas("cpu-preview")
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
        if canvas_id != "cpu-preview" {
            return;
        }
        self.canvas_width = bounds.width;

        let pixels = make_frame(self.playhead);
        let texture = self.reusable_texture.take().unwrap_or_else(|| {
            context.device().create_texture(&wgpu::TextureDescriptor {
                label: Some("CPU-generated Ame canvas frame"),
                size: wgpu::Extent3d {
                    width: FRAME_WIDTH,
                    height: FRAME_HEIGHT,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        });

        context.queue().write_texture(
            texture.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(FRAME_WIDTH * 4),
                rows_per_image: Some(FRAME_HEIGHT),
            },
            wgpu::Extent3d {
                width: FRAME_WIDTH,
                height: FRAME_HEIGHT,
                depth_or_array_layers: 1,
            },
        );

        if let Some(image) = &self.image {
            match context.replace_texture(image, texture) {
                Ok(previous) => self.reusable_texture = Some(previous),
                Err(error) => {
                    eprintln!("could not update Canvas texture: {error}");
                    return;
                }
            }
        } else {
            match context.register_texture(texture) {
                Ok(image) => self.image = Some(image),
                Err(error) => {
                    eprintln!("could not register Canvas texture: {error}");
                    return;
                }
            }
        }

        if let Some(image) = &self.image {
            context.draw_texture(scene, image, bounds);
        }
    }

    fn on_canvas_pointer_event(&mut self, canvas_id: &str, event: CanvasPointerEvent) -> bool {
        if canvas_id != "cpu-preview" || self.canvas_width <= 0.0 {
            return false;
        }
        if matches!(
            event.phase,
            CanvasPointerPhase::Down | CanvasPointerPhase::Moved
        ) {
            self.playhead = (event.x as f32 / self.canvas_width).clamp(0.0, 1.0);
            return true;
        }
        event.phase == CanvasPointerPhase::Up
    }
}

fn make_frame(playhead: f32) -> Vec<u8> {
    let mut pixels = vec![0_u8; (FRAME_WIDTH * FRAME_HEIGHT * 4) as usize];
    let playhead_x = (playhead * (FRAME_WIDTH - 1) as f32).round() as u32;
    let timeline_top = FRAME_HEIGHT - 42;

    for y in 0..FRAME_HEIGHT {
        for x in 0..FRAME_WIDTH {
            let offset = ((y * FRAME_WIDTH + x) * 4) as usize;
            let color = if y >= timeline_top {
                if y == timeline_top || y == FRAME_HEIGHT - 1 {
                    [72, 79, 89, 255]
                } else if x % 80 == 0 {
                    [82, 91, 102, 255]
                } else {
                    [30, 35, 43, 255]
                }
            } else {
                let glow = ((x + y) % 48 == 0) as u8 * 12;
                [18 + glow, 27 + glow, 39 + glow, 255]
            };
            pixels[offset..offset + 4].copy_from_slice(&color);
        }
    }

    for y in 0..FRAME_HEIGHT {
        for x in playhead_x.saturating_sub(1)..=(playhead_x + 1).min(FRAME_WIDTH - 1) {
            let offset = ((y * FRAME_WIDTH + x) * 4) as usize;
            pixels[offset..offset + 4].copy_from_slice(&[255, 117, 51, 255]);
        }
    }

    pixels
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run(CpuCanvasApp::default())
}
