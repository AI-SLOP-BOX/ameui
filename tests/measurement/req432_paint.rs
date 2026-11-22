use ame_ui::core::engine::Engine;
use ame_ui::path_morph::{PathMorph, TrimWindow};
use ame_ui::testing::compare_snapshots;
use ame_ui::widgets::path_morph_paint::{MorphPaintStyle, paint_path_morph};
use vello::peniko::Color;

/// REQ-432 completion pin, raster side. The pure algorithm (`path_morph.rs`)
/// is already pinned for arc-length correspondence and trim math; this test
/// drives the same algorithm through the Vello paint adapter and compares
/// *offscreen pixels* at `progress = 0.0 / 0.5 / 1.0` and two `trim_end`
/// values. A paint path that ignores progress/trim produces identical frames
/// and trips the assertions below.
const WIDTH: u32 = 192;
const HEIGHT: u32 = 192;

/// Two-vertex source and three-vertex target: index-pair morphing cannot even
/// reproduce the midpoint, and the painted ink must grow continuously.
const FROM: &str = "M 0 0 L 24 0";
const TO: &str = "M 0 0 L 48 0 L 48 48";

fn style() -> MorphPaintStyle {
    MorphPaintStyle {
        origin: (16.0, 16.0),
        scale: 3.0,
        stroke_width: 6.0,
        color: Color::from_rgb8(255, 255, 255),
    }
}

/// One GPU rig reused by every frame so only scene contents vary. Each frame
/// is rendered into a fresh Rgba8Unorm storage texture and read back.
struct Rig {
    context: vello::util::RenderContext,
    device_id: usize,
    engine: Engine,
}

impl Rig {
    fn new() -> Self {
        let mut context = vello::util::RenderContext::new();
        let device_id = pollster::block_on(context.device(None)).expect("wgpu adapter available");
        let engine = Engine::new(&context.devices[device_id].device).expect("engine builds");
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
            label: Some("REQ-432 morph frame"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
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
                WIDTH,
                HEIGHT,
                Color::TRANSPARENT,
            )
            .expect("frame renders");
        readback(device, queue, &texture, WIDTH, HEIGHT).expect("frame reads back")
    }
}

/// Copy an Rgba8Unorm texture into CPU pixels, respecting wgpu's row padding.
fn readback(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<image::RgbaImage, String> {
    use vello::wgpu;
    let row_bytes = width * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-432 morph readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-432 morph copy"),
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
        .map_err(|error| format!("poll failed: {error}"))?;
    receiver
        .recv()
        .map_err(|error| format!("map callback missing: {error}"))?
        .map_err(|error| format!("map failed: {error}"))?;
    let mapped = slice
        .get_mapped_range()
        .map_err(|error| format!("map range failed: {error}"))?;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    image::RgbaImage::from_raw(width, height, pixels).ok_or_else(|| "bad image size".to_owned())
}

/// White stroke over a transparent (or black) background. This predicate is
/// robust to either base color and to premultiplied antialiasing edges.
fn ink(pixel: &image::Rgba<u8>) -> bool {
    let [r, g, b, a] = pixel.0;
    a >= 32 && u32::from(r) + u32::from(g) + u32::from(b) > 120
}

fn ink_count(image: &image::RgbaImage) -> u64 {
    image.pixels().filter(|pixel| ink(pixel)).count() as u64
}

fn ink_centroid(image: &image::RgbaImage) -> (f64, f64) {
    let (mut sum_x, mut sum_y, mut weight) = (0.0, 0.0, 0.0);
    for y in 0..image.height() {
        for x in 0..image.width() {
            if ink(image.get_pixel(x, y)) {
                sum_x += f64::from(x);
                sum_y += f64::from(y);
                weight += 1.0;
            }
        }
    }
    if weight == 0.0 {
        (0.0, 0.0)
    } else {
        (sum_x / weight, sum_y / weight)
    }
}

/// Fraction of `small`'s ink pixels also present (within `radius` pixels) in
/// `large`. A `trim_end` window is an arc-length prefix of a larger one, so
/// the shorter stroke must be contained in the longer stroke.
fn contained_fraction(small: &image::RgbaImage, large: &image::RgbaImage, radius: i64) -> f64 {
    let radius = radius as i32;
    let mut contained = 0u64;
    let mut total = 0u64;
    for y in 0..small.height() {
        for x in 0..small.width() {
            if !ink(small.get_pixel(x, y)) {
                continue;
            }
            total += 1;
            let xi = i32::try_from(x).unwrap();
            let yi = i32::try_from(y).unwrap();
            let mut found = false;
            'search: for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let sx = xi + dx;
                    let sy = yi + dy;
                    if sx < 0 || sy < 0 || sx >= large.width() as i32 || sy >= large.height() as i32
                    {
                        continue;
                    }
                    if ink(large.get_pixel(sx as u32, sy as u32)) {
                        found = true;
                        break 'search;
                    }
                }
            }
            if found {
                contained += 1;
            }
        }
    }
    contained as f64 / total.max(1) as f64
}

fn frame(rig: &mut Rig, progress: f32, trim: Option<TrimWindow>) -> image::RgbaImage {
    let morph = PathMorph::new(FROM, TO, progress).expect("paths parse");
    let mut scene = vello::Scene::new();
    paint_path_morph(&mut scene, &morph, trim.as_ref(), &style());
    rig.render(&scene)
}

/// PIN (REQ-432): headless pixels change continuously with `progress`.
/// Midpoint ink must differ from both endpoints, ink mass and its centroid
/// must move monotonically, and the earlier stroke stays a prefix of the
/// later one. A progress-ignoring paint path makes all three frames equal.
#[test]
fn req432_progress_pixels_change_continuously() {
    let mut rig = Rig::new();
    let p0 = frame(&mut rig, 0.0, None);
    let p05 = frame(&mut rig, 0.5, None);
    let p1 = frame(&mut rig, 1.0, None);

    let d_early = compare_snapshots(&p0, &p05, 8).expect("early diff stats");
    let d_late = compare_snapshots(&p05, &p1, 8).expect("late diff stats");
    let d_ends = compare_snapshots(&p0, &p1, 8).expect("endpoint diff stats");
    assert!(
        d_early.changed_pixels >= 100,
        "progress 0.0 -> 0.5 must repaint pixels: changed={} total={}",
        d_early.changed_pixels,
        d_early.total_pixels
    );
    assert!(
        d_late.changed_pixels >= 100,
        "progress 0.5 -> 1.0 must repaint pixels: changed={} total={}",
        d_late.changed_pixels,
        d_late.total_pixels
    );
    assert!(
        d_ends.changed_pixels >= 200,
        "progress endpoints must differ: changed={} total={}",
        d_ends.changed_pixels,
        d_ends.total_pixels
    );

    let (n0, n05, n1) = (ink_count(&p0), ink_count(&p05), ink_count(&p1));
    assert!(
        n0 > 0 && n0 < n05 && n05 < n1,
        "ink area must grow with progress: {n0} / {n05} / {n1}"
    );

    let (c0, c05, c1) = (ink_centroid(&p0), ink_centroid(&p05), ink_centroid(&p1));
    assert!(
        c0.0 < c05.0 && c05.0 < c1.0,
        "ink centroid x must move monotonically: {c0:?} / {c05:?} / {c1:?}"
    );
    assert!(
        c0.1 <= c05.1 && c05.1 < c1.1,
        "ink centroid y must advance with the morph target: {c0:?} / {c05:?} / {c1:?}"
    );

    // The early stroke is a literal prefix of the midpoint stroke; a
    // discontinuous (snap-to-endpoint) paint path would break this.
    assert!(
        contained_fraction(&p0, &p05, 2) >= 0.95,
        "progress 0.0 ink should be contained in progress 0.5 ink"
    );
}

/// PIN (REQ-432): headless pixels change continuously with `trim_end`.
/// Two windows ending at 0.3 and 0.7 of the arc length must produce a
/// strictly longer, prefix-contained stroke with a large changed-pixel set.
/// A trim-ignoring paint path makes both frames identical.
#[test]
fn req432_trim_end_pixels_change_continuously() {
    let mut rig = Rig::new();
    let short = frame(&mut rig, 1.0, Some(TrimWindow::new(0.0, 0.3, 0.0)));
    let long = frame(&mut rig, 1.0, Some(TrimWindow::new(0.0, 0.7, 0.0)));

    let diff = compare_snapshots(&short, &long, 8).expect("trim diff stats");
    assert!(
        diff.changed_pixels >= 100,
        "trim_end 0.3 -> 0.7 must repaint pixels: changed={} total={}",
        diff.changed_pixels,
        diff.total_pixels
    );

    let (n_short, n_long) = (ink_count(&short), ink_count(&long));
    assert!(
        n_short > 0 && n_short < n_long,
        "trimmed ink area must grow with trim_end: {n_short} / {n_long}"
    );

    assert!(
        contained_fraction(&short, &long, 2) >= 0.95,
        "trim_end 0.3 ink must be a prefix-contained subset of trim_end 0.7 ink"
    );
}
