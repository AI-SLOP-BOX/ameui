//! REQ-364 completion pin — real glass paint, offscreen pixel level.
//!
//! A recorded RGBA8 backdrop is pushed through `widgets::glass_paint` and drawn
//! into Vello `Scene`s as an `ImageBrush`. The headless rig renders those scenes
//! offscreen and compares:
//! - refracted glass vs the *same* blurred backdrop with no refraction (the
//!   required "differs from a plain blurred backdrop" control);
//! - glass vs glass with a different thickness / dispersion (the pin that only
//!   `liquid_glass::compose` can make move);
//! - glass with and without the alpha-mask rim fade;
//! - malformed specs / bounds, which must be a true no-op.
//!
//! True GPU capture of the live frame behind a real widget remains out of
//! scope; the backdrop here is a recorded CPU buffer.

use ame_ui::{
    alpha_mask::edge,
    testing::compare_snapshots,
    widgets::glass_paint::{GlassPaint, paint_glass, paint_plain_blur},
};
use vello::{kurbo::Rect, peniko::Color};

const FRAME_W: u32 = 192;
const FRAME_H: u32 = 192;
const BACKDROP: u32 = 96;

/// Glass panel inside the 192x192 frame; deliberately offset so the pin can
/// also confirm that paint is confined to the declared bounds.
const GLASS: Rect = Rect::new(24.0, 20.0, 168.0, 164.0);

/// A high-frequency recording: 4px vertical stripes plus a vertical gradient.
/// A plain box blur smooths it; refraction displaces it, so the two controls
/// cannot coincide unless the glass math is actually sampled.
fn recorded_backdrop() -> Vec<u8> {
    let mut px = vec![0u8; (BACKDROP * BACKDROP * 4) as usize];
    for y in 0..BACKDROP {
        for x in 0..BACKDROP {
            let idx = ((y * BACKDROP + x) * 4) as usize;
            px[idx] = if (x / 4) % 2 == 0 { 230 } else { 40 };
            px[idx + 1] = (255 * y / BACKDROP) as u8;
            px[idx + 2] = if (x + y) % 3 == 0 { 240 } else { 70 };
            px[idx + 3] = 255;
        }
    }
    px
}

fn spec() -> GlassPaint {
    GlassPaint::new(recorded_backdrop(), BACKDROP, BACKDROP)
}

/// What to paint into a frame: empty baseline, refracted glass, or the control.
enum Frame<'a> {
    Empty,
    Glass(&'a GlassPaint),
    PlainBlur(&'a GlassPaint),
}

/// One GPU rig reused by every frame so only the paint varies.
struct Rig {
    context: vello::util::RenderContext,
    device_id: usize,
    engine: ame_ui::core::engine::Engine,
}

impl Rig {
    fn new() -> Self {
        let mut context = vello::util::RenderContext::new();
        let device_id = pollster::block_on(context.device(None)).expect("wgpu adapter available");
        let engine = ame_ui::core::engine::Engine::new(&context.devices[device_id].device)
            .expect("engine builds");
        Self {
            context,
            device_id,
            engine,
        }
    }

    fn render(&mut self, scene: &vello::Scene) -> image::RgbaImage {
        use vello::wgpu;
        let device = &self.context.devices[self.device_id].device;
        let queue = &self.context.devices[self.device_id].queue;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("REQ-364 glass paint frame"),
            size: wgpu::Extent3d {
                width: FRAME_W,
                height: FRAME_H,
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
        self.engine
            .render_to_texture(
                device,
                queue,
                scene,
                &view,
                FRAME_W,
                FRAME_H,
                Color::TRANSPARENT,
            )
            .expect("frame renders");
        readback(device, queue, &texture).expect("frame reads back")
    }
}

/// Copy an Rgba8Unorm texture into CPU pixels, respecting wgpu's row padding.
fn readback(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
) -> Result<image::RgbaImage, String> {
    use vello::wgpu;
    let row_bytes = FRAME_W * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-364 glass paint readback"),
        size: u64::from(padded) * u64::from(FRAME_H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-364 glass paint copy"),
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
                rows_per_image: Some(FRAME_H),
            },
        },
        wgpu::Extent3d {
            width: FRAME_W,
            height: FRAME_H,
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
        .map_err(|error| format!("poll failed: {error}"))?;
    receiver
        .recv()
        .map_err(|error| format!("map callback missing: {error}"))?
        .map_err(|error| format!("map failed: {error}"))?;
    let mapped = slice
        .get_mapped_range()
        .map_err(|error| format!("map range failed: {error}"))?;
    let mut pixels = Vec::with_capacity((FRAME_W * FRAME_H * 4) as usize);
    for y in 0..FRAME_H as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    image::RgbaImage::from_raw(FRAME_W, FRAME_H, pixels).ok_or_else(|| "bad image size".to_owned())
}

fn frame(rig: &mut Rig, which: Frame<'_>) -> image::RgbaImage {
    let mut scene = vello::Scene::new();
    match which {
        Frame::Empty => {}
        Frame::Glass(spec) => paint_glass(&mut scene, spec, GLASS),
        Frame::PlainBlur(spec) => paint_plain_blur(&mut scene, spec, GLASS),
    }
    rig.render(&scene)
}

fn diff(a: &image::RgbaImage, b: &image::RgbaImage) -> ame_ui::testing::SnapshotDiff {
    compare_snapshots(a, b, 8).expect("snapshot comparison succeeds")
}

/// Changed pixels must lie inside the declared glass bounds (small AA margin).
fn assert_confined_to_glass(d: &ame_ui::testing::SnapshotDiff) {
    let b = d.bounds.expect("glass paints visible pixels");
    assert!(
        b[0] >= 22 && b[1] >= 18 && b[0] + b[2] <= 170 && b[1] + b[3] <= 166,
        "glass paint escaped the declared bounds: {b:?}"
    );
}

/// PIN (REQ-364): refracting the recorded backdrop through the glass SDF paints
/// pixels that differ from the plain blurred backdrop control. A paint path
/// that ignored `liquid_glass::compose` (or drew nothing) makes the two frames
/// identical and trips this assertion.
#[test]
fn glass_differs_from_plain_blurred_backdrop() {
    let spec = spec();
    let mut rig = Rig::new();
    let plain = frame(&mut rig, Frame::PlainBlur(&spec));
    let glass = frame(&mut rig, Frame::Glass(&spec));
    let d = diff(&plain, &glass);
    assert!(
        d.changed_pixels >= 2000,
        "refracted glass must differ from a plain blurred backdrop: changed={} total={}",
        d.changed_pixels,
        d.total_pixels
    );
    assert_confined_to_glass(&d);
}

/// PIN (REQ-364): thickness and dispersion drive real pixels. Zeroing the
/// refraction displacement and separately zeroing chromatic split each rewrite
/// the glass frame, so a constant or bezel-only paint cannot pass.
#[test]
fn refraction_and_dispersion_params_move_offscreen_pixels() {
    let base = spec();
    let mut rigid = base.clone();
    rigid.params.thickness = 0.0;
    rigid.params.dispersion = 0.0;
    let mut achromatic = base.clone();
    achromatic.params.dispersion = 0.0;

    let mut rig = Rig::new();
    let glass = frame(&mut rig, Frame::Glass(&base));
    let no_refraction = frame(&mut rig, Frame::Glass(&rigid));
    let no_split = frame(&mut rig, Frame::Glass(&achromatic));
    let d1 = diff(&glass, &no_refraction);
    let d2 = diff(&glass, &no_split);
    assert!(
        d1.changed_pixels >= 500,
        "thickness must move refracted pixels: changed={}",
        d1.changed_pixels
    );
    assert!(
        d2.changed_pixels >= 200,
        "dispersion must move chromatic pixels: changed={}",
        d2.changed_pixels
    );
}

/// PIN (REQ-364): the alpha-mask helpers soften the panel rim in the painted
/// frame as well as in the recorded buffer.
#[test]
fn edge_fade_softens_the_painted_rim() {
    let crisp = spec();
    let mut faded = crisp.clone();
    faded.fade = 14.0;
    faded.fade_edges = edge::ALL;

    let mut rig = Rig::new();
    let a = frame(&mut rig, Frame::Glass(&crisp));
    let b = frame(&mut rig, Frame::Glass(&faded));
    let d = diff(&a, &b);
    assert!(
        d.changed_pixels >= 100,
        "edge fade must change rim pixels: changed={}",
        d.changed_pixels
    );
    assert_confined_to_glass(&d);
}

/// PIN (REQ-364): a malformed recording and zero-size bounds are genuine
/// no-ops — no scene operations, so both frames match the empty baseline.
#[test]
fn invalid_spec_and_bounds_are_noops() {
    let empty = GlassPaint::new(Vec::new(), 0, 0);
    let mut rig = Rig::new();
    let baseline = frame(&mut rig, Frame::Empty);
    let no_backdrop = frame(&mut rig, Frame::Glass(&empty));
    assert_eq!(diff(&baseline, &no_backdrop).changed_pixels, 0);

    let spec = spec();
    let mut scene = vello::Scene::new();
    paint_glass(&mut scene, &spec, Rect::new(0.0, 0.0, 0.0, 0.0));
    paint_plain_blur(&mut scene, &spec, Rect::new(0.0, 0.0, 0.0, 0.0));
    let zero_bounds = rig.render(&scene);
    assert_eq!(diff(&baseline, &zero_bounds).changed_pixels, 0);
}
