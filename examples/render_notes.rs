//! Render compact, desktop, and dark Notes previews offscreen.

#![allow(dead_code)]

#[path = "notes.rs"]
mod notes;

use std::{error::Error, path::PathBuf, sync::mpsc};

use ame_ui::{
    app::{App, StateContext, Viewport},
    core::engine::Engine,
    event::AmeEvent,
    theme::Theme,
    widgets::WidgetRenderer,
};
use vello::{Scene, util::RenderContext, wgpu};

fn main() -> Result<(), Box<dyn Error>> {
    let output_dir = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/ame-ui-previews"));
    std::fs::create_dir_all(&output_dir)?;

    let mut context = RenderContext::new();
    let device_id = pollster::block_on(context.device(None)).ok_or("no wgpu adapter found")?;
    let handle = &context.devices[device_id];
    let device = &handle.device;
    let queue = &handle.queue;
    let mut engine = Engine::new(device)?;
    let state = StateContext::default();
    let mut app = notes::create_app(&state);
    let mut widget_states = state.view_state_store();

    for (name, viewport, theme) in [
        (
            "compact-light",
            Viewport {
                width: 680,
                height: 480,
            },
            Theme::light(),
        ),
        (
            "desktop-light",
            Viewport {
                width: 1040,
                height: 720,
            },
            Theme::light(),
        ),
        (
            "desktop-dark",
            Viewport {
                width: 1040,
                height: 720,
            },
            Theme::dark(),
        ),
    ] {
        app.on_event(&AmeEvent::Resized {
            width: viewport.width,
            height: viewport.height,
        });
        let tree = app.view().build()?.tree;
        let mut renderer = WidgetRenderer::new();
        let mut scene = Scene::new();
        renderer.draw(&mut scene, &tree, viewport, &mut widget_states, &theme, 1.0)?;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Ame Notes offscreen preview"),
            size: wgpu::Extent3d {
                width: viewport.width,
                height: viewport.height,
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
            viewport.width,
            viewport.height,
            theme.background,
        )?;
        let pixels = read_texture(device, queue, &texture, viewport.width, viewport.height)?;
        let image = image::RgbaImage::from_raw(viewport.width, viewport.height, pixels)
            .ok_or("GPU readback returned the wrong number of pixels")?;
        let path = output_dir.join(format!("notes-{name}.png"));
        image.save(&path)?;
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
    let padded_row_bytes =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Ame Notes preview readback"),
        size: u64::from(padded_row_bytes) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Ame Notes preview copy"),
    });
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
                bytes_per_row: Some(padded_row_bytes),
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
    for row in 0..height as usize {
        let start = row * padded_row_bytes as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    Ok(pixels)
}
