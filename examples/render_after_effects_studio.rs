//! Offscreen, non-intrusive preview of the Ame VFX workspace.
#![allow(dead_code)]

#[path = "after_effects_studio.rs"]
mod after_effects_studio;

use std::{error::Error, path::PathBuf, sync::mpsc};

use ame_ui::{
    app::{App, CanvasContext, StateContext, Viewport},
    core::engine::Engine,
    event::AmeEvent,
    view::ViewId,
    widgets::WidgetRenderer,
};
use vello::{Scene, util::RenderContext, wgpu};

fn main() -> Result<(), Box<dyn Error>> {
    let output_dir = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/ame-ui-after-effects-preview"));
    std::fs::create_dir_all(&output_dir)?;

    let mut app = after_effects_studio::AfterEffectsStudio::new()?;
    let state_context = StateContext::default();
    let mut states = state_context.view_state_store();
    let mut context = RenderContext::new();
    let device_id = pollster::block_on(context.device(None)).ok_or("no wgpu adapter found")?;
    let handle = &context.devices[device_id];
    let device = &handle.device;
    let queue = &handle.queue;
    let mut engine = Engine::new(device)?;

    for (name, width, height, action) in [
        ("home", 1080, 760, None),
        ("home-compact", 640, 480, Some("go_home")),
        ("desktop", 1080, 760, Some("open_project")),
        ("reference-size", 1587, 1000, Some("open_project")),
        ("export", 1080, 760, Some("go_export")),
        ("export-compact", 640, 480, Some("go_export")),
        ("minimum", 640, 480, Some("back_to_editor")),
        ("short-window", 1080, 540, None),
    ] {
        if let Some(action) = action {
            app.on_event(&AmeEvent::ActionInvoked {
                target: ViewId(0),
                action_id: action.to_owned(),
                value: None,
            });
        }
        app.on_event(&AmeEvent::Resized { width, height });
        let tree = app.shared_view_tree().ok_or("missing view tree")?;
        let theme = app.theme();
        let mut renderer = WidgetRenderer::new();
        renderer.set_max_content_width(app.content_max_width());
        let mut scene = Scene::new();
        {
            let mut canvas_context =
                CanvasContext::new(device, queue, &mut engine, &theme, &app.font_data());
            renderer.draw_with_canvas(
                &mut scene,
                &tree,
                Viewport { width, height },
                &mut states,
                &theme,
                1.0,
                |canvas_id, scene, bounds| {
                    app.draw_canvas(
                        canvas_id,
                        scene,
                        bounds,
                        &mut canvas_context,
                        Viewport { width, height },
                        &tree,
                    );
                },
            )?;
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Ame Motion Studio preview"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        engine.render_to_texture(
            device,
            queue,
            &scene,
            &view,
            width,
            height,
            theme.background,
        )?;
        let pixels = read_texture(device, queue, &texture, width, height)?;
        let path = output_dir.join(format!("after-effects-studio-{name}.png"));
        image::RgbaImage::from_raw(width, height, pixels)
            .ok_or("GPU readback returned the wrong number of pixels")?
            .save(&path)?;
        println!("{}", path.display());
    }
    Ok(())
}

fn read_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, Box<dyn Error>> {
    let row_bytes = width * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Ame Studio preview readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely())?;
    receiver.recv()??;
    let mapped = slice.get_mapped_range()?;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for row in mapped.chunks_exact(padded as usize).take(height as usize) {
        pixels.extend_from_slice(&row[..row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    Ok(pixels)
}
