//! REQ-FILER-ROW completion pin — offscreen, pixel level.
//!
//! Uses the same headless Vello rig as the glass paints: a `Scene` is rendered
//! to an Rgba8Unorm texture and copied back to CPU pixels. We pin:
//! - selected vs unselected rows (>= 300 changed pixels, confined to the row);
//! - the subtle focus ring vs no focus (moves pixels, does not flood);
//! - glyph / name / subtitle ink against an otherwise empty row;
//! - the thumbnail slot vs the glyph tile (slot reserved, no invented image);
//! - metrics presets (distinct row heights, theme density mapping);
//! - hostile rectangles (true no-ops: no scene operations at all).
//!
//! The thumbnail *image* itself is owned by the engine's `AssetImage` pass.

use ame_ui::{
    testing::{SnapshotDiff, compare_snapshots},
    theme::{Theme, UiDensity},
    widgets::filer_row::{FilerRow, FilerRowMetrics, paint_filer_row},
};
use vello::{Scene, kurbo::Rect, peniko::Color};

const FRAME_W: u32 = 384;
const FRAME_H: u32 = 128;
/// Deliberately offset so "confined to row bounds" is a meaningful check.
const ROW: Rect = Rect::new(16.0, 20.0, 368.0, 64.0);

fn full_row() -> FilerRow {
    FilerRow::new("Project brief.pdf")
        .subtitle("Edited 3 minutes ago · Design")
        .kind_glyph('▤')
        .size_label("2.4 MB")
        .modified_label("Nov 23, 09:12")
}

/// One GPU rig reused by every frame so only the paint under test varies.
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

    fn render(&mut self, scene: &Scene) -> image::RgbaImage {
        use vello::wgpu;
        let device = &self.context.devices[self.device_id].device;
        let queue = &self.context.devices[self.device_id].queue;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("REQ-FILER-ROW frame"),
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
        readback(device, queue, &texture)
    }
}

/// Copy an Rgba8Unorm texture into CPU pixels, respecting wgpu row padding.
fn readback(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
) -> image::RgbaImage {
    use vello::wgpu;
    let row_bytes = FRAME_W * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-FILER-ROW readback"),
        size: u64::from(padded) * u64::from(FRAME_H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-FILER-ROW copy"),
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
        .expect("poll works");
    receiver
        .recv()
        .expect("map callback arrived")
        .expect("map works");
    let mapped = slice.get_mapped_range().expect("map range works");
    let mut pixels = Vec::with_capacity((FRAME_W * FRAME_H * 4) as usize);
    for y in 0..FRAME_H as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    image::RgbaImage::from_raw(FRAME_W, FRAME_H, pixels).expect("frame image builds")
}

fn render_row(
    rig: &mut Rig,
    rect: Rect,
    row: Option<&FilerRow>,
    theme: &Theme,
    metrics: &FilerRowMetrics,
) -> image::RgbaImage {
    let mut scene = Scene::new();
    if let Some(row) = row {
        paint_filer_row(&mut scene, rect, row, theme, metrics);
    }
    rig.render(&scene)
}

fn diff(a: &image::RgbaImage, b: &image::RgbaImage) -> SnapshotDiff {
    compare_snapshots(a, b, 8).expect("snapshot comparison succeeds")
}

/// Visible ink count in `[x0,y0,x1,y1)`.
fn ink(image: &image::RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> u64 {
    (y0..y1.min(image.height()))
        .flat_map(|y| (x0..x1.min(image.width())).map(move |x| image.get_pixel(x, y).0[3]))
        .filter(|alpha| *alpha >= 16)
        .count() as u64
}

/// Changed pixels inside a region, using the same 8-channel threshold as `diff`.
fn changed_in(a: &image::RgbaImage, b: &image::RgbaImage, box_: [u32; 4]) -> u64 {
    let [x0, y0, x1, y1] = box_;
    let mut count = 0u64;
    for y in y0..y1.min(a.height()).min(b.height()) {
        for x in x0..x1.min(a.width()).min(b.width()) {
            let (l, r) = (a.get_pixel(x, y).0, b.get_pixel(x, y).0);
            if (0..4).any(|c| l[c].abs_diff(r[c]) > 8) {
                count += 1;
            }
        }
    }
    count
}

/// PIN: selecting a row paints a visible pill (>= 300 changed pixels) and every
/// changed pixel stays within the declared row bounds.
#[test]
fn selected_row_differs_from_unselected_and_is_confined() {
    let mut rig = Rig::new();
    let (theme, metrics) = (Theme::light(), FilerRowMetrics::standard());
    let unselected = render_row(&mut rig, ROW, Some(&full_row()), &theme, &metrics);
    let selected = render_row(
        &mut rig,
        ROW,
        Some(&full_row().selected(true)),
        &theme,
        &metrics,
    );
    let d = diff(&unselected, &selected);
    assert!(
        d.changed_pixels >= 300,
        "selection must visibly change the row: changed={}",
        d.changed_pixels
    );
    let b = d.bounds.expect("selected pill paints pixels");
    assert!(
        b[0] >= 13 && b[1] >= 17 && b[0] + b[2] <= 371 && b[1] + b[3] <= 67,
        "selection escaped the row bounds: {b:?}"
    );
}

/// PIN: focus adds a thin outline, not a selection flood — it moves pixels but
/// touches only a small fraction of the row's area.
#[test]
fn focus_ring_changes_pixels_without_flooding() {
    let mut rig = Rig::new();
    let (theme, metrics) = (Theme::light(), FilerRowMetrics::standard());
    let plain = render_row(
        &mut rig,
        ROW,
        Some(&full_row().selected(true)),
        &theme,
        &metrics,
    );
    let focused = render_row(
        &mut rig,
        ROW,
        Some(&full_row().selected(true).focused(true)),
        &theme,
        &metrics,
    );
    let d = diff(&plain, &focused);
    let area = ((ROW.x1 - ROW.x0) * (ROW.y1 - ROW.y0)) as u64;
    assert!(
        d.changed_pixels >= 100,
        "focus ring must move pixels: {}",
        d.changed_pixels
    );
    assert!(
        d.changed_pixels < area / 2,
        "focus must be a ring, not a flood: {}",
        d.changed_pixels
    );
}

/// PIN: the kind glyph, name and subtitle produce real ink. Comparing against a
/// row whose strings are empty isolates text from the tile and divider.
#[test]
fn glyph_name_and_subtitle_ink_is_present() {
    let mut rig = Rig::new();
    let (theme, metrics) = (Theme::light(), FilerRowMetrics::standard());
    let inked = render_row(&mut rig, ROW, Some(&full_row()), &theme, &metrics);
    let empty = FilerRow::new("")
        .subtitle("")
        .kind_glyph(' ')
        .size_label("")
        .modified_label("");
    let blank = render_row(&mut rig, ROW, Some(&empty), &theme, &metrics);
    assert!(
        diff(&blank, &inked).changed_pixels >= 250,
        "labelled row must differ from empty"
    );
    assert!(
        ink(&inked, 60, 22, 300, 42) > 30,
        "primary name ink missing"
    );
    assert!(ink(&inked, 60, 42, 300, 60) > 30, "subtitle ink missing");
    let space = render_row(
        &mut rig,
        ROW,
        Some(&full_row().kind_glyph(' ')),
        &theme,
        &metrics,
    );
    assert!(
        changed_in(&inked, &space, [26, 24, 60, 60]) >= 20,
        "kind glyph must paint ink inside the accent tile"
    );
    let slot = render_row(
        &mut rig,
        ROW,
        Some(&full_row().has_thumbnail(true)),
        &theme,
        &metrics,
    );
    let tile_diff = diff(&inked, &slot);
    assert!(
        tile_diff.changed_pixels >= 100,
        "thumbnail slot must differ from glyph tile"
    );
    let b = tile_diff.bounds.expect("tile swap paints pixels");
    assert!(
        b[0] >= 20 && b[0] + b[2] <= 64,
        "slot must stay inside the tile: {b:?}"
    );
}

/// PIN: presets are distinct row heights and map from theme density.
#[test]
fn metrics_presets_differ_in_row_height() {
    let (compact, standard, comfortable) = (
        FilerRowMetrics::compact(),
        FilerRowMetrics::standard(),
        FilerRowMetrics::comfortable(),
    );
    assert!(compact.row_height < standard.row_height);
    assert!(standard.row_height < comfortable.row_height);
    let mut theme = Theme::light();
    theme.density = UiDensity::Compact;
    assert_eq!(FilerRowMetrics::for_theme(&theme), compact);
    theme.density = UiDensity::Comfortable;
    assert_eq!(FilerRowMetrics::for_theme(&theme), comfortable);
    theme.density = UiDensity::Standard;
    assert_eq!(FilerRowMetrics::for_theme(&theme), standard);
}

/// PIN: NaN / inf / zero-area rectangles are genuine no-ops — the frame must
/// match an untouched, empty scene exactly.
#[test]
fn hostile_rects_are_noops() {
    let mut rig = Rig::new();
    let (theme, metrics) = (Theme::light(), FilerRowMetrics::standard());
    let baseline = render_row(&mut rig, ROW, None, &theme, &metrics);
    let row = full_row();
    let hostile = [
        Rect::new(f64::NAN, 0.0, 100.0, 44.0),
        Rect::new(0.0, f64::NAN, 100.0, 44.0),
        Rect::new(0.0, 0.0, f64::INFINITY, 44.0),
        Rect::new(0.0, 0.0, 100.0, f64::NEG_INFINITY),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(4.0, 4.0, 8.0, 8.0),
    ];
    for rect in hostile {
        let mut scene = Scene::new();
        paint_filer_row(&mut scene, rect, &row, &theme, &metrics);
        let frame = rig.render(&scene);
        assert_eq!(
            diff(&baseline, &frame).changed_pixels,
            0,
            "hostile rect {rect:?} is a no-op"
        );
    }
}
