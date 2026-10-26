//! Render contain, cover, and fill examples through Vello without opening a window.

use std::{error::Error, io::Cursor, path::PathBuf, sync::mpsc};

use ame_ui::{
    app::{StateContext, Viewport},
    core::engine::Engine,
    theme::Theme,
    view::{ImageFit, ImageWithFit, View},
    widgets::WidgetRenderer,
};
use base64::Engine as _;
use vello::{Scene, util::RenderContext, wgpu};

fn main() -> Result<(), Box<dyn Error>> {
    let output = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/ame-ui-image-fits.png"));
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let source = sample_image_uri()?;
    let tree = View::VStack(vec![
        View::Title("Image fitting".to_owned()),
        View::Caption("One source, three reusable layout behaviors".to_owned()),
        View::HStack(vec![
            fit_card("Contain", ImageFit::Contain, &source),
            fit_card("Cover", ImageFit::Cover, &source),
            fit_card("Fill", ImageFit::Fill, &source),
        ]),
    ])
    .build()?
    .tree;

    let viewport = Viewport {
        width: 760,
        height: 330,
    };
    let theme = Theme::light();
    let state = StateContext::default();
    let mut widget_states = state.view_state_store();
    let mut widgets = WidgetRenderer::new();
    let mut scene = Scene::new();
    widgets.draw(&mut scene, &tree, viewport, &mut widget_states, &theme, 1.0)?;

    let mut context = RenderContext::new();
    let device_id = pollster::block_on(context.device(None)).ok_or("no wgpu adapter found")?;
    let handle = &context.devices[device_id];
    let device = &handle.device;
    let queue = &handle.queue;
    let mut engine = Engine::new(device)?;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Ame UI image fit preview"),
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
    let image = image::RgbaImage::from_raw(viewport.width, viewport.height, pixels)
        .ok_or("GPU readback returned the wrong number of pixels")?;
    image.save(&output)?;
    println!("{}", output.display());
    Ok(())
}

fn fit_card(label: &str, fit: ImageFit, source: &str) -> View {
    View::Card(vec![
        View::Caption(label.to_owned()),
        ImageWithFit(source, 190, 142, fit),
    ])
}

fn sample_image_uri() -> Result<String, Box<dyn Error>> {
    let source = image::RgbaImage::from_fn(480, 240, |x, y| {
        let band = x / 80;
        let color = match band {
            0 => [42, 90, 100],
            1 => [66, 135, 130],
            2 => [220, 145, 88],
            3 => [177, 91, 83],
            4 => [100, 103, 154],
            _ => [52, 73, 103],
        };
        let center_x = i64::from(x) - 240;
        let center_y = i64::from(y) - 120;
        let ring = center_x * center_x + center_y * center_y;
        if (2_100..=3_900).contains(&ring) {
            image::Rgba([244, 222, 172, 255])
        } else {
            image::Rgba([color[0], color[1], color[2], 255])
        }
    });
    let mut encoded = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(source).write_to(&mut encoded, image::ImageFormat::Png)?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(encoded.into_inner())
    ))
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
        label: Some("Ame UI image fit readback"),
        size: u64::from(padded_row_bytes) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Ame UI image fit copy"),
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
