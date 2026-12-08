use super::*;
use vello::wgpu::*;

#[test]
fn composite_gpu_texture_selects_direct_sdr_scales_scissor_and_rejects_degenerate_bounds() {
    let mut context = vello::util::RenderContext::new();
    let Some(device_id) = pollster::block_on(context.device(None)) else {
        eprintln!("no wgpu adapter; CanvasContext::composite_gpu_texture GPU pin skipped");
        return;
    };
    let device = &context.devices[device_id].device;
    let queue = &context.devices[device_id].queue;
    let mut engine = crate::core::engine::Engine::new(device).expect("engine");
    let theme = crate::theme::Theme::default();
    let mut canvas = CanvasContext::new(device, queue, &mut engine, &theme, &[]);

    let bad_tex = canvas.create_render_target(16, 16, Some("bad"), TextureUsages::empty());
    let bad_bounds = CanvasBounds {
        x: 0.0, y: 0.0, width: 0.0, height: 16.0,
        clip_x: 0.0, clip_y: 0.0, clip_width: 16.0, clip_height: 16.0, scale_factor: 1.0,
    };
    assert!(canvas.composite_gpu_texture(&bad_tex, bad_bounds).is_err());

    let (w, h) = (64u32, 64u32);
    let sdr_tex = canvas.create_render_target(w, h, Some("sdr"), TextureUsages::COPY_DST);
    let sdr_pixels = vec![180u8, 90, 45, 255].repeat((w * h) as usize);
    queue.write_texture(
        sdr_tex.as_image_copy(),
        &sdr_pixels,
        TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    let bounds = CanvasBounds {
        x: 0.0, y: 0.0, width: 32.0, height: 32.0,
        clip_x: 8.0, clip_y: 8.0, clip_width: 16.0, clip_height: 16.0,
        scale_factor: 2.0,
    };
    canvas.composite_gpu_texture(&sdr_tex, bounds).expect("valid SDR composite");

    let dst = device.create_texture(&TextureDescriptor {
        label: Some("canvas composite target"),
        size: Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1, sample_count: 1, dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    });
    let dst_view = dst.create_view(&TextureViewDescriptor::default());
    engine
        .render_to_texture(device, queue, &vello::Scene::new(), &dst_view, w, h, vello::peniko::Color::BLACK)
        .expect("render_to_texture");

    let readback = device.create_buffer(&BufferDescriptor {
        label: Some("canvas composite readback"),
        size: (w * h * 4) as u64,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        dst.as_image_copy(),
        TexelCopyBufferInfo {
            buffer: &readback,
            layout: TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
        },
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit(Some(encoder.finish()));

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(MapMode::Read, move |res| { let _ = tx.send(res); });
    let _ = device.poll(PollType::wait_indefinitely());
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range().unwrap();
    let pixel = |x: u32, y: u32| -> [u8; 4] {
        let idx = ((y * w + x) * 4) as usize;
        [data[idx], data[idx + 1], data[idx + 2], data[idx + 3]]
    };
    assert_eq!(pixel(24, 24), [180, 90, 45, 255], "scaled scissor [16..48] must show direct SDR pixel");
    assert_eq!(pixel(4, 4), [0, 0, 0, 255], "outside scaled scissor must stay black");
}
