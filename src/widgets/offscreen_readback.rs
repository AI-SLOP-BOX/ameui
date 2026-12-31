/// Renders `scene` (physical pixels, pre-scaled by the caller) into an
/// offscreen Rgba8 target and returns the pixels straight out (#124).
pub fn render_scene_offscreen(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    engine: &mut crate::core::engine::Engine,
    scene: &vello::Scene,
    width: u32,
    height: u32,
    background: vello::peniko::Color,
) -> Result<image::RgbaImage, String> {
    if width == 0 || height == 0 {
        return Err("offscreen render dimensions must be non-zero".to_owned());
    }
    let limits = device.limits();
    if width > limits.max_texture_dimension_2d || height > limits.max_texture_dimension_2d {
        return Err(format!(
            "offscreen render dimensions {width}x{height} exceed the device limit {}",
            limits.max_texture_dimension_2d
        ));
    }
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
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING
            | vello::wgpu::TextureUsages::COPY_SRC
            | vello::wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
    engine
        .render_to_texture(device, queue, scene, &view, width, height, background)
        .map_err(|error| format!("capture render failed: {error}"))?;
    image::RgbaImage::from_raw(
        width,
        height,
        read_snapshot_texture_to_vec(device, queue, &texture, width, height)?,
    )
    .ok_or_else(|| "readback pixel shape mismatch".to_owned())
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
    let row_bytes = width
        .checked_mul(4)
        .ok_or_else(|| "offscreen readback row byte size overflow".to_owned())?;
    let padded = row_bytes
        .div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        .checked_mul(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        .ok_or_else(|| "offscreen readback aligned row size overflow".to_owned())?;
    let total_bytes = (row_bytes as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "offscreen readback byte size overflow".to_owned())?;
    let buffer_size = u64::from(padded)
        .checked_mul(u64::from(height))
        .ok_or_else(|| "offscreen readback buffer size overflow".to_owned())?;
    if buffer_size > device.limits().max_buffer_size {
        return Err(format!(
            "offscreen readback buffer of {buffer_size} bytes exceeds the device limit {}",
            device.limits().max_buffer_size
        ));
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ame-ui backdrop blur readback"),
        size: buffer_size,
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
    let expected_mapped = (padded as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "offscreen readback mapped size overflow".to_owned())?;
    if data.len() < expected_mapped {
        return Err(format!(
            "offscreen readback mapped {} bytes, expected at least {expected_mapped}",
            data.len()
        ));
    }
    let mut out = Vec::with_capacity(total_bytes);
    for row in 0..height as usize {
        let start = row * padded as usize;
        let src = &data[start..start + row_bytes as usize];
        out.extend_from_slice(src);
    }
    drop(data);
    buffer.unmap();
    Ok(out)
}

/// Saves tightly-packed RGBA8 pixels to a PNG file without requiring the caller
/// to depend on `image` directly (#124).
pub fn save_png_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    path: impl AsRef<std::path::Path>,
) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("PNG dimensions must be non-zero".to_owned());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "PNG byte size overflow".to_owned())?;
    if rgba.len() != expected {
        return Err(format!(
            "RGBA buffer length {} does not match {width}x{height}x4 ({expected})",
            rgba.len()
        ));
    }
    let img = image::RgbaImage::from_raw(width, height, rgba.to_vec())
        .ok_or_else(|| "RGBA buffer shape mismatch".to_owned())?;
    img.save(path).map_err(|error| error.to_string())
}

/// Renders a canvas drawing closure offscreen at `width x height` logical pixels
/// scaled by `scale_factor` and returns the resulting RGBA8 image (#124).
pub fn render_canvas_offscreen<F>(
    width: u32,
    height: u32,
    scale_factor: f32,
    background: vello::peniko::Color,
    theme: &crate::theme::Theme,
    fonts: &[&[u8]],
    draw: F,
) -> Result<image::RgbaImage, String>
where
    F: FnOnce(&mut vello::Scene, crate::app::CanvasBounds, &mut crate::app::CanvasContext<'_>),
{
    if width == 0 || height == 0 {
        return Err("offscreen canvas dimensions must be non-zero".to_owned());
    }
    if !scale_factor.is_finite() || scale_factor <= 0.0 {
        return Err("offscreen canvas scale_factor must be finite and positive".to_owned());
    }
    let mut context = vello::util::RenderContext::new();
    let device_id = pollster::block_on(context.device(None))
        .ok_or_else(|| "no wgpu adapter found for offscreen canvas render".to_owned())?;
    let device = &context.devices[device_id].device;
    let queue = &context.devices[device_id].queue;
    let mut engine = crate::core::engine::Engine::new(device).map_err(|error| error.to_string())?;
    let mut canvas_ctx = crate::app::CanvasContext::new(device, queue, &mut engine, theme, fonts);
    let bounds = crate::app::CanvasBounds {
        x: 0.0,
        y: 0.0,
        width: width as f32,
        height: height as f32,
        clip_x: 0.0,
        clip_y: 0.0,
        clip_width: width as f32,
        clip_height: height as f32,
        scale_factor,
    };
    let mut inner_scene = vello::Scene::new();
    draw(&mut inner_scene, bounds, &mut canvas_ctx);
    let mut scaled_scene = vello::Scene::new();
    scaled_scene.append(
        &inner_scene,
        Some(vello::kurbo::Affine::scale(f64::from(scale_factor))),
    );
    let phys_w_f = f64::from(width) * f64::from(scale_factor);
    let phys_h_f = f64::from(height) * f64::from(scale_factor);
    if phys_w_f > f64::from(u32::MAX) || phys_h_f > f64::from(u32::MAX) {
        return Err("offscreen canvas physical dimensions overflow u32".to_owned());
    }
    let phys_w = phys_w_f.round().max(1.0) as u32;
    let phys_h = phys_h_f.round().max(1.0) as u32;
    render_scene_offscreen(
        device,
        queue,
        &mut engine,
        &scaled_scene,
        phys_w,
        phys_h,
        background,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_png_rgba_validates_inputs_and_writes_png() {
        let dir = std::env::temp_dir().join(format!("ameui_offscreen_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("test.png");
        assert!(save_png_rgba(0, 2, &[], &out).is_err());
        assert!(save_png_rgba(2, 2, &[0u8; 4], &out).is_err());
        let pixels = [255u8, 0, 0, 255].repeat(4);
        save_png_rgba(2, 2, &pixels, &out).expect("writes 2x2 PNG");
        assert!(out.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_scene_offscreen_rejects_dimensions_over_the_device_limit() {
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            return;
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let mut engine = crate::core::engine::Engine::new(device).expect("engine builds");
        let limit = device.limits().max_texture_dimension_2d;
        let too_wide = limit.saturating_add(1);
        let result = render_scene_offscreen(
            device,
            queue,
            &mut engine,
            &vello::Scene::new(),
            too_wide,
            1,
            vello::peniko::Color::BLACK,
        );
        assert!(
            result.is_err(),
            "oversized capture must return Err, not panic"
        );
    }

    #[test]
    fn offscreen_capture_accepts_queued_hdr_overlay_layers() {
        let mut context = vello::util::RenderContext::new();
        let Some(device_id) = pollster::block_on(context.device(None)) else {
            return;
        };
        let device = &context.devices[device_id].device;
        let queue = &context.devices[device_id].queue;
        let mut engine = crate::core::engine::Engine::new(device).expect("engine builds");
        let source = device.create_texture(&vello::wgpu::TextureDescriptor {
            label: Some("capture overlay source"),
            size: vello::wgpu::Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: vello::wgpu::TextureDimension::D2,
            format: vello::wgpu::TextureFormat::Rgba16Float,
            usage: vello::wgpu::TextureUsages::TEXTURE_BINDING
                | vello::wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        engine.queue_hdr_layer(crate::core::hdr_overlay::HdrOverlayLayer {
            texture: source,
            rect: [0.0, 0.0, 16.0, 16.0],
            direct_sdr: false,
            scissor: None,
        });
        render_scene_offscreen(
            device,
            queue,
            &mut engine,
            &vello::Scene::new(),
            16,
            16,
            vello::peniko::Color::BLACK,
        )
        .expect("capture target must accept the HDR overlay pass");
    }

    #[test]
    fn render_canvas_offscreen_renders_scaled_image_when_adapter_present() {
        let theme = crate::theme::Theme::default();
        assert!(
            render_canvas_offscreen(
                0,
                10,
                1.0,
                vello::peniko::Color::BLACK,
                &theme,
                &[],
                |_, _, _| {}
            )
            .is_err()
        );
        assert!(
            render_canvas_offscreen(
                10,
                10,
                0.0,
                vello::peniko::Color::BLACK,
                &theme,
                &[],
                |_, _, _| {}
            )
            .is_err()
        );
        match render_canvas_offscreen(
            16,
            16,
            2.0,
            vello::peniko::Color::from_rgba8(10, 20, 30, 255),
            &theme,
            &[],
            |scene, bounds, _| {
                use vello::kurbo::Rect;
                use vello::peniko::Color;
                scene.fill(
                    vello::peniko::Fill::NonZero,
                    vello::kurbo::Affine::IDENTITY,
                    Color::from_rgba8(200, 100, 50, 255),
                    None,
                    &Rect::new(0.0, 0.0, f64::from(bounds.width), f64::from(bounds.height)),
                );
            },
        ) {
            Ok(img) => {
                assert_eq!(img.dimensions(), (32, 32));
                assert_eq!(img.get_pixel(16, 16).0, [200, 100, 50, 255]);
            }
            Err(err) if err.contains("no wgpu adapter") => {}
            Err(err) => panic!("unexpected render_canvas_offscreen error: {err}"),
        }
    }
}
