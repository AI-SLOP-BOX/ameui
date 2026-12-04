/// Renders `scene` (physical pixels, pre-scaled by the caller) into an
/// offscreen Rgba8 target and returns the pixels straight out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_scene_offscreen(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    engine: &mut crate::core::engine::Engine,
    scene: &vello::Scene,
    width: u32,
    height: u32,
    background: vello::peniko::Color,
) -> Result<image::RgbaImage, String> {
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("ame-ui backdrop blur capture"),
        size: vello::wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING | vello::wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
    engine
        .render_to_texture(device, queue, scene, &view, width, height, background)
        .map_err(|error| format!("capture render failed: {error}"))?;
    Ok(image::RgbaImage::from_raw(
        width,
        height,
        read_snapshot_texture_to_vec(device, queue, &texture, width, height)?,
    )
    .ok_or_else(|| "readback pixel shape mismatch".to_owned())?)
}

/// Copies a texture into a CPU-accessible buffer and returns tightly packed RGBA bytes.
fn read_snapshot_texture_to_vec(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    use vello::wgpu::{self};
    let row_bytes = width * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ame-ui backdrop blur readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("ame-ui backdrop blur copy"),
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
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| format!("capture poll failed: {error}"))?;
    receiver
        .recv()
        .map_err(|error| format!("capture message failed: {error}"))?
        .map_err(|error| format!("capture map failed: {error}"))?;
    let data = slice
        .get_mapped_range()
        .map_err(|error| format!("capture map failed: {error}"))?;
    let mut out = Vec::with_capacity(row_bytes as usize * height as usize);
    for row in 0..height as usize {
        let start = row * padded as usize;
        let src = &data[start..start + row_bytes as usize];
        out.extend_from_slice(src);
    }
    drop(data);
    buffer.unmap();
    Ok(out)
}
