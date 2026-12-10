//! REQ-578 completion pin for the real rotary knob.
//!
//! Two halves, both exercising production code (not a reimplementation):
//!   * `paint_knob` is rasterized offscreen at three values. The circular body,
//!     pointer, track and value arc must actually put pixels on the frame, and
//!     those pixels must change monotonically with the value.
//!   * `KnobInteraction` (which reads the unmodified `NumericValue` model) is
//!     driven with pointer drags and key intents; the resulting value is fed
//!     back into `paint_knob` so the drag -> value -> pixel chain is pinned.
//!
//! The declarative `View::Knob` node and its stable accessibility identity are
//! pinned as well.

use super::*;
use ame_ui::core::engine::Engine;
use ame_ui::testing::compare_snapshots;
use ame_ui::view::AccessibilityRole;
use ame_ui::widgets::knob_interaction::{KnobInteraction, KnobKey, KnobSpec, drag_normalized};
use ame_ui::widgets::knob_render::{KnobGeometry, KnobStyle, paint_knob};
use vello::peniko::Color;

const WIDTH: u32 = 192;
const HEIGHT: u32 = 192;
const CENTER: (f64, f64) = (96.0, 96.0);
const RADIUS: f64 = 52.0;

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
            label: Some("REQ-578 knob frame"),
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
            .expect("knob frame renders");
        readback(device, queue, &texture).expect("knob frame reads back")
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
        label: Some("REQ-578 knob readback"),
        size: u64::from(padded) * u64::from(HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-578 knob copy"),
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

fn frame(rig: &mut Rig, normalized: f64) -> image::RgbaImage {
    let geometry = KnobGeometry::new(CENTER, RADIUS);
    let mut scene = vello::Scene::new();
    paint_knob(&mut scene, &geometry, &KnobStyle::dark(), normalized);
    rig.render(&scene)
}

fn count(image: &image::RgbaImage, predicate: fn(&image::Rgba<u8>) -> bool) -> u64 {
    image.pixels().filter(|pixel| predicate(pixel)).count() as u64
}

fn opaque(pixel: &image::Rgba<u8>) -> bool {
    pixel.0[3] >= 96
}

/// Bright green value arc/pointer cap: distinct from the dim track and body.
fn accent(pixel: &image::Rgba<u8>) -> bool {
    let [r, g, b, a] = pixel.0;
    let (r, g, b) = (u16::from(r), u16::from(g), u16::from(b));
    a >= 96 && g > 120 && g > r + 40 && g > b + 20
}

/// Near-white pointer ink.
fn pointer_ink(pixel: &image::Rgba<u8>) -> bool {
    let [r, g, b, a] = pixel.0;
    a >= 128 && r > 200 && g > 200 && b > 200
}

fn ink_near(
    image: &image::RgbaImage,
    point: (f64, f64),
    predicate: fn(&image::Rgba<u8>) -> bool,
) -> u32 {
    let (cx, cy) = (point.0.round() as i64, point.1.round() as i64);
    let mut hits = 0;
    for dy in -2..=2 {
        for dx in -2..=2 {
            let (x, y) = (cx + dx, cy + dy);
            if x >= 0
                && y >= 0
                && x < WIDTH as i64
                && y < HEIGHT as i64
                && predicate(image.get_pixel(x as u32, y as u32))
            {
                hits += 1;
            }
        }
    }
    hits
}

/// PIN (REQ-578): the Vello paint path really paints a knob and its pixels move
/// with the value. A body-less or value-ignoring paint path fails these checks.
#[test]
fn req_knob_paint_pixels_change_with_value() {
    let mut rig = Rig::new();
    let low = frame(&mut rig, 0.0);
    let mid = frame(&mut rig, 0.5);
    let high = frame(&mut rig, 1.0);

    // The circular body (r=52 -> ~8500 px) plus arcs must be real painted ink.
    let body_pixels = count(&low, opaque);
    assert!(
        body_pixels > 6_000,
        "knob body must be painted: opaque pixels = {body_pixels}"
    );

    let d_early = compare_snapshots(&low, &mid, 8).expect("early diff");
    let d_late = compare_snapshots(&mid, &high, 8).expect("late diff");
    let d_ends = compare_snapshots(&low, &high, 8).expect("endpoint diff");
    assert!(
        d_early.changed_pixels >= 200,
        "value 0.0 -> 0.5 must repaint pixels: changed={} total={}",
        d_early.changed_pixels,
        d_early.total_pixels
    );
    assert!(
        d_late.changed_pixels >= 200,
        "value 0.5 -> 1.0 must repaint pixels: changed={} total={}",
        d_late.changed_pixels,
        d_late.total_pixels
    );
    assert!(
        d_ends.changed_pixels >= 400,
        "value endpoints must differ: changed={} total={}",
        d_ends.changed_pixels,
        d_ends.total_pixels
    );

    // The accent arc grows monotonically with the value.
    let (a_low, a_mid, a_high) = (
        count(&low, accent),
        count(&mid, accent),
        count(&high, accent),
    );
    assert!(
        a_low > 0 && a_low < a_mid && a_mid < a_high,
        "value arc must grow with value: {a_low} / {a_mid} / {a_high}"
    );

    // The white pointer sits at the min tip only at min, and at the max tip
    // only at max. A paint path that ignores value keeps it pinned in one spot.
    let geometry = KnobGeometry::new(CENTER, RADIUS);
    let min_tip = geometry.pointer_tip(0.0);
    let max_tip = geometry.pointer_tip(1.0);
    assert!(
        ink_near(&low, min_tip, pointer_ink) >= 2 && ink_near(&low, max_tip, pointer_ink) == 0,
        "min frame must point at the min tip: {min_tip:?} / {max_tip:?}"
    );
    assert!(
        ink_near(&high, max_tip, pointer_ink) >= 2 && ink_near(&high, min_tip, pointer_ink) == 0,
        "max frame must point at the max tip: {min_tip:?} / {max_tip:?}"
    );
}

/// PIN (REQ-578): pointer drag changes the value, keyboard steps it, and the
/// accessibility name/focus key stay stable while the value text changes.
#[test]
fn req_knob_drag_updates_value_and_a11y_stays_stable() {
    // Pure drag mapping is monotonic in upward travel and clamps.
    let t = drag_normalized(0.25, 100.0, 40.0, 180.0);
    assert!(
        (t - (0.25 + 60.0 / 180.0)).abs() < 1e-12,
        "up increases: {t}"
    );
    assert_eq!(drag_normalized(0.25, 100.0, 100.0, 180.0), 0.25);
    assert_eq!(drag_normalized(0.25, 100.0, -10_000.0, 180.0), 1.0);
    assert_eq!(drag_normalized(0.25, 100.0, 10_000.0, 180.0), 0.0);

    let mut spec = KnobSpec::new("Volume", 0.0, 100.0);
    spec.step = 5.0;
    spec.fine_step = 1.0;
    spec.default = 25.0;
    spec.drag_range_px = 180.0;
    let mut knob = KnobInteraction::new(spec, 25.0);
    let before = knob.accessibility();
    assert_eq!(before.name, "Volume");
    assert_eq!(before.role, "slider");
    assert_eq!(before.value_text, "25.00");

    knob.drag_begin(96.0, 100.0);
    assert!(knob.dragging());
    let dragged_up = knob.drag_move(96.0, 40.0);
    assert!(dragged_up > 25.0, "drag up must increase: {dragged_up}");
    let dragged_down = knob.drag_move(96.0, 160.0);
    assert!(
        dragged_down < 25.0,
        "drag down must decrease: {dragged_down}"
    );
    knob.drag_end();
    assert!(!knob.dragging());
    assert_eq!(
        knob.drag_move(96.0, -10_000.0),
        dragged_down,
        "moves without a press are ignored"
    );

    // Bounds clamp exactly through the shared NumericValue model.
    knob.drag_begin(0.0, 100.0);
    assert_eq!(knob.drag_move(0.0, -10_000.0), 100.0, "clamp at max");
    assert_eq!(knob.drag_move(0.0, 10_000.0), 0.0, "clamp at min");
    knob.drag_end();

    // Keyboard: coarse step, fine step under modifier, Home/End, reset.
    assert_eq!(knob.key(KnobKey::Up, false), 5.0);
    assert_eq!(knob.key(KnobKey::Up, true), 6.0);
    assert_eq!(knob.key(KnobKey::Down, true), 5.0);
    assert_eq!(knob.key(KnobKey::End, false), 100.0);
    assert_eq!(knob.key(KnobKey::Home, false), 0.0);
    assert_eq!(knob.key(KnobKey::Reset, false), 25.0);

    // Drag again and confirm the accessible identity is value-independent.
    knob.drag_begin(0.0, 100.0);
    let dragged = knob.drag_move(0.0, 0.0);
    knob.drag_end();
    assert!(dragged > 25.0);
    let after = knob.accessibility();
    assert_eq!(after.name, before.name, "name must not change with value");
    assert_eq!(
        after.focus_key, before.focus_key,
        "focus key must be stable"
    );
    assert_ne!(
        after.value_text, before.value_text,
        "value text must update"
    );

    // Drag -> value -> pixels: the new normalized position repaints the knob.
    let mut rig = Rig::new();
    let initial = frame(&mut rig, 0.25);
    let updated = frame(&mut rig, knob.normalized());
    let diff = compare_snapshots(&initial, &updated, 8).expect("drag diff");
    assert!(
        diff.changed_pixels >= 200,
        "a drag that changes the value must change painted pixels: changed={} total={}",
        diff.changed_pixels,
        diff.total_pixels
    );
}

/// PIN (REQ-578): `View::Knob` lowers to a real tree node carrying the declared
/// bounds/step/value and a stable slider role + name. A bad range is rejected.
#[test]
fn req_knob_declarative_node_carries_value_and_stable_name() {
    let view = ame_ui::view::KnobView::new(37.5, -10.0, 90.0)
        .step(2.5)
        .default_value(0.0)
        .name("Gain")
        .into_accessible();
    let tree = view.build().expect("knob view builds").tree;
    let node = &tree.root;
    let (value, min, max, step, default, name) = match &node.kind {
        ViewKind::Knob {
            value,
            min,
            max,
            step,
            default,
            name,
            ..
        } => (*value, *min, *max, *step, *default, name.clone()),
        other => panic!("expected a Knob node, got {other:?}"),
    };
    assert_eq!(
        (value, min, max, step, default),
        (37.5, -10.0, 90.0, 2.5, 0.0)
    );
    assert_eq!(name, "Gain");

    let a11y = node.accessibility.as_ref().expect("knob has accessibility");
    assert_eq!(a11y.role, Some(AccessibilityRole::Slider));
    assert_eq!(a11y.name.as_deref(), Some("Gain"));

    // Values are clamped by the shared model; a degenerate range is rejected.
    let clamped = ame_ui::view::KnobView::new(500.0, 0.0, 100.0)
        .into_accessible()
        .build()
        .expect("clamped knob builds")
        .tree;
    match &clamped.root.kind {
        ViewKind::Knob { value, .. } => assert_eq!(*value, 100.0),
        other => panic!("expected a Knob node, got {other:?}"),
    }
    assert!(ame_ui::view::Knob(0.0, 5.0, 5.0).build().is_err());
}
