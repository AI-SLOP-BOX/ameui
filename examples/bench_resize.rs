//! Measures view-tree construction, CPU layout/scene building, and completed
//! offscreen Vello frames across compact, ordinary, and wide viewport sizes.
//! No native window opens.

#![allow(dead_code)]

#[path = "control_center.rs"]
mod control_center;

use std::{error::Error, time::Instant};

use ame_ui::{
    app::{App, StateContext, Viewport},
    core::engine::Engine,
    widgets::WidgetRenderer,
};
use vello::{Scene, util::RenderContext, wgpu};

fn main() -> Result<(), Box<dyn Error>> {
    let iterations = std::env::args()
        .nth(1)
        .map(|value| value.parse::<usize>())
        .transpose()?
        .unwrap_or(60)
        .clamp(3, 1000);
    let sizes = [
        Viewport {
            width: 560,
            height: 420,
        },
        Viewport {
            width: 840,
            height: 620,
        },
        Viewport {
            width: 1200,
            height: 800,
        },
    ];
    let mut context = RenderContext::new();
    let device_id = pollster::block_on(context.device(None)).ok_or("no wgpu adapter found")?;
    let handle = &context.devices[device_id];
    let device = &handle.device;
    let queue = &handle.queue;
    let mut engine = Engine::new(device)?;
    let state = StateContext::default();
    let mut app = control_center::create_app(&state);
    let theme = app.theme();
    let mut widget_states = state.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let targets = sizes
        .iter()
        .map(|viewport| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Ame UI resize benchmark target"),
                size: wgpu::Extent3d {
                    width: viewport.width,
                    height: viewport.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            (texture, view)
        })
        .collect::<Vec<_>>();
    let mut view_ms = Vec::with_capacity(iterations);
    let mut layout_ms = Vec::with_capacity(iterations);
    let mut gpu_ms = Vec::with_capacity(iterations);
    let mut total_ms = Vec::with_capacity(iterations);

    for index in 0..iterations + 8 {
        let size_index = index % sizes.len();
        let viewport = sizes[size_index];
        let start = Instant::now();
        let tree = app.view().build()?.tree;
        let view_done = Instant::now();
        let mut scene = Scene::new();
        renderer.draw_with_layout_reuse(
            &mut scene,
            &tree,
            viewport,
            &mut widget_states,
            &theme,
            1.0,
            index > 0,
        )?;
        let layout_done = Instant::now();
        engine.render_to_texture(
            device,
            queue,
            &scene,
            &targets[size_index].1,
            viewport.width,
            viewport.height,
            theme.background,
        )?;
        device.poll(wgpu::PollType::wait_indefinitely())?;
        if index >= 8 {
            view_ms.push(view_done.duration_since(start).as_secs_f64() * 1000.0);
            layout_ms.push(layout_done.duration_since(view_done).as_secs_f64() * 1000.0);
            gpu_ms.push(Instant::now().duration_since(layout_done).as_secs_f64() * 1000.0);
            total_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }

    let report = |label: &str, timings: &mut [f64]| {
        timings.sort_by(f64::total_cmp);
        let percentile = |p: f64| -> f64 {
            let index = ((timings.len() - 1) as f64 * p).ceil() as usize;
            timings[index]
        };
        println!(
            "{label}: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
            percentile(0.50),
            percentile(0.95),
            timings[timings.len() - 1]
        );
    };
    println!(
        "Control Center resize frame (rebuilt view + Vello GPU completion), {iterations} samples:"
    );
    report("view construction + validation", &mut view_ms);
    report("layout + scene", &mut layout_ms);
    report("Vello + GPU wait", &mut gpu_ms);
    report("total", &mut total_ms);
    Ok(())
}
