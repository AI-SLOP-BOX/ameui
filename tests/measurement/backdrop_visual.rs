//! Real-frosted-glass completion pin (REQ-273 / standard theme).
//!
//! Drives the **production two-pass backdrop-blur path** through
//! `UiTestHarness::capture_snapshot` (the same capture/composite sequence the
//! native window uses: `set_backdrop_skip_pass`, offscreen `render_scene_offscreen`,
//! `blur_panel_regions`, `set_backdrop_blur_images`, then the composite paint).
//! A tiny `View` tree puts a `View::backdrop_blur` panel over a known,
//! high-frequency, colorful checkerboard painted in a Canvas slot. The rig
//! renders offscreen and asserts on real RGBA8 pixels:
//!
//!  (a) the panel region is not blank — it carries the blurred backdrop's
//!      colour variation, not a single flat fallback fill;
//!  (b) the child text inside the panel is actually painted (ink appears only
//!      when the label is non-empty);
//!  (c) the checkerboard behind the panel is *smoothed* (edge energy collapses
//!      inside the panel vs the same region without the panel) while the
//!      checkerboard outside the panel is untouched — proving a real blur,
//!      not a global fade or a no-op;
//!  (d) hostile radii / tiny bounds stay finite and render without panic.
//!
//! Residual: this samples Ame's own scene only. Live desktop pixels behind a
//! real window are not sampled (the engine has no OS compositor readback).

use std::collections::HashSet;

use ame_ui::{
    app::{App, CanvasBounds, CanvasContext, Viewport},
    testing::UiTestHarness,
    theme::Theme,
    view::{Positioned, View, ViewId, ViewKind, ViewNode, ViewTree},
};
use image::RgbaImage;
use vello::{
    kurbo::{Affine, Rect},
    peniko::{Color, Fill},
};

const WIDTH: u32 = 200;
const HEIGHT: u32 = 140;
const CELL: f32 = 8.0;

const PANEL_X: u32 = 52;
const PANEL_Y: u32 = 34;
const PANEL_W: u32 = 96;
const PANEL_H: u32 = 80;

/// Same-sized strip above the panel, inside the painted canvas region. The
/// harness insets the root canvas by (24, 28), so the true top-left corner is
/// unpainted background and cannot serve as the high-frequency control.
const OUTSIDE: [u32; 4] = [32, 32, 110, 44];

#[derive(Clone)]
struct BackdropApp {
    radius: u32,
    panel: bool,
    label: &'static str,
    panel_size: Option<(u32, u32)>,
}

impl BackdropApp {
    fn new() -> Self {
        Self {
            radius: 8,
            panel: true,
            label: "FROSTED",
            panel_size: None,
        }
    }
}

impl App for BackdropApp {
    fn theme(&self) -> Theme {
        Theme::light()
    }

    fn view(&mut self) -> View {
        let mut layers = vec![View::canvas("checker").frame(Some(WIDTH), Some(HEIGHT))];
        if self.panel {
            let (pw, ph) = self.panel_size.unwrap_or((PANEL_W, PANEL_H));
            let child = View::VStack(vec![
                View::Text(self.label.into()).frame(Some(80), Some(20)),
                View::Text("second row".into()).frame(Some(80), Some(20)),
            ])
            .frame(Some(pw), Some(ph));
            layers.push(Positioned(
                Some(PANEL_Y),
                None,
                None,
                Some(PANEL_X),
                View::backdrop_blur(self.radius, child),
            ));
        }
        View::ZStack(layers).frame(Some(WIDTH), Some(HEIGHT))
    }

    fn draw_canvas(
        &mut self,
        canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: CanvasBounds,
        _context: &mut CanvasContext<'_>,
        _viewport: Viewport,
        _tree: &ViewTree,
    ) {
        if canvas_id != "checker" {
            return;
        }
        let cols = (bounds.width / CELL).ceil().max(1.0) as i32;
        let rows = (bounds.height / CELL).ceil().max(1.0) as i32;
        for j in 0..rows {
            for i in 0..cols {
                // Two position-dependent colours give a high-frequency
                // checkerboard (sharp edges) plus a slow gradient, so the
                // blurred crop stays non-flat while its edges smooth out.
                let (r, g, b) = if (i + j) % 2 == 0 {
                    (30 + i * 6, 30 + j * 6, 205)
                } else {
                    (220 - j * 6, 220 - i * 6, 35)
                };
                let x0 = bounds.x + i as f32 * CELL;
                let y0 = bounds.y + j as f32 * CELL;
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(r as u8, g as u8, b as u8, 255),
                    None,
                    &Rect::new(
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

fn harness(app: BackdropApp) -> UiTestHarness<BackdropApp> {
    UiTestHarness::new(
        app,
        Viewport {
            width: WIDTH,
            height: HEIGHT,
        },
    )
    .expect("harness builds")
}

fn find_kind(node: &ViewNode, want: fn(&ViewKind) -> bool) -> Option<ViewId> {
    if want(&node.kind) {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_kind(child, want))
}

fn blur_id(h: &UiTestHarness<BackdropApp>) -> ViewId {
    find_kind(&h.tree().root, |kind| {
        matches!(kind, ViewKind::BackdropBlur { .. })
    })
    .expect("tree contains a BackdropBlur node")
}

fn text_id(h: &UiTestHarness<BackdropApp>) -> ViewId {
    find_kind(&h.tree().root, |kind| matches!(kind, ViewKind::Text(_)))
        .expect("blur panel has a text child")
}

fn lowered_radius(h: &UiTestHarness<BackdropApp>) -> u32 {
    fn walk(node: &ViewNode) -> Option<u32> {
        if let ViewKind::BackdropBlur { radius } = node.kind {
            return Some(radius);
        }
        node.children.iter().find_map(walk)
    }
    walk(&h.tree().root).expect("BackdropBlur radius lowered")
}

/// Layout bounds as an analysis box `[x0, y0, x1, y1]` in physical pixels.
fn bounds_px(h: &UiTestHarness<BackdropApp>, id: ViewId) -> [u32; 4] {
    let b = h.layout_metrics(id).expect("node has layout bounds").bounds;
    let x0 = b[0].floor().max(0.0) as u32;
    let y0 = b[1].floor().max(0.0) as u32;
    [
        x0,
        y0,
        x0 + b[2].ceil().max(1.0) as u32,
        y0 + b[3].ceil().max(1.0) as u32,
    ]
}

/// A quiet strip at the bottom of a panel box, below both child text rows and
/// clear of the rounded corners.
fn inside_strip(panel: [u32; 4]) -> [u32; 4] {
    let height = panel[3] - panel[1];
    [
        panel[0] + 10,
        panel[3] - height / 3,
        panel[2] - 10,
        panel[3] - 3,
    ]
}

fn changed_in(a: &RgbaImage, b: &RgbaImage, box_: [u32; 4]) -> u64 {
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

fn luma(px: &image::Rgba<u8>) -> u32 {
    let [r, g, b, _] = px.0;
    (u32::from(r) * 2126 + u32::from(g) * 7152 + u32::from(b) * 722) / 10000
}

/// Sum of horizontal neighbour luma deltas — high for a sharp checkerboard,
/// near zero once the backdrop has been blurred.
fn edge_energy(img: &RgbaImage, box_: [u32; 4]) -> u64 {
    let [x0, y0, x1, y1] = box_;
    let mut sum = 0u64;
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.saturating_sub(1).min(img.width().saturating_sub(1)) {
            let a = luma(img.get_pixel(x, y));
            let b = luma(img.get_pixel(x + 1, y));
            sum += u64::from(a.abs_diff(b));
        }
    }
    sum
}

fn distinct_colours(img: &RgbaImage, box_: [u32; 4]) -> usize {
    let [x0, y0, x1, y1] = box_;
    let mut seen = HashSet::new();
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.min(img.width()) {
            let [r, g, b, _] = img.get_pixel(x, y).0;
            seen.insert((r >> 3, g >> 3, b >> 3));
        }
    }
    seen.len()
}

/// PIN (a): the panel composites the blurred backdrop, not a flat fallback.
#[test]
fn panel_region_is_painted_not_blank() {
    let mut h = harness(BackdropApp::new());
    let frame = h.capture_snapshot().expect("blur frame renders");
    let panel = bounds_px(&h, blur_id(&h));
    assert!(
        panel[2] - panel[0] >= PANEL_W && panel[3] - panel[1] >= PANEL_H,
        "panel laid out: {panel:?}"
    );
    let inside = inside_strip(panel);

    let colours = distinct_colours(&frame, inside);
    let energy = edge_energy(&frame, inside);
    assert!(
        colours >= 6,
        "blurred panel must retain backdrop colour variation, got {colours} buckets"
    );
    assert!(
        energy > 0,
        "blurred panel must not be a perfectly flat fallback fill"
    );
}

/// PIN (b): the child rows inside the panel really paint. Only the label text
/// changes between the two captures; the blurred backdrop behind it is identical.
#[test]
fn child_text_inside_panel_is_painted() {
    let mut labelled = harness(BackdropApp::new());
    let with_text = labelled.capture_snapshot().expect("labelled frame renders");
    let text_box = bounds_px(&labelled, text_id(&labelled));

    let mut blank = harness(BackdropApp {
        label: "",
        ..BackdropApp::new()
    });
    let without_text = blank.capture_snapshot().expect("blank frame renders");

    let changed = changed_in(&with_text, &without_text, text_box);
    assert!(
        changed >= 40,
        "child text must paint real ink in the blur panel: changed={changed}, box={text_box:?}"
    );

    // A quiet strip of the same panel (no text) is identical: the label change
    // cannot be leaking into the capture pass or the blurred image.
    let panel = bounds_px(&labelled, blur_id(&labelled));
    assert_eq!(
        changed_in(&with_text, &without_text, inside_strip(panel)),
        0,
        "backdrop blur must be identical regardless of child text"
    );
}

/// PIN (c): the checkerboard behind the panel is genuinely blurred, and only
/// inside the panel. Without the panel the same strip is a sharp checkerboard.
#[test]
fn backdrop_blur_smooths_only_the_panel_region() {
    let mut with = harness(BackdropApp::new());
    let blurred = with.capture_snapshot().expect("blurred frame renders");
    let panel = bounds_px(&with, blur_id(&with));
    let inside = inside_strip(panel);
    assert!(
        inside[0] >= panel[0]
            && inside[1] >= panel[1]
            && inside[2] <= panel[2]
            && inside[3] <= panel[3],
        "measurement strip must lie inside the panel: {inside:?} vs {panel:?}"
    );

    let mut without = harness(BackdropApp {
        panel: false,
        ..BackdropApp::new()
    });
    let raw = without.capture_snapshot().expect("raw frame renders");

    let inside_blurred = edge_energy(&blurred, inside);
    let inside_raw = edge_energy(&raw, inside);
    assert!(
        inside_raw >= 1_000,
        "control checkerboard must be high frequency: {inside_raw}"
    );
    assert!(
        inside_blurred * 3 < inside_raw,
        "panel must smooth the checkerboard: blurred={inside_blurred}, raw={inside_raw}"
    );

    // Outside the panel the two frames must match: no global fade / no-op blur.
    let outside_blurred = edge_energy(&blurred, OUTSIDE);
    let outside_raw = edge_energy(&raw, OUTSIDE);
    assert!(
        outside_raw >= 10_000,
        "outside control strip must be high frequency: {outside_raw}"
    );
    assert_eq!(
        changed_in(&blurred, &raw, OUTSIDE),
        0,
        "backdrop blur must not touch pixels outside the panel"
    );
    let _ = (outside_blurred, outside_raw);
}

/// PIN (d): hostile radii and tiny bounds stay finite and render without panic.
/// The view builder clamps radii into `1..=128` before any blur math runs.
#[test]
fn hostile_radius_and_bounds_are_finite_safe() {
    for radius in [0, 1, 128, 129, u32::MAX] {
        let mut h = harness(BackdropApp {
            radius,
            ..BackdropApp::new()
        });
        let r = lowered_radius(&h);
        assert!(
            (1..=128).contains(&r),
            "radius {radius} must clamp, got {r}"
        );
        let frame = h
            .capture_snapshot()
            .unwrap_or_else(|e| panic!("radius {radius}: {e}"));
        assert_eq!(frame.dimensions(), (WIDTH, HEIGHT));
        // A very large radius legitimately blurs the quiet strip to near-uniform;
        // assert the panel still paints (blurred fill + child ink), not that it
        // stays high-contrast.
        let panel = bounds_px(&h, blur_id(&h));
        assert!(
            distinct_colours(&frame, panel) >= 2,
            "radius {radius} must still paint a blurred panel"
        );
    }

    let mut tiny = harness(BackdropApp {
        panel_size: Some((1, 1)),
        ..BackdropApp::new()
    });
    let frame = tiny.capture_snapshot().expect("tiny panel renders");
    assert_eq!(frame.dimensions(), (WIDTH, HEIGHT));
    // u8 pixels cannot be NaN; a successful readback with a full-size frame and
    // an opaque background is the finite-safe guarantee for hostile bounds.
    assert!(
        frame.pixels().all(|p| p.0[3] == 255),
        "tiny panel must keep the frame opaque and finite"
    );
}
