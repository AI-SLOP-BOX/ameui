//! Native-path backdrop-blur pins (REQ-273 follow-up).
//!
//! The native window reuses ONE Vello engine: a patch-free capture scene (all
//! content inside the skipped blur panel) makes Vello destroy its persistent
//! image atlas, so the next main pass never re-uploads text `ImageData` —
//! glyphs blank while vector shapes keep painting. Pins (a)-(c) are harness
//! guards; pin (d) reproduces the collapse through AmeUI's public `Engine` and
//! verifies the keepalive mechanism the native fix applies (Linux re-verified
//! by the parent).
use ame_ui::{
    app::{App, CanvasBounds, CanvasContext, Viewport},
    core::engine::Engine,
    testing::UiTestHarness,
    theme::Theme,
    view::{Positioned, View, ViewId, ViewKind, ViewNode},
};
use image::RgbaImage;
use std::collections::HashSet;
use vello::{
    kurbo::Affine,
    peniko::{Blob, Color, Fill, ImageAlphaType, ImageBrush, ImageData, ImageFormat},
    util::RenderContext,
};
const W: u32 = 200;
const H: u32 = 140;
const CELL: f32 = 8.0;
const PX: u32 = 52;
const PY: u32 = 34;
const PW: u32 = 96;
const PH: u32 = 80;
const OUTSIDE: [u32; 4] = [32, 32, 110, 44];
#[derive(Clone)]
struct Fixture {
    radius: u32,
    panel: bool,
    label: &'static str,
    panel_size: Option<(u32, u32)>,
}
impl Fixture {
    fn new() -> Self {
        Self {
            radius: 8,
            panel: true,
            label: "FROSTED",
            panel_size: None,
        }
    }
}
impl App for Fixture {
    fn theme(&self) -> Theme {
        Theme::light()
    }
    fn view(&mut self) -> View {
        let mut layers = vec![View::canvas("checker").frame(Some(W), Some(H))];
        if self.panel {
            let (pw, ph) = self.panel_size.unwrap_or((PW, PH));
            let child = View::VStack(vec![
                View::Text(self.label.into()).frame(Some(80), Some(20)),
                View::Text("second row".into()).frame(Some(80), Some(20)),
            ])
            .frame(Some(pw), Some(ph));
            layers.push(Positioned(
                Some(PY),
                None,
                None,
                Some(PX),
                View::backdrop_blur(self.radius, child),
            ));
        }
        View::ZStack(layers).frame(Some(W), Some(H))
    }
    fn draw_canvas(
        &mut self,
        canvas_id: &str,
        scene: &mut vello::Scene,
        b: CanvasBounds,
        _c: &mut CanvasContext<'_>,
        _v: Viewport,
        _t: &ame_ui::view::ViewTree,
    ) {
        if canvas_id != "checker" {
            return;
        }
        for j in 0..(b.height / CELL).ceil().max(1.0) as i32 {
            for i in 0..(b.width / CELL).ceil().max(1.0) as i32 {
                let (r, g, bl) = if (i + j) % 2 == 0 {
                    (30 + i * 6, 30 + j * 6, 205)
                } else {
                    (220 - j * 6, 220 - i * 6, 35)
                };
                let (x0, y0) = (b.x + i as f32 * CELL, b.y + j as f32 * CELL);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(r as u8, g as u8, bl as u8, 255),
                    None,
                    &vello::kurbo::Rect::new(
                        f64::from(x0),
                        f64::from(y0),
                        f64::from(x0 + CELL),
                        f64::from(y0 + CELL),
                    ),
                );
            }
        }
    }
}
fn harness(app: Fixture) -> UiTestHarness<Fixture> {
    UiTestHarness::new(
        app,
        Viewport {
            width: W,
            height: H,
        },
    )
    .expect("harness")
}
fn find_kind(n: &ViewNode, want: fn(&ViewKind) -> bool) -> Option<ViewId> {
    if want(&n.kind) {
        return Some(n.id);
    }
    n.children.iter().find_map(|c| find_kind(c, want))
}
fn blur_id(h: &UiTestHarness<Fixture>) -> ViewId {
    find_kind(&h.tree().root, |k| {
        matches!(k, ViewKind::BackdropBlur { .. })
    })
    .expect("blur node")
}
fn text_id(h: &UiTestHarness<Fixture>) -> ViewId {
    find_kind(&h.tree().root, |k| matches!(k, ViewKind::Text(_))).expect("text node")
}
fn lowered_radius(h: &UiTestHarness<Fixture>) -> u32 {
    fn walk(n: &ViewNode) -> Option<u32> {
        if let ViewKind::BackdropBlur { radius } = n.kind {
            return Some(radius);
        }
        n.children.iter().find_map(walk)
    }
    walk(&h.tree().root).expect("radius")
}
fn bounds_px(h: &UiTestHarness<Fixture>, id: ViewId) -> [u32; 4] {
    let b = h.layout_metrics(id).expect("layout").bounds;
    let (x0, y0) = (b[0].floor().max(0.0) as u32, b[1].floor().max(0.0) as u32);
    [
        x0,
        y0,
        x0 + b[2].ceil().max(1.0) as u32,
        y0 + b[3].ceil().max(1.0) as u32,
    ]
}
fn inside_strip(p: [u32; 4]) -> [u32; 4] {
    let height = p[3] - p[1];
    [p[0] + 10, p[3] - height / 3, p[2] - 10, p[3] - 3]
}
fn changed_in(a: &RgbaImage, b: &RgbaImage, q: [u32; 4]) -> u64 {
    let [x0, y0, x1, y1] = q;
    let mut n = 0u64;
    for y in y0..y1.min(a.height()).min(b.height()) {
        for x in x0..x1.min(a.width()).min(b.width()) {
            let (l, r) = (a.get_pixel(x, y).0, b.get_pixel(x, y).0);
            if (0..4).any(|c| l[c].abs_diff(r[c]) > 8) {
                n += 1;
            }
        }
    }
    n
}
fn luma(p: &image::Rgba<u8>) -> u32 {
    let [r, g, b, _] = p.0;
    (u32::from(r) * 2126 + u32::from(g) * 7152 + u32::from(b) * 722) / 10000
}
fn edge_energy(img: &RgbaImage, q: [u32; 4]) -> u64 {
    let [x0, y0, x1, y1] = q;
    let mut sum = 0u64;
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.saturating_sub(1).min(img.width().saturating_sub(1)) {
            sum += u64::from(luma(img.get_pixel(x, y)).abs_diff(luma(img.get_pixel(x + 1, y))));
        }
    }
    sum
}
fn distinct_colours(img: &RgbaImage, q: [u32; 4]) -> usize {
    let [x0, y0, x1, y1] = q;
    let mut seen = HashSet::new();
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.min(img.width()) {
            let [r, g, b, _] = img.get_pixel(x, y).0;
            seen.insert((r >> 3, g >> 3, b >> 3));
        }
    }
    seen.len()
}
/// PIN (a): blurred backdrop variation AND child text ink both present.
#[test]
fn native_panel_has_blur_variation_and_child_text_ink() {
    let mut labelled = harness(Fixture::new());
    let with_text = labelled.capture_snapshot().expect("labelled");
    let box_ = bounds_px(&labelled, text_id(&labelled));
    let mut blank = harness(Fixture {
        label: "",
        ..Fixture::new()
    });
    let without_text = blank.capture_snapshot().expect("blank");
    assert!(
        changed_in(&with_text, &without_text, box_) >= 40,
        "child text must paint ink inside the blur panel: {box_:?}"
    );
    let panel = bounds_px(&labelled, blur_id(&labelled));
    assert!(
        distinct_colours(&with_text, inside_strip(panel)) >= 6,
        "blurred panel must retain backdrop colour variation"
    );
}
/// PIN (b): blur smooths only the panel region.
#[test]
fn native_blur_smooths_only_panel_region() {
    let mut with = harness(Fixture::new());
    let blurred = with.capture_snapshot().expect("blurred");
    let panel = bounds_px(&with, blur_id(&with));
    let mut without = harness(Fixture {
        panel: false,
        ..Fixture::new()
    });
    let raw = without.capture_snapshot().expect("raw");
    let inside = inside_strip(panel);
    let (ib, ir) = (edge_energy(&blurred, inside), edge_energy(&raw, inside));
    assert!(ir >= 1_000, "control checkerboard must be high-frequency");
    assert!(ib * 3 < ir, "panel must smooth its backdrop: {ib} vs {ir}");
    assert_eq!(
        changed_in(&blurred, &raw, OUTSIDE),
        0,
        "no blur outside the panel"
    );
}
/// PIN (c): hostile radii clamp without panic.
#[test]
fn native_hostile_radius_clamps_without_panic() {
    for radius in [0, 1, 128, 129, u32::MAX] {
        let mut h = harness(Fixture {
            radius,
            ..Fixture::new()
        });
        let r = lowered_radius(&h);
        assert!(
            (1..=128).contains(&r),
            "radius {radius} must clamp, got {r}"
        );
        let frame = h
            .capture_snapshot()
            .unwrap_or_else(|e| panic!("radius {radius}: {e}"));
        assert_eq!(frame.dimensions(), (W, H));
        let panel = bounds_px(&h, blur_id(&h));
        assert!(
            distinct_colours(&frame, panel) >= 2,
            "radius {radius} must paint a panel"
        );
    }
}
/// Renders a scene through a public AmeUI `Engine` and reads back RGBA.
fn render_offscreen(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    engine: &mut Engine,
    scene: &vello::Scene,
) -> RgbaImage {
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: None,
        size: vello::wgpu::Extent3d {
            width: W,
            height: H,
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
        .render_to_texture(device, queue, scene, &view, W, H, Color::WHITE)
        .expect("render");
    let row = W * 4;
    let padded = row.div_ceil(vello::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * vello::wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&vello::wgpu::BufferDescriptor {
        label: None,
        size: u64::from(padded) * u64::from(H),
        usage: vello::wgpu::BufferUsages::COPY_DST | vello::wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc =
        device.create_command_encoder(&vello::wgpu::CommandEncoderDescriptor { label: None });
    let src = vello::wgpu::TexelCopyTextureInfo {
        texture: &texture,
        mip_level: 0,
        origin: vello::wgpu::Origin3d::ZERO,
        aspect: vello::wgpu::TextureAspect::All,
    };
    let layout = vello::wgpu::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(padded),
        rows_per_image: Some(H),
    };
    enc.copy_texture_to_buffer(
        src,
        vello::wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout,
        },
        vello::wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(vello::wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(vello::wgpu::PollType::wait_indefinitely())
        .expect("poll");
    rx.recv().expect("callback").expect("map");
    let data = slice.get_mapped_range().expect("mapped range");
    let mut out = Vec::with_capacity(row as usize * H as usize);
    for y in 0..H as usize {
        let start = y * padded as usize;
        out.extend_from_slice(&data[start..start + row as usize]);
    }
    drop(data);
    buffer.unmap();
    RgbaImage::from_raw(W, H, out).expect("image")
}
/// A synthetic text glyph: an image draw, like every cosmic-text label.
fn text_scene() -> vello::Scene {
    let mut pixels = vec![0u8; 40 * 16 * 4];
    for y in 0..16 {
        for x in 0..40 {
            if (x + y) % 3 != 0 {
                let i = (y * 40 + x) * 4;
                pixels[i..i + 4].copy_from_slice(&[20, 20, 30, 255]);
            }
        }
    }
    let image = ImageData {
        data: Blob::new(std::sync::Arc::new(pixels.into_boxed_slice())),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: 40,
        height: 16,
    };
    let mut scene = vello::Scene::new();
    scene.draw_image(&ImageBrush::new(image), Affine::translate((20.0, 20.0)));
    scene
}
/// Mirrors `backdrop_blur::preserve_image_atlas`: a 1x1 transparent image patch.
fn atlas_keepalive(scene: &mut vello::Scene) {
    let image = ImageData {
        data: Blob::new(std::sync::Arc::new(vec![0u8; 4].into_boxed_slice())),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: 1,
        height: 1,
    };
    scene.draw_image(
        &ImageBrush::new(image),
        Affine::translate((-1024.0, -1024.0)),
    );
}
fn ink_pixels(img: &RgbaImage) -> u64 {
    img.pixels()
        .filter(|p| {
            let [r, g, b, a] = p.0;
            a > 0 && r < 120 && g < 120 && b < 120
        })
        .count() as u64
}
/// PIN (d): the native bug reproduced offscreen with one reused engine. A
/// patch-free capture collapses Vello's atlas so later text blanks (A); the
/// native fix's keepalive patch prevents it across repeated renders (B).
#[test]
fn repeated_render_keeps_text_after_patch_free_capture() {
    let mut context = RenderContext::new();
    let dev = pollster::block_on(context.device(None)).expect("adapter");
    let device = &context.devices[dev].device;
    let queue = &context.devices[dev].queue;
    let text = text_scene();
    // A: untouched engine — reproduce the root cause.
    let mut a = Engine::new(device).expect("engine A");
    assert!(ink_pixels(&render_offscreen(device, queue, &mut a, &text)) > 0);
    let _ = render_offscreen(device, queue, &mut a, &vello::Scene::new());
    assert_eq!(
        ink_pixels(&render_offscreen(device, queue, &mut a, &text)),
        0,
        "patch-free capture must collapse the atlas (bug reproduced)"
    );
    // B: native fix mechanism — keepalive patch preserves the atlas and text.
    let mut b = Engine::new(device).expect("engine B");
    assert!(ink_pixels(&render_offscreen(device, queue, &mut b, &text)) > 0);
    let mut capture = vello::Scene::new();
    atlas_keepalive(&mut capture);
    let _ = render_offscreen(device, queue, &mut b, &capture);
    for _ in 0..2 {
        let frame = render_offscreen(device, queue, &mut b, &text);
        assert!(ink_pixels(&frame) > 0, "text must survive repeated redraws");
    }
}
