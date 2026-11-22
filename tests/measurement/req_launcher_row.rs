//! Offscreen completion pin for the Raycast-style launcher result row.
//!
//! The two frames differ in exactly one way: `LauncherRow::selected`. Same
//! descriptor, rect, theme, background and GPU rig. The pill must put real
//! pixels on the frame and the change must be confined to the pill; the icon
//! tile, text tiers, category chip and right-aligned shortcut must all paint
//! ink in *both* frames. A second half pins the pure geometry, density presets
//! and finite-safety of the same production helpers.

use ame_ui::core::engine::Engine;
use ame_ui::testing::compare_snapshots;
use ame_ui::theme::Theme;
use ame_ui::widgets::launcher_row::{
    LauncherRow, LauncherRowMetrics, launcher_row_layout, paint_launcher_row,
};
use vello::kurbo::Rect;
use vello::peniko::Color;

const WIDTH: u32 = 400;
const HEIGHT: u32 = 80;
const ROW: (f64, f64, f64, f64) = (8.0, 8.0, 392.0, 72.0);
const BACKGROUND_RGB: [u8; 3] = [18, 18, 22];
const BACKGROUND: Color = Color::from_rgba8(18, 18, 22, 255);

/// One GPU rig reused by every frame so only scene contents vary.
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
            label: Some("launcher row frame"),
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
            .render_to_texture(device, queue, scene, &view, WIDTH, HEIGHT, BACKGROUND)
            .expect("launcher row frame renders");
        readback(device, queue, &texture).expect("launcher row frame reads back")
    }
}

fn readback(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
) -> Result<image::RgbaImage, String> {
    use vello::wgpu;
    let row_bytes = WIDTH * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("launcher row readback"),
        size: u64::from(padded) * u64::from(HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("launcher row copy"),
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
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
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
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for y in 0..HEIGHT as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    image::RgbaImage::from_raw(WIDTH, HEIGHT, pixels).ok_or_else(|| "bad image size".to_owned())
}

fn row(selected: bool) -> LauncherRow {
    LauncherRow::new("S", "Open Settings", "Preferences and configuration", "System", "Cmd+,")
        .selected(selected)
}

fn frame(rig: &mut Rig, selected: bool) -> image::RgbaImage {
    let theme = Theme::dark();
    let mut scene = vello::Scene::new();
    paint_launcher_row(
        &mut scene,
        Rect::new(ROW.0, ROW.1, ROW.2, ROW.3),
        &row(selected),
        &theme,
    );
    rig.render(&scene)
}

fn ink_in(image: &image::RgbaImage, rect: vello::kurbo::Rect) -> u64 {
    let x0 = rect.x0.round().max(0.0) as u32;
    let y0 = rect.y0.round().max(0.0) as u32;
    let x1 = (rect.x1.round() as u32).min(image.width());
    let y1 = (rect.y1.round() as u32).min(image.height());
    let mut ink = 0;
    for y in y0..y1 {
        for x in x0..x1 {
            let pixel = image.get_pixel(x, y).0;
            let delta = (0..3)
                .map(|channel| pixel[channel].abs_diff(BACKGROUND_RGB[channel]))
                .max()
                .unwrap_or(0);
            if delta > 24 {
                ink += 1;
            }
        }
    }
    ink
}

/// PIN: the selected state paints a visible squircle pill, and only that state
/// changes between frames. Every static tier still paints its own ink.
#[test]
fn req_launcher_row_selected_pill_is_visible() {
    let mut rig = Rig::new();
    let unselected = frame(&mut rig, false);
    let selected = frame(&mut rig, true);

    let diff = compare_snapshots(&unselected, &selected, 8).expect("frame diff");
    assert!(
        diff.changed_pixels >= 300,
        "selection pill must repaint pixels: changed={} total={}",
        diff.changed_pixels,
        diff.total_pixels
    );
    // The change is a pill: it spans most of the row width and height.
    let bounds = diff.bounds.expect("changed pixels have a bounding box");
    assert!(
        bounds[2] >= 300 && bounds[3] >= 40,
        "selection must be a full-row pill, got bounds {bounds:?}"
    );

    // A pixel just inside the pill's left edge flips with the selection.
    let layout = launcher_row_layout(
        Rect::new(ROW.0, ROW.1, ROW.2, ROW.3),
        LauncherRowMetrics::for_theme(&Theme::dark()),
    )
    .expect("row lays out");
    let edge_x = (layout.pill.x0 + 3.0).round() as u32;
    let edge_y = ((layout.pill.y0 + layout.pill.y1) * 0.5).round() as u32;
    let off_px = *unselected.get_pixel(edge_x, edge_y);
    let on_px = *selected.get_pixel(edge_x, edge_y);
    let edge_delta = (0..4)
        .map(|channel| off_px.0[channel].abs_diff(on_px.0[channel]))
        .max()
        .unwrap_or(0);
    assert!(
        edge_delta > 12,
        "pill must visibly tint its interior: off={off_px:?} on={on_px:?}"
    );

    // Static chrome is present in both frames, independent of selection.
    for image in [&unselected, &selected] {
        assert!(
            ink_in(image, layout.icon_tile) >= 200,
            "accent icon tile must paint ink"
        );
        assert!(
            ink_in(image, layout.title) >= 20,
            "primary text tier must paint ink"
        );
        assert!(
            ink_in(image, layout.subtitle) >= 10,
            "secondary text tier must paint ink"
        );
        assert!(
            ink_in(image, layout.category_chip) >= 100,
            "category chip must paint ink"
        );
        assert!(
            ink_in(image, layout.shortcut) >= 10,
            "shortcut hint must paint ink"
        );
    }
}

/// PIN: density presets are monotone and the pure layout orders every part;
/// the shared helpers also degrade deterministically on hostile input.
#[test]
fn req_launcher_row_density_and_layout_are_finite_safe() {
    let presets = [
        LauncherRowMetrics::compact(),
        LauncherRowMetrics::standard(),
        LauncherRowMetrics::comfortable(),
    ];
    let rect = Rect::new(ROW.0, ROW.1, ROW.2, ROW.3);
    let layouts: Vec<_> = presets
        .iter()
        .map(|metrics| launcher_row_layout(rect, *metrics).expect("preset lays out"))
        .collect();
    for pair in layouts.windows(2) {
        assert!(pair[0].icon_tile.width() < pair[1].icon_tile.width());
        assert!(pair[0].title.height() < pair[1].title.height());
    }
    for layout in &layouts {
        assert!(layout.icon_tile.x1 <= layout.title.x0);
        assert!(layout.title.y1 <= layout.subtitle.y0);
        assert!(layout.category_chip.x1 <= layout.shortcut.x0);
        assert!(layout.shortcut.x1 <= layout.pill.x1);
        assert!(layout.pill.y0 >= rect.y0 && layout.pill.y1 <= rect.y1);
    }
    assert!(launcher_row_layout(
        Rect::new(f64::NAN, f64::NAN, f64::INFINITY, f64::NAN),
        LauncherRowMetrics::standard()
    )
    .is_some());
    assert!(launcher_row_layout(
        Rect::new(0.0, 0.0, 8.0, 8.0),
        LauncherRowMetrics::standard()
    )
    .is_none());
}

/// PIN: the descriptor carries all six fields and painting a degenerate rect
/// is a no-op rather than a panic (hostile scenes never reach the GPU).
#[test]
fn req_launcher_row_descriptor_and_degenerate_paint() {
    let descriptor = row(true);
    assert_eq!(descriptor.icon, "S");
    assert_eq!(descriptor.title, "Open Settings");
    assert_eq!(descriptor.subtitle, "Preferences and configuration");
    assert_eq!(descriptor.category, "System");
    assert_eq!(descriptor.shortcut, "Cmd+,");
    assert!(descriptor.selected);
    assert!(!row(false).selected);

    let mut scene = vello::Scene::new();
    paint_launcher_row(
        &mut scene,
        Rect::new(f64::NAN, f64::INFINITY, f64::NAN, f64::NEG_INFINITY),
        &descriptor,
        &Theme::dark(),
    );
    paint_launcher_row(
        &mut scene,
        Rect::new(0.0, 0.0, 0.0, 0.0),
        &LauncherRow::default(),
        &Theme::light(),
    );
}
