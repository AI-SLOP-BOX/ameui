//! Caller-clocked animation values must change real painted pixels.
//!
//! The pure halves (REQ-561 `frame_animation_bridge`, REQ-554 `fluid_reflow`)
//! only produce numbers. This pin drives those numbers through the renderer
//! host API in `widgets::draw_pipeline` and rasterizes the resulting Vello
//! scenes offscreen. A bridge that ignored the clock (or only changed the
//! numbers without reaching paint) would produce identical frames here.
//!
//! Discriminating assertions:
//! * two intermediate frames differ in a large changed-pixel set;
//! * painted alpha mass grows and the ink centroid glides downward as the
//!   override relaxes (so both alpha and Y are really applied);
//! * the settled frame is pixel-identical to a plain, unmodified `draw`.

use ame_ui::app::Viewport;
use ame_ui::core::engine::Engine;
use ame_ui::fluid_reflow::{Cluster, ClusterKey, Point, RunId, match_clusters};
use ame_ui::frame_animation_bridge::{AnimationSpec, FrameClock};
use ame_ui::scroll_driven::{DrivenEasing, DrivenValue, ScrollProgress};
use ame_ui::state::StateContext;
use ame_ui::testing::compare_snapshots;
use ame_ui::theme::Theme;
use ame_ui::view::{Button, View, ViewTree};
use ame_ui::widgets::{WidgetRenderer, anim_paint};
use vello::peniko::Color;

const WIDTH: u32 = 256;
const HEIGHT: u32 = 176;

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
            label: Some("anim-paint frame"),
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
        label: Some("anim-paint readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("anim-paint copy"),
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

fn viewport() -> Viewport {
    Viewport {
        width: WIDTH,
        height: HEIGHT,
    }
}

fn tree() -> ViewTree {
    View::Button(Button("Paint probe".to_owned()))
        .frame(Some(150), Some(44))
        .build()
        .expect("tree builds")
        .tree
}

/// Total alpha (ink mass) and alpha-weighted Y centroid of a frame.
fn ink_stats(image: &image::RgbaImage) -> (u64, f64) {
    let (mut mass, mut weighted_y) = (0u64, 0.0f64);
    for y in 0..image.height() {
        for x in 0..image.width() {
            let alpha = u64::from(image.get_pixel(x, y).0[3]);
            mass += alpha;
            weighted_y += f64::from(y) * alpha as f64;
        }
    }
    let centroid_y = if mass == 0 {
        0.0
    } else {
        weighted_y / mass as f64
    };
    (mass, centroid_y)
}

fn plain_draw(rig: &mut Rig) -> image::RgbaImage {
    let tree = tree();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = vello::Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("plain frame draws");
    rig.render(&scene)
}

/// A scroll-driven spec whose painted value sinks 24 -> 0 over 120 ms. The
/// paint adapter maps that to dy -24 -> 0 and alpha 0.5 -> 1.0.
fn scroll_specs() -> [AnimationSpec; 1] {
    [AnimationSpec::ScrollProgress {
        progress: ScrollProgress::new(0.0, 24.0),
        value: DrivenValue::with_easing(24.0, 0.0, DrivenEasing::Linear),
        start_ms: 0,
        duration_ms: 120,
    }]
}

fn clocked_draw(rig: &mut Rig, clock: FrameClock, specs: &[AnimationSpec]) -> image::RgbaImage {
    let tree = tree();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = vello::Scene::new();
    let sampled = renderer
        .draw_with_frame_clock(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::light(),
            1.0,
            clock,
            specs,
        )
        .expect("clocked frame draws");
    assert_eq!(sampled.now_ms, clock.now_ms());
    rig.render(&scene)
}

/// PIN: advancing the caller-supplied clock really repaints pixels, and the
/// settled frame lands pixel-for-pixel on the unmodified target.
#[test]
fn req_anim_paint_frame_clock_changes_pixels_and_settles() {
    let mut rig = Rig::new();
    let specs = scroll_specs();
    let early = clocked_draw(&mut rig, FrameClock::at(0), &specs);
    let mid = clocked_draw(&mut rig, FrameClock::at(60), &specs);
    let settled = clocked_draw(&mut rig, FrameClock::at(120), &specs);
    let target = plain_draw(&mut rig);

    let early_mid = compare_snapshots(&early, &mid, 8).expect("early/mid diff");
    let mid_settled = compare_snapshots(&mid, &settled, 8).expect("mid/settled diff");
    assert!(
        early_mid.changed_pixels >= 150,
        "clock 0 -> 60 must repaint pixels: changed={} total={}",
        early_mid.changed_pixels,
        early_mid.total_pixels
    );
    assert!(
        mid_settled.changed_pixels >= 150,
        "clock 60 -> 120 must repaint pixels: changed={} total={}",
        mid_settled.changed_pixels,
        mid_settled.total_pixels
    );

    let settled_target = compare_snapshots(&settled, &target, 8).expect("settled/target diff");
    assert_eq!(
        settled_target.changed_pixels, 0,
        "settled frame must be identical to the plain target frame"
    );

    let (mass_early, y_early) = ink_stats(&early);
    let (mass_mid, y_mid) = ink_stats(&mid);
    let (mass_settled, y_settled) = ink_stats(&settled);
    assert!(
        mass_early > 0 && mass_early < mass_mid && mass_mid < mass_settled,
        "alpha must rise with clock progress: {mass_early} / {mass_mid} / {mass_settled}"
    );
    assert!(
        y_early < y_mid && y_mid < y_settled,
        "painted subtree must glide downward into its layout slot: {y_early} / {y_mid} / {y_settled}"
    );

    // The pure adapter agrees with the sampled clock at every frame.
    assert_eq!(
        anim_paint::override_from_clock(FrameClock::at(60), &specs),
        anim_paint::PaintOverride::new(-12.0, 0.75)
    );
}

fn reflow_draw(rig: &mut Rig, t: f32) -> image::RgbaImage {
    let key = ClusterKey::new(RunId::inline(0), 0, "probe");
    let plan = match_clusters(
        &[Cluster::new(key.clone(), Point::new(0.0, 96.0))],
        &[Cluster::new(key.clone(), Point::new(0.0, 48.0))],
    );
    let tree = tree();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = vello::Scene::new();
    renderer
        .draw_with_reflow_paint(
            &mut scene,
            &tree,
            viewport(),
            &mut states,
            &Theme::light(),
            1.0,
            &plan,
            &key,
            t,
        )
        .expect("reflow frame draws");
    rig.render(&scene)
}

/// PIN: a `fluid_reflow` plan reaches paint too. The cluster's interpolated Y
/// delta shifts the drawn subtree, and t = 1 settles exactly on the target.
#[test]
fn req_anim_paint_reflow_plan_changes_pixels_and_settles() {
    let mut rig = Rig::new();
    let early = reflow_draw(&mut rig, 0.0);
    let mid = reflow_draw(&mut rig, 0.5);
    let settled = reflow_draw(&mut rig, 1.0);
    let target = plain_draw(&mut rig);

    let early_mid = compare_snapshots(&early, &mid, 8).expect("early/mid diff");
    let mid_settled = compare_snapshots(&mid, &settled, 8).expect("mid/settled diff");
    assert!(
        early_mid.changed_pixels >= 150,
        "reflow t=0 -> 0.5 must repaint pixels"
    );
    assert!(
        mid_settled.changed_pixels >= 150,
        "reflow t=0.5 -> 1 must repaint pixels"
    );
    assert_eq!(
        compare_snapshots(&settled, &target, 8)
            .expect("settled/target diff")
            .changed_pixels,
        0,
        "settled reflow paint must match the plain target"
    );

    let (_, y_early) = ink_stats(&early);
    let (_, y_mid) = ink_stats(&mid);
    let (_, y_settled) = ink_stats(&settled);
    assert!(
        y_early > y_mid && y_mid > y_settled,
        "reflow delta is positive at t=0 and relaxes to zero: {y_early} / {y_mid} / {y_settled}"
    );
}
