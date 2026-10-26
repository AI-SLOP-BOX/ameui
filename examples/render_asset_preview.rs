//! Render revisioned host-owned SVG assets through the async Vello path offscreen.

use std::{error::Error, path::PathBuf, sync::Arc, time::Duration};

use ame_ui::{
    app::{StateContext, Viewport},
    asset::{AssetData, AssetKey, AssetMime, AssetStore},
    core::engine::Engine,
    theme::Theme,
    view::{AssetImageWithFit, ImageFit, View},
    widgets::WidgetRenderer,
};
use vello::{Scene, util::RenderContext, wgpu};

fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/ame-ui-assets.png"));
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="720" height="400" viewBox="0 0 720 400"><defs><linearGradient id="g" x2="1" y2="1"><stop stop-color="#8A9B84"/><stop offset="1" stop-color="#D9C9A3"/></linearGradient></defs><rect width="720" height="400" fill="url(#g)"/><circle cx="540" cy="120" r="74" fill="#F4E9D5"/><path d="M0 330 180 170l132 128 104-104 304 206H0Z" fill="#27363B"/></svg>"##;
    let asset = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&svg[..]))?;
    let key = AssetKey::new("preview.landscape", 1)?;
    let mut assets = AssetStore::default();
    assets.insert(key.clone(), Ok(asset));
    let tree = View::VStack(vec![
        View::Title("Managed image assets".to_owned()),
        View::Caption("The host owns the bytes; decoding happens off the UI thread".to_owned()),
        View::HStack(vec![
            View::Card(vec![
                View::Caption("Cover".to_owned()),
                AssetImageWithFit("preview.landscape", 1, 320, 190, ImageFit::Cover),
            ]),
            View::Card(vec![
                View::Caption("Contain".to_owned()),
                AssetImageWithFit("preview.landscape", 1, 200, 190, ImageFit::Contain),
            ]),
            View::Card(vec![
                View::Caption("Fill".to_owned()),
                AssetImageWithFit("preview.landscape", 1, 160, 190, ImageFit::Fill),
            ]),
        ]),
    ])
    .build()?
    .tree;
    let viewport = Viewport {
        width: 980,
        height: 360,
    };
    let theme = Theme::light();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut widgets = WidgetRenderer::new();
    let mut scene = Scene::new();
    widgets.draw_with_assets(
        &mut scene,
        &tree,
        viewport,
        &mut states,
        &theme,
        1.0,
        false,
        &assets,
        &context,
    )?;
    // The first pass schedules workers and paints placeholders. The second pass
    // consumes worker completions and records the finished images.
    std::thread::sleep(Duration::from_millis(250));
    scene = Scene::new();
    widgets.draw_with_assets(
        &mut scene,
        &tree,
        viewport,
        &mut states,
        &theme,
        1.0,
        true,
        &assets,
        &context,
    )?;

    let mut render_context = RenderContext::new();
    let device_id =
        pollster::block_on(render_context.device(None)).ok_or("no wgpu adapter found")?;
    let device = &render_context.devices[device_id].device;
    let queue = &render_context.devices[device_id].queue;
    let mut engine = Engine::new(device)?;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Ame UI managed asset preview"),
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
    let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    engine.render_to_texture(
        device,
        queue,
        &scene,
        &texture_view,
        viewport.width,
        viewport.height,
        theme.background,
    )?;
    let pixels = read_texture(device, queue, &texture, viewport.width, viewport.height)?;
    image::RgbaImage::from_raw(viewport.width, viewport.height, pixels)
        .ok_or("GPU readback returned the wrong number of pixels")?
        .save(&output)?;
    println!("{}", output.display());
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
        label: Some("Ame UI asset preview readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("asset preview copy"),
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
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
    let (sender, receiver) = std::sync::mpsc::channel();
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
