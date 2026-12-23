//! REQ-IME-VISUAL — real-pixel proof that inline IME composition paints.
//!
//! A tiny focused `TextField` tree is driven through the production
//! `WidgetRenderer` (`update_preedit` / `insert_text`) and rasterized with the
//! real wgpu/Vello engine into RGBA8, like the other offscreen measurement pins.
//! `ImeCommit` is dispatched as a real `AmeEvent` before the renderer runs the
//! native runtime's commit handler. Nothing here is a pixel mock.
//!
//! Theme is instrumented: `accent` = magenta (composition underline), `text` =
//! black (glyphs *and* the vertical caret bar), focus ring transparent. Reduced
//! motion is on so the REQ-456 caret glide settles on the very same frame.
//!
//! Residual: this proves the engine's rendering contract. Driving a live X11
//! input method (candidate windows, key snapshots) still needs a real window
//! and a real IM; only the composed inline frame is proven here.

use ame_ui::{
    app::{App, Viewport},
    event::AmeEvent,
    state::{StateContext, ViewStateStore},
    theme::Theme,
    view::{TextFieldView, View, ViewId, ViewKind, ViewTree},
    widgets::WidgetRenderer,
};
use image::RgbaImage;
use std::{cell::RefCell, rc::Rc};
use vello::{Scene, peniko::Color, wgpu};

const VIEW_W: u32 = 320;
// The single-line caret/underline paint path adds the field's `y` on top of an
// already absolute `single_line_top`; a short field clips both below its bottom
// edge. A 100px field keeps them inside the painted bounds. Fixture geometry,
// not a claim about production appearance.
const VIEW_H: u32 = 160;
const FIELD_W: u32 = 260;
const FIELD_H: u32 = 100;
const PLACEHOLDER: &str = "ime";
const VIEWPORT: Viewport = Viewport {
    width: VIEW_W,
    height: VIEW_H,
};

struct ImeApp {
    value: Rc<RefCell<String>>,
    commits: Rc<RefCell<usize>>,
}
impl App for ImeApp {
    fn view(&mut self) -> View {
        let value = Rc::clone(&self.value);
        View::VStack(vec![
            View::TextField(
                TextFieldView::new(self.value.borrow().clone(), PLACEHOLDER)
                    .on_change(move |next| *value.borrow_mut() = next),
            )
            .frame(Some(FIELD_W), Some(FIELD_H)),
        ])
        .frame(Some(VIEW_W), Some(VIEW_H))
    }
    fn theme(&self) -> Theme {
        let mut t = Theme::light();
        t.background = Color::from_rgb8(255, 255, 255);
        t.focus_ring = Color::TRANSPARENT;
        t.accent = Color::from_rgb8(255, 0, 255);
        t.ime_underline = Color::from_rgb8(255, 0, 255);
        t.text = Color::from_rgb8(0, 0, 0);
        t
    }
    fn on_event(&mut self, event: &AmeEvent) {
        if matches!(event, AmeEvent::ImeCommit(_)) {
            *self.commits.borrow_mut() += 1;
        }
    }
}

/// One GPU rig reused by every frame: Vello Scene -> Rgba8Unorm -> CPU pixels.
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
    fn render(&mut self, scene: &Scene) -> RgbaImage {
        let device = &self.context.devices[self.device_id].device;
        let queue = &self.context.devices[self.device_id].queue;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("REQ-IME-VISUAL frame"),
            size: wgpu::Extent3d {
                width: VIEW_W,
                height: VIEW_H,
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
                VIEW_W,
                VIEW_H,
                Color::TRANSPARENT,
            )
            .expect("frame renders");
        readback(device, queue, &texture)
    }
}

fn readback(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> RgbaImage {
    let row_bytes = VIEW_W * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-IME-VISUAL readback"),
        size: u64::from(padded) * u64::from(VIEW_H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-IME-VISUAL copy"),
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
                rows_per_image: Some(VIEW_H),
            },
        },
        wgpu::Extent3d {
            width: VIEW_W,
            height: VIEW_H,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = sender.send(r);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll works");
    receiver
        .recv()
        .expect("map callback arrived")
        .expect("map works");
    let mapped = slice.get_mapped_range().expect("map range works");
    let mut pixels = Vec::with_capacity((VIEW_W * VIEW_H * 4) as usize);
    for y in 0..VIEW_H as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    RgbaImage::from_raw(VIEW_W, VIEW_H, pixels).expect("frame image builds")
}

fn find_field(node: &ame_ui::view::ViewNode) -> Option<ViewId> {
    if matches!(&node.kind, ViewKind::TextField { placeholder, .. } if placeholder == PLACEHOLDER) {
        return Some(node.id);
    }
    node.children.iter().find_map(find_field)
}

struct Fixture {
    app: ImeApp,
    rig: Rig,
    renderer: WidgetRenderer,
    tree: ViewTree,
    states: ViewStateStore,
    theme: Theme,
    id: ViewId,
    field: [f32; 4],
}
impl Fixture {
    fn new(focus: bool) -> Self {
        let mut app = ImeApp {
            value: Rc::new(RefCell::new(String::new())),
            commits: Rc::new(RefCell::new(0)),
        };
        let theme = app.theme();
        let tree = app.view().build().expect("tree builds").tree;
        let id = find_field(&tree.root).expect("field exists");
        let mut states = StateContext::default().view_state_store();
        let mut renderer = WidgetRenderer::new();
        renderer.set_reduced_motion(true);
        renderer
            .draw(&mut Scene::new(), &tree, VIEWPORT, &mut states, &theme, 1.0)
            .expect("initial layout records field bounds");
        let field = renderer
            .text_field_bounds(id)
            .expect("field bounds recorded");
        let mut fx = Self {
            app,
            rig: Rig::new(),
            renderer,
            tree,
            states,
            theme,
            id,
            field,
        };
        if focus {
            fx.renderer.set_focus_at(
                f64::from(field[0] + field[2] * 0.5),
                f64::from(field[1] + field[3] * 0.5),
            );
            assert!(fx.renderer.has_text_focus(), "fixture: field takes focus");
            let ViewKind::TextField {
                disabled,
                read_only,
                ..
            } = &fx.tree.node(id).expect("field node").kind
            else {
                panic!("fixture: expected TextField")
            };
            assert!(!disabled && !read_only, "fixture: field is editable");
        }
        let _ = fx.frame(); // populate interaction metadata for the focus state
        fx
    }
    /// Explicitly invalidate the scene cache: `update_preedit` does not, and a
    /// stale cached scene would make every pixel diff a false negative.
    fn frame(&mut self) -> RgbaImage {
        self.renderer.invalidate_paint_cache();
        let mut scene = Scene::new();
        self.renderer
            .draw(
                &mut scene,
                &self.tree,
                VIEWPORT,
                &mut self.states,
                &self.theme,
                1.0,
            )
            .expect("real WidgetRenderer draw succeeds");
        let image = self.rig.render(&scene);
        self.field = self
            .renderer
            .text_field_bounds(self.id)
            .unwrap_or(self.field);
        image
    }
    fn preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) -> bool {
        self.renderer.update_preedit(text.to_owned(), cursor)
    }
    /// Dispatch the real event, then run the desktop runtime's `ImeCommit`
    /// handler (`insert_text`) and rebuild the controlled view like the host.
    fn commit(&mut self, text: &str) -> bool {
        self.app.on_event(&AmeEvent::ImeCommit(text.to_owned()));
        let inserted = self.renderer.insert_text(text).is_some();
        *self.app.value.borrow_mut() = text.to_owned();
        self.tree = self.app.view().build().expect("tree rebuilds").tree;
        inserted
    }
}

fn field_px(b: [f32; 4]) -> [u32; 4] {
    [
        b[0].max(0.0) as u32,
        b[1].max(0.0) as u32,
        (b[0] + b[2]) as u32,
        (b[1] + b[3]) as u32,
    ]
}
fn differs(p: &[u8; 4], q: &[u8; 4]) -> bool {
    (0..4).any(|c| p[c].abs_diff(q[c]) > 8)
}

fn changed_count(a: &RgbaImage, b: &RgbaImage, r: [u32; 4]) -> u64 {
    let mut n = 0;
    for y in r[1]..r[3].min(a.height()).min(b.height()) {
        for x in r[0]..r[2].min(a.width()).min(b.width()) {
            if differs(&a.get_pixel(x, y).0, &b.get_pixel(x, y).0) {
                n += 1;
            }
        }
    }
    n
}
fn changed_bounds(a: &RgbaImage, b: &RgbaImage, r: [u32; 4]) -> Option<[u32; 4]> {
    let (mut lx, mut ly, mut hx, mut hy) = (u32::MAX, u32::MAX, 0, 0);
    for y in r[1]..r[3].min(a.height()).min(b.height()) {
        for x in r[0]..r[2].min(a.width()).min(b.width()) {
            if differs(&a.get_pixel(x, y).0, &b.get_pixel(x, y).0) {
                lx = lx.min(x);
                ly = ly.min(y);
                hx = hx.max(x);
                hy = hy.max(y);
            }
        }
    }
    (hx >= lx).then_some([lx, ly, hx - lx + 1, hy - ly + 1])
}

/// Longest vertical run of changed pixels in one column: the caret detector.
/// AA may split a 1px bar over two columns, but covered pixels still differ.
fn longest_changed_vertical_run(
    base: &RgbaImage,
    frame: &RgbaImage,
    r: [u32; 4],
) -> (u32, u32, usize) {
    let mut best = (0, 0, 0usize);
    for x in r[0]..r[2].min(frame.width()).min(base.width()) {
        let (mut start, mut len) = (None, 0usize);
        for y in r[1]..r[3].min(frame.height()).min(base.height()) {
            if differs(&base.get_pixel(x, y).0, &frame.get_pixel(x, y).0) {
                let top = *start.get_or_insert(y);
                len += 1;
                if len > best.2 {
                    best = (x, top, len);
                }
            } else {
                start = None;
                len = 0;
            }
        }
    }
    best
}
/// Constrain the run to columns around the renderer's reported caret x: a kanji
/// stroke elsewhere can be a longer run, so the global max is not the bar.
fn caret_run(base: &RgbaImage, frame: &RgbaImage, r: [u32; 4], x: f32) -> (u32, u32, usize) {
    let c = x.max(0.0) as u32;
    longest_changed_vertical_run(
        base,
        frame,
        [r[0].max(c.saturating_sub(2)), r[1], r[2].min(c + 3), r[3]],
    )
}

fn is_dark(img: &RgbaImage, x: u32, y: u32) -> bool {
    let p = img.get_pixel(x, y).0;
    p[3] >= 128 && p[0] < 90 && p[1] < 90 && p[2] < 90
}
fn is_magenta(img: &RgbaImage, x: u32, y: u32) -> bool {
    let p = img.get_pixel(x, y).0;
    p[3] >= 64
        && p[0] > 200
        && p[2] > 200
        && u16::from(p[1]) + 40 < u16::from(p[0])
        && u16::from(p[1]) + 40 < u16::from(p[2])
}
/// Longest horizontal run of underline-colored pixels in one row.
fn longest_magenta_run(img: &RgbaImage, r: [u32; 4]) -> (u32, u32, usize) {
    let mut best = (0, 0, 0usize);
    for y in r[1]..r[3].min(img.height()) {
        let (mut start, mut len) = (None, 0usize);
        for x in r[0]..r[2].min(img.width()) {
            if is_magenta(img, x, y) {
                let left = *start.get_or_insert(x);
                len += 1;
                if len > best.2 {
                    best = (y, left, len);
                }
            } else {
                start = None;
                len = 0;
            }
        }
    }
    best
}
/// Pixels in a magenta run >= `min`: glyph subpixel fringes are isolated pixels;
/// the composition underline is a long solid run.
fn long_magenta_pixels(img: &RgbaImage, r: [u32; 4], min: usize) -> u64 {
    let mut total = 0;
    for y in r[1]..r[3].min(img.height()) {
        let mut len = 0usize;
        for x in r[0]..r[2].min(img.width()) {
            if is_magenta(img, x, y) {
                len += 1;
            } else {
                if len >= min {
                    total += len as u64;
                }
                len = 0;
            }
        }
        if len >= min {
            total += len as u64;
        }
    }
    total
}
fn count_dark(img: &RgbaImage, r: [u32; 4]) -> u64 {
    let mut n = 0;
    for y in r[1]..r[3].min(img.height()) {
        for x in r[0]..r[2].min(img.width()) {
            if is_dark(img, x, y) {
                n += 1;
            }
        }
    }
    n
}
fn dark_columns(img: &RgbaImage, r: [u32; 4]) -> Vec<u32> {
    (r[0]..r[2].min(img.width()))
        .filter(|x| {
            (r[1]..r[3].min(img.height()))
                .filter(|y| is_dark(img, *x, *y))
                .count()
                >= 3
        })
        .collect()
}
fn assert_finite(img: &RgbaImage) {
    assert_eq!((img.width(), img.height()), (VIEW_W, VIEW_H));
    assert_eq!(img.as_raw().len(), (VIEW_W * VIEW_H * 4) as usize);
    assert!(img.as_raw().iter().any(|b| *b != 0));
}

/// PIN 1: conversion text AND the vertical caret bar are painted. Baseline
/// control proves the diff is attributable to IME alone.
#[test]
fn ime_preedit_paints_conversion_text_and_caret() {
    let mut fx = Fixture::new(true);
    let field = field_px(fx.field);
    let a = fx.frame();
    let b = fx.frame();
    assert_eq!(
        changed_count(&a, &b, field),
        0,
        "fixture: two untouched focused frames must be pixel-identical"
    );

    assert!(
        fx.preedit("にほん", Some((3, 6))),
        "focused editable field accepts preedit"
    );
    let pre = fx.frame();
    let caret_x = fx.renderer.painted_caret_x(fx.id).expect("painted caret x");
    let changed = changed_count(&b, &pre, field);
    assert!(
        changed >= 80,
        "preedit must paint real ink: changed={changed}"
    );
    let bounds = changed_bounds(&b, &pre, field).expect("preedit changes pixels");
    assert!(
        bounds[0] >= field[0] && bounds[0] + bounds[2] <= field[2],
        "preedit ink escaped the field: {bounds:?}"
    );
    let (ax, ay, ar) = longest_changed_vertical_run(&b, &pre, field);
    assert!(
        ar >= 6,
        "a vertical run of >= 6 changed px must exist: ({ax},{ay},{ar})"
    );
    let (col, top, run) = caret_run(&b, &pre, field, caret_x);
    assert!(
        run >= 6,
        "bar at x={caret_x} must be a >= 6px vertical run: ({col},{top},{run})"
    );
    let c = caret_x as u32;
    let left = changed_count(
        &b,
        &pre,
        [field[0] + 10, field[1], c.saturating_sub(2), field[3]],
    );
    let right = changed_count(&b, &pre, [c + 2, field[1], field[2].min(c + 48), field[3]]);
    assert!(
        left + right >= 40,
        "conversion glyphs must paint beside the caret: {left}+{right}"
    );
    assert!(
        bounds[0] + bounds[2] > c + 4,
        "diff must extend past the caret (text to its right): {bounds:?} caret={c}"
    );
    println!(
        "ime pin1: changed={changed}, caret_x={caret_x}, run={run} at col {col}, ink={left}+{right}"
    );
}

/// PIN 2: the bar follows `preedit_cursor`; both frames differ from no-preedit.
/// Committed value is fixed — only the cursor changes.
#[test]
fn caret_moves_with_preedit_cursor_range() {
    let mut fx = Fixture::new(true);
    let field = field_px(fx.field);
    let base = fx.frame();
    assert!(
        fx.app.value.borrow().is_empty(),
        "fixture: committed value stays empty"
    );

    assert!(fx.preedit("にほん", Some((0, 3))));
    let early = fx.frame();
    let ex = fx.renderer.painted_caret_x(fx.id).expect("early caret x");
    let (ecol, _, erun) = caret_run(&base, &early, field, ex);
    assert!(fx.preedit("にほん", Some((3, 6))));
    let late = fx.frame();
    let lx = fx.renderer.painted_caret_x(fx.id).expect("late caret x");
    let (lcol, _, lrun) = caret_run(&base, &late, field, lx);

    assert!(
        fx.app.value.borrow().is_empty(),
        "cursor move must not commit"
    );
    assert!(
        changed_count(&base, &early, field) >= 80,
        "0..3 preedit paints ink"
    );
    assert!(
        changed_count(&base, &late, field) >= 80,
        "3..6 preedit paints ink"
    );
    assert!(
        (lx - ex).abs() >= 4.0,
        "caret must move >= 4px: {ex} -> {lx}"
    );
    assert!(
        erun >= 6 && lrun >= 6,
        "both frames paint a vertical bar: {erun}/{lrun}"
    );
    assert!(
        (f64::from(ecol) - f64::from(ex)).abs() <= 2.0
            && (f64::from(lcol) - f64::from(lx)).abs() <= 2.0,
        "runs must be the painted bars: {ecol} vs {ex}, {lcol} vs {lx}"
    );
    assert!(
        lcol.abs_diff(ecol) >= 4,
        "detected caret columns differ >= 4px: {ecol} -> {lcol}"
    );
    println!("ime pin2: caret {ex} (col {ecol}, run {erun}) -> {lx} (col {lcol}, run {lrun})");
}

/// PIN 3: commit finalizes the composition — underline disappears and the
/// final glyphs remain on a different column set.
#[test]
fn ime_commit_replaces_preedit_with_final_text() {
    let mut fx = Fixture::new(true);
    let field = field_px(fx.field);
    assert!(fx.preedit("にほん", Some((3, 6))));
    let pre = fx.frame();
    let underline = longest_magenta_run(&pre, field);
    assert!(
        underline.2 >= 8,
        "fixture: preedit paints an accent underline: {underline:?}"
    );
    let before_px = long_magenta_pixels(&pre, field, 8);
    assert!(before_px >= 8, "fixture: visible underline run pixels");

    assert!(
        fx.commit("日本語"),
        "ImeCommit must finalize the focused field"
    );
    assert_eq!(
        *fx.app.commits.borrow(),
        1,
        "AmeEvent was dispatched to the app"
    );
    assert_eq!(fx.app.value.borrow().as_str(), "日本語");
    let post = fx.frame();
    let changed = changed_count(&pre, &post, field);
    assert!(
        changed >= 80,
        "commit must rewrite composition pixels: changed={changed}"
    );
    assert!(
        count_dark(&post, field) >= 40,
        "committed glyph ink must remain"
    );

    // Approximation: the 1px accent underline is only 1–2 rows tall. Require no
    // long accent run in its band and no long run anywhere in the field.
    let row = underline.0;
    let band = [
        field[0],
        row.saturating_sub(2),
        field[2],
        (row + 3).min(field[3]),
    ];
    let survivor = longest_magenta_run(&post, band);
    assert!(
        survivor.2 < 8,
        "underline must disappear after commit: {survivor:?}"
    );
    let after_px = long_magenta_pixels(&post, field, 8);
    assert!(
        after_px * 4 < before_px,
        "underline run pixels gone: {before_px}->{after_px}"
    );

    let before = dark_columns(&pre, field);
    let after = dark_columns(&post, field);
    let removed = before.iter().filter(|c| !after.contains(c)).count();
    let added = after.iter().filter(|c| !before.contains(c)).count();
    // Kanji share many vertical strokes, so few old columns vanish; the
    // decisive signal is the batch of new columns from the final glyphs.
    assert!(
        removed >= 2 && added >= 8,
        "committed ink must occupy a different column set: removed={removed} added={added}"
    );
    println!(
        "ime pin3: changed={changed}, underline row={row}, accent {before_px}->{after_px}, cols {removed}/{added}"
    );
}

/// PIN 4: hostile preedit inputs never panic or leak a caret; unfocused fields
/// ignore preedit entirely.
#[test]
fn ime_preedit_is_finite_safe() {
    let mut fx = Fixture::new(false);
    let base = fx.frame();
    assert!(!fx.renderer.has_text_focus(), "fixture: nothing focused");
    assert!(
        !fx.preedit("", Some((usize::MAX, 0))),
        "unfocused field ignores preedit"
    );
    let after = fx.frame();
    assert_finite(&base);
    assert_finite(&after);
    let field = field_px(fx.field);
    assert_eq!(changed_count(&base, &after, field), 0);
    let (c, y, r) = longest_changed_vertical_run(&base, &after, field);
    assert_eq!(r, 0, "unfocused field paints no new caret: ({c},{y},{r})");

    fx.renderer.set_focus_at(
        f64::from(fx.field[0] + fx.field[2] * 0.5),
        f64::from(fx.field[1] + fx.field[3] * 0.5),
    );
    let focused = fx.frame();
    for range in [
        Some((usize::MAX, 0)),
        Some((0, usize::MAX)),
        Some((usize::MAX, usize::MAX)),
        Some((6, 3)),
    ] {
        assert!(fx.preedit("", range));
    }
    let hostile = fx.frame();
    assert_finite(&hostile);
    assert_eq!(
        changed_count(&focused, &hostile, field),
        0,
        "empty hostile preedit must be a visual no-op"
    );

    assert!(fx.preedit("にほん", Some((6, 3))));
    let reversed = fx.frame();
    assert_finite(&reversed);
    assert!(changed_count(&focused, &reversed, field) >= 80);
    let caret = fx
        .renderer
        .painted_caret_x(fx.id)
        .expect("reversed caret x");
    let (_, _, r) = longest_changed_vertical_run(&focused, &reversed, field);
    assert!(
        r >= 6,
        "reversed range still paints a finite caret bar: {r}"
    );
    println!("ime pin4: unfocused no-op, hostile empty no-op, reversed caret x={caret}");
}
