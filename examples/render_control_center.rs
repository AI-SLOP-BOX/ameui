//! Render control-center previews offscreen without creating or resizing a window.

#![allow(dead_code)]

#[path = "control_center.rs"]
mod control_center;

use std::{error::Error, path::PathBuf, sync::mpsc};

use ame_ui::{
    app::{App, StateContext, Viewport},
    core::engine::Engine,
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
    let mut app = control_center::create_app(&state);
    let theme = app.theme();

    for (name, width, height) in [("compact", 560, 420), ("desktop", 840, 620)] {
        let viewport = Viewport { width, height };
        let tree = app.view().build()?.tree;
        let mut widget_states = state.view_state_store();
        let mut renderer = WidgetRenderer::new();
        let mut scene = Scene::new();
        renderer.draw(&mut scene, &tree, viewport, &mut widget_states, &theme, 1.0)?;

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Ame UI isolated preview"),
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
        let image = image::RgbaImage::from_raw(width, height, pixels)
            .ok_or("GPU readback returned the wrong number of pixels")?;
        let path = output_dir.join(format!("control-center-{name}.png"));
        image.save(&path)?;
        println!("{}", path.display());

        if name == "desktop" {
            let mut hover_renderer = WidgetRenderer::new();
            let mut hover_scene = Scene::new();
            hover_renderer.draw(
                &mut hover_scene,
                &tree,
                viewport,
                &mut widget_states,
                &theme,
                1.0,
            )?;
            hover_renderer.update_hover(730.0, 60.0);
            hover_renderer.invalidate_paint_cache();
            hover_scene.reset();
            hover_renderer.draw(
                &mut hover_scene,
                &tree,
                viewport,
                &mut widget_states,
                &theme,
                1.0,
            )?;
            engine.render_to_texture(
                device,
                queue,
                &hover_scene,
                &view,
                width,
                height,
                theme.background,
            )?;
            let pixels = read_texture(device, queue, &texture, width, height)?;
            let hover_path = output_dir.join("control-center-light-hover.png");
            image::RgbaImage::from_raw(width, height, pixels)
                .ok_or("GPU readback returned the wrong number of pixels")?
                .save(&hover_path)?;
            println!("{}", hover_path.display());

            // Check the second semantic palette and a keyboard focus treatment
            // through the same renderer used by the native runtime.
            let dark = Theme::dark();
            let mut dark_renderer = WidgetRenderer::new();
            let mut dark_scene = Scene::new();
            dark_renderer.draw(
                &mut dark_scene,
                &tree,
                viewport,
                &mut widget_states,
                &dark,
                1.0,
            )?;
            dark_renderer.set_focus_at(730.0, 60.0);
            dark_renderer.invalidate_paint_cache();
            dark_scene.reset();
            dark_renderer.draw(
                &mut dark_scene,
                &tree,
                viewport,
                &mut widget_states,
                &dark,
                1.0,
            )?;
            engine.render_to_texture(
                device,
                queue,
                &dark_scene,
                &view,
                width,
                height,
                dark.background,
            )?;
            let pixels = read_texture(device, queue, &texture, width, height)?;
            let dark_path = output_dir.join("control-center-dark-focused.png");
            image::RgbaImage::from_raw(width, height, pixels)
                .ok_or("GPU readback returned the wrong number of pixels")?
                .save(&dark_path)?;
            println!("{}", dark_path.display());
        }

        if name == "compact" && renderer.scroll_at(f64::from(width / 2), 200.0, -2000.0) {
            renderer.invalidate_paint_cache();
            let mut scrolled_scene = Scene::new();
            renderer.draw(
                &mut scrolled_scene,
                &tree,
                viewport,
                &mut widget_states,
                &theme,
                1.0,
            )?;
            engine.render_to_texture(
                device,
                queue,
                &scrolled_scene,
                &view,
                width,
                height,
                theme.background,
            )?;
            let pixels = read_texture(device, queue, &texture, width, height)?;
            let scrolled_path = output_dir.join("control-center-compact-scrolled.png");
            image::RgbaImage::from_raw(width, height, pixels)
                .ok_or("GPU readback returned the wrong number of pixels")?
                .save(&scrolled_path)?;
            println!("{}", scrolled_path.display());
        }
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
        label: Some("Ame UI preview readback"),
        size: u64::from(padded_row_bytes) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Ame UI preview copy"),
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
