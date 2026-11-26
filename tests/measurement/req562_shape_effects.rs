//! REQ-562 completion pin.
//!
//! Two offscreen frames differ in exactly one way: the declarative view carries
//! the four shape effects (squircle smoothing, alpha mask, inner shadow, and a
//! trimmed path morph) or it does not. Same fill, rect, background, and rig.
//! The pin first checks that the `.ame` declaration lowers into the concrete
//! paint options, then checks that those options change *pixels* and that each
//! effect is confined to the region it should affect.

use ame_ui::alpha_mask::edge;
use ame_ui::core::engine::Engine;
use ame_ui::testing::compare_snapshots;
use ame_ui::widgets::shape_effects_paint::{
    ShapeEffects, apply_shape_effects_alpha_mask, paint_shape_effects, parse_shape_effects_view,
};
use vello::kurbo::Rect;

const WIDTH: u32 = 240;
const HEIGHT: u32 = 200;
const RECT: (f64, f64, f64, f64) = (20.0, 20.0, 220.0, 180.0);

/// A view-like `.ame` declaration carrying every shape effect. Parsing is done
/// by the pure declaration model; lowering yields the paint spec.
const FULL_DECL: &str = "fill=#969696; corner_radius=28; corner_smoothing=0.8; \
alpha_mask=fade:10|edges:all; \
inner_shadow=color:#000000|blur:12|offset:0,0; \
path_morph=from:M 0 0 L 24 0|to:M 0 0 L 60 0 L 60 40|progress:0.5|\
trim:0,0.7,0|width:6|color:#ffffff|origin:44,100|scale:1";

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
            label: Some("REQ-562 shape-effects frame"),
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
        // Opaque background so the alpha mask has a full 255 baseline to fade.
        self.engine
            .render_to_texture(
                device,
                queue,
                scene,
                &view,
                WIDTH,
                HEIGHT,
                vello::peniko::Color::from_rgba8(20, 20, 24, 255),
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
        label: Some("REQ-562 readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-562 copy"),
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

fn frame(spec: &ShapeEffects) -> vello::Scene {
    let mut scene = vello::Scene::new();
    paint_shape_effects(
        &mut scene,
        Rect::new(RECT.0, RECT.1, RECT.2, RECT.3),
        spec,
    );
    scene
}

fn pixel(image: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
    image.get_pixel(x, y).0
}

fn luminance(px: &[u8; 4]) -> f64 {
    0.2126 * f64::from(px[0]) + 0.7152 * f64::from(px[1]) + 0.0722 * f64::from(px[2])
}

fn is_white(px: &[u8; 4]) -> bool {
    px[0] > 220 && px[1] > 220 && px[2] > 220 && px[3] >= 200
}

fn white_count(image: &image::RgbaImage) -> u64 {
    image.pixels().filter(|pixel| is_white(&pixel.0)).count() as u64
}

/// PIN (REQ-562, DSL half): the declaration lowers into every concrete option,
/// while a plain view lowers to a spec with no effects.
#[test]
fn req562_declaration_lowers_into_shape_effect_options() {
    let spec = parse_shape_effects_view(FULL_DECL)
        .expect("declaration parses")
        .lower();

    assert_eq!(spec.corner_radius, 28.0);
    assert_eq!(spec.corner_smoothing, 0.8);
    let fill = spec.fill.to_rgba8();
    assert_eq!((fill.r, fill.g, fill.b, fill.a), (150, 150, 150, 255));

    let shadow = spec.inner_shadow.as_ref().expect("inner shadow lowered");
    assert_eq!((shadow.blur, shadow.offset), (12.0, [0.0, 0.0]));

    let mask = spec.alpha_mask.as_ref().expect("alpha mask lowered");
    assert_eq!((mask.fade, mask.edges), (10.0, edge::ALL));

    let morph = spec.path_morph.as_ref().expect("path morph lowered");
    assert_eq!(morph.progress, 0.5);
    assert_eq!(morph.trim.end, 0.7);
    assert_eq!(morph.trim.start, 0.0);

    let plain = ShapeEffects::plain(spec.fill);
    assert!(plain.inner_shadow.is_none());
    assert!(plain.alpha_mask.is_none());
    assert!(plain.path_morph.is_none());
}

/// PIN (REQ-562, pixel half): disabling the effects makes both frames equal and
/// flattens each localized signal, which fails the assertions below.
#[test]
fn req562_effects_change_painted_pixels() {
    let mut rig = Rig::new();
    let effects = parse_shape_effects_view(FULL_DECL)
        .expect("declaration parses")
        .lower();
    let plain_spec = ShapeEffects::plain(effects.fill);

    let plain = rig.render(&frame(&plain_spec));
    let mut painted = rig.render(&frame(&effects));
    apply_shape_effects_alpha_mask(&mut painted, WIDTH, HEIGHT, &effects);

    // The option-bearing view repaints a substantial part of the frame.
    let diff = compare_snapshots(&plain, &painted, 8).expect("snapshot statistics");
    assert!(
        diff.changed_pixels >= 200,
        "shape effects must repaint pixels: changed={} total={}",
        diff.changed_pixels,
        diff.total_pixels
    );

    let left = RECT.0 as u32;
    let top = RECT.1 as u32;
    let mid_y = HEIGHT / 2;

    // 1. Squircle smoothing: the top-left corner is filled gray in the plain
    //    frame but cut away by the continuous corner in the effects frame.
    let plain_corner = luminance(&pixel(&plain, left + 2, top + 2));
    let shaped_corner = luminance(&pixel(&painted, left + 2, top + 2));
    assert!(
        plain_corner - shaped_corner > 40.0,
        "corner_smoothing must change the corner pixels: plain={plain_corner}, shaped={shaped_corner}"
    );

    // 2. Inner shadow: just inside the left border the band is darkened,
    //    fading back to the flat fill toward the interior.
    let plain_edge = luminance(&pixel(&plain, left + 3, mid_y));
    let shadow_edge = luminance(&pixel(&painted, left + 3, mid_y));
    assert!(
        plain_edge - shadow_edge > 40.0,
        "inner shadow must darken the inside-border band: plain={plain_edge}, shaded={shadow_edge}"
    );

    // 3. Path-morph trim: only the effects frame carries a bright stroke.
    let plain_white = white_count(&plain);
    let painted_white = white_count(&painted);
    assert_eq!(plain_white, 0, "plain frame must carry no stroke ink");
    assert!(
        painted_white >= 30,
        "trimmed morph must paint stroke ink: white={painted_white}"
    );

    // 4. Alpha mask: the top edge fades toward transparent while the interior
    //    and the whole plain frame stay fully opaque.
    let masked_top = pixel(&painted, WIDTH / 2, 1)[3];
    let masked_center = pixel(&painted, WIDTH / 2, HEIGHT / 2)[3];
    let plain_top = pixel(&plain, WIDTH / 2, 1)[3];
    assert!(
        masked_top < 120,
        "alpha mask must fade the top edge: alpha={masked_top}"
    );
    assert_eq!(masked_center, 255, "masked interior must stay opaque");
    assert_eq!(plain_top, 255, "plain frame must have no mask");

    // The flat interior is untouched by any effect (away from the stroke band,
    // the shadow border, and the masked edges).
    let plain_interior = pixel(&plain, 140, 50);
    let painted_interior = pixel(&painted, 140, 50);
    for channel in 0..4 {
        assert!(
            plain_interior[channel].abs_diff(painted_interior[channel]) <= 2,
            "effects must not repaint the flat interior: channel {channel}: \
             {plain_interior:?} vs {painted_interior:?}"
        );
    }
}
