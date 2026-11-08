//! Offscreen Canvas frame benchmark; it never opens a native window.
//!
//! Usage: `cargo run --release --example bench_canvas -- [frames] [width] [height]`

use std::{error::Error, time::Instant};

use ame_ui::{
    app::{CanvasContext, StateContext, Viewport},
    asset::AssetStore,
    core::engine::Engine,
    theme::Theme,
    view::{ButtonView, View},
    widgets::WidgetRenderer,
};
use vello::{Scene, util::RenderContext, wgpu};

const WARMUP: usize = 5;

#[derive(Clone, Copy)]
enum Case {
    Empty,
    StaticTexture,
    UpdatedTexture,
}

impl Case {
    fn name(self) -> &'static str {
        match self {
            Self::Empty => "Canvas slot, no host drawing",
            Self::StaticTexture => "Canvas, registered static texture",
            Self::UpdatedTexture => "Canvas, GPU-rendered texture replaced each frame",
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let frames = args
        .first()
        .map(|value| value.parse::<usize>())
        .transpose()?
        .unwrap_or(30)
        .clamp(3, 300);
    let viewport = Viewport {
        width: args
            .get(1)
            .map(|value| value.parse())
            .transpose()?
            .unwrap_or(1920),
        height: args
            .get(2)
            .map(|value| value.parse())
            .transpose()?
            .unwrap_or(1080),
    };
    println!(
        "Ame Canvas offscreen benchmark: {}x{}, {} measured frames, {} warmups; no window",
        viewport.width, viewport.height, frames, WARMUP
    );
    for case in [Case::Empty, Case::StaticTexture, Case::UpdatedTexture] {
        run_case(case, viewport, frames)?;
    }
    Ok(())
}

fn run_case(case: Case, viewport: Viewport, frames: usize) -> Result<(), Box<dyn Error>> {
    let mut context = RenderContext::new();
    let device_id = pollster::block_on(context.device(None)).ok_or("no wgpu adapter found")?;
    let handle = &context.devices[device_id];
    let device = &handle.device;
    let queue = &handle.queue;
    let mut engine = Engine::new(device)?;
    let mut widgets = WidgetRenderer::new();
    let state_context = StateContext::default();
    let mut state = state_context.view_state_store();
    let tree_started = Instant::now();
    let tree = workspace_view().build()?.tree;
    let tree_build_ms = tree_started.elapsed().as_secs_f64() * 1000.0;
    let output = make_texture(
        device,
        viewport.width,
        viewport.height,
        "Ame Canvas benchmark output",
        wgpu::TextureUsages::STORAGE_BINDING,
    );
    let output_view = output.create_view(&wgpu::TextureViewDescriptor::default());

    let mut image = None;
    let mut update_target = None;
    let theme = Theme::default();
    if !matches!(case, Case::Empty) {
        let initial = make_canvas_texture(device, viewport);
        clear_texture(device, queue, &initial, 0.12);
        let mut canvas_context = CanvasContext::new(device, queue, &mut engine, &theme, &[]);
        image = Some(canvas_context.register_texture(initial)?);
        if matches!(case, Case::UpdatedTexture) {
            update_target = Some(make_canvas_texture(device, viewport));
        }
    }

    struct PreviewTextureDispatch<'a> {
        image: Option<&'a ame_ui::app::CanvasTexture>,
        context: &'a mut CanvasContext<'a>,
    }
    impl ame_ui::app::CanvasSlotDispatch for PreviewTextureDispatch<'_> {
        fn draw(&mut self, canvas_id: &str, scene: &mut Scene, bounds: ame_ui::app::CanvasBounds) {
            if canvas_id == "preview"
                && let Some(image) = self.image
            {
                self.context.draw_texture(scene, image, bounds);
            }
        }
    }

    let mut host_render = Vec::with_capacity(frames);
    let mut scene_record = Vec::with_capacity(frames);
    let mut render_and_wait = Vec::with_capacity(frames);
    let assets = AssetStore::default();
    let mut reuse_layout = false;
    for frame in 0..WARMUP + frames {
        let (host_ms, scene_ms, scene) = {
            let mut canvas_context = CanvasContext::new(device, queue, &mut engine, &theme, &[]);
            let host_started = Instant::now();
            if matches!(case, Case::UpdatedTexture) {
                let target = update_target
                    .take()
                    .ok_or("missing ping-pong canvas texture")?;
                clear_texture(device, queue, &target, (frame % 7) as f64 / 7.0);
                let texture_to_reuse = canvas_context
                    .replace_texture(image.as_ref().ok_or("missing registered image")?, target)?;
                update_target = Some(texture_to_reuse);
            }
            let host_ms = host_started.elapsed().as_secs_f64() * 1000.0;

            let scene_started = Instant::now();
            let mut scene = Scene::new();
            widgets.draw_with_assets_and_canvas(
                &mut scene,
                &tree,
                viewport,
                &mut state,
                &Theme::dark(),
                1.0,
                reuse_layout,
                &assets,
                &state_context,
                &mut PreviewTextureDispatch {
                    image: image.as_ref(),
                    context: &mut canvas_context,
                },
            )?;
            reuse_layout = true;
            let scene_ms = scene_started.elapsed().as_secs_f64() * 1000.0;
            (host_ms, scene_ms, scene)
        };

        let gpu_started = Instant::now();
        engine.render_to_texture(
            device,
            queue,
            &scene,
            &output_view,
            viewport.width,
            viewport.height,
            Theme::dark().background,
        )?;
        device.poll(wgpu::PollType::wait_indefinitely())?;
        let gpu_ms = gpu_started.elapsed().as_secs_f64() * 1000.0;
        if frame >= WARMUP {
            host_render.push(host_ms);
            scene_record.push(scene_ms);
            render_and_wait.push(gpu_ms);
        }
    }

    println!("\n{}:", case.name());
    println!("  view tree build + validation (one time): {tree_build_ms:.3} ms");
    report("host texture render + replace (CPU)", &mut host_render);
    report(
        "layout + widget/canvas scene record (CPU)",
        &mut scene_record,
    );
    report("Vello render + GPU completion wait", &mut render_and_wait);
    Ok(())
}

fn workspace_view() -> View {
    let toolbar = View::HStack(vec![
        View::Button(ButtonView::new("Select")),
        View::Button(ButtonView::new("Move")),
        View::Button(ButtonView::new("Rotate")),
        View::Button(ButtonView::new("Scale")),
        View::Spacer,
        View::Button(ButtonView::new("Play")),
    ]);
    let scene_panel = View::Frame {
        width: Some(250),
        height: None,
        animation: None,
        child: Box::new(View::Card(
            (0..10)
                .map(|index| {
                    View::HStack(vec![
                        View::Text(format!("Layer {index:02}")),
                        View::Spacer,
                        View::Checkbox(ame_ui::view::CheckboxView::new("Visible", true)),
                    ])
                })
                .collect(),
        )),
    };
    let inspector = View::Frame {
        width: Some(280),
        height: None,
        animation: None,
        child: Box::new(View::Card(
            (0..16)
                .map(|index| {
                    View::HStack(vec![
                        View::Text(format!("Parameter {index:02}")),
                        View::Spacer,
                        View::Slider(ame_ui::view::SliderView::new(0.5, 0.0, 1.0)),
                    ])
                })
                .collect(),
        )),
    };
    let timeline = View::Frame {
        width: None,
        height: Some(280),
        animation: None,
        child: Box::new(View::Card(
            (0..18)
                .map(|index| {
                    View::HStack(vec![
                        View::Text(format!("Track {index:02}")),
                        View::ProgressBar(((index * 13) % 100) as u8),
                    ])
                })
                .collect(),
        )),
    };
    View::VStack(vec![
        toolbar,
        View::Grow {
            weight: 1,
            child: Box::new(View::HStack(vec![
                scene_panel,
                View::canvas("preview").grow(1),
                inspector,
            ])),
        },
        timeline,
    ])
}

fn make_canvas_texture(device: &wgpu::Device, viewport: Viewport) -> wgpu::Texture {
    make_texture(
        device,
        viewport.width,
        viewport.height,
        "Ame Canvas benchmark source",
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    )
}

fn make_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    label: &'static str,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
    })
}

fn clear_texture(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, hue: f64) {
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Ame Canvas benchmark host render"),
    });
    {
        let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Ame Canvas benchmark host render pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: hue,
                        g: 0.16,
                        b: 0.3,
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
    queue.submit([encoder.finish()]);
}

fn report(label: &str, samples: &mut [f64]) {
    samples.sort_by(f64::total_cmp);
    let percentile = |p: f64| samples[((samples.len() - 1) as f64 * p).ceil() as usize];
    println!(
        "  {label}: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        percentile(0.50),
        percentile(0.95),
        samples[samples.len() - 1]
    );
}
