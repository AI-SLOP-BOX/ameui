//! REQ-TRANSLUCENT-CARD completion pins — real alpha compositing, offscreen.
//!
//! Accepting `#RRGGBBAA` in `card_hover_color` was necessary but NOT sufficient:
//! the card border used to be filled as a whole rounded rect *behind* the inset
//! background, leaving an opaque plate that swallowed the translucency. These
//! pins drive the production renderer over a bright checkerboard and prove the
//! alpha reaches the backdrop (opaque hides it, alpha blends it, border blends,
//! hostile tokens fail closed, full alpha matches 6-digit).
//!
//! Residual: this proves alpha compositing inside Ame's own scene; sampling
//! live OS-desktop pixels behind a real window remains a separate concern.

use ame_ui::{
    app::{App, CanvasBounds, CanvasContext, Viewport},
    testing::UiTestHarness,
    theme::Theme,
    view::{Positioned, View, ViewId, ViewKind, ViewNode},
};
use image::RgbaImage;
use vello::{
    kurbo::{Affine, Rect},
    peniko::{Color, Fill},
};

const WIDTH: u32 = 200;
const HEIGHT: u32 = 140;
const CELL: f32 = 8.0;
const CARD_X: u32 = 52;
const CARD_Y: u32 = 34;
const CARD_W: u32 = 96;
const CARD_H: u32 = 80;
const RADIUS: f32 = 8.0;

/// Opaque fill used for the card interior in the border/alpha probes.
const FILL: &str = "#101820";
const RED: (u8, u8, u8) = (235, 40, 40);
const BLUE: (u8, u8, u8) = (40, 40, 235);

#[derive(Clone)]
struct CardApp {
    fill: Option<String>,
    border: Option<String>,
    show_card: bool,
}

impl CardApp {
    fn solid(fill: &str, border: &str) -> Self {
        Self {
            fill: Some(fill.to_owned()),
            border: Some(border.to_owned()),
            show_card: true,
        }
    }
    /// No explicit tokens: both colours fall back to the opaque theme surface.
    fn fallback() -> Self {
        Self {
            fill: None,
            border: None,
            show_card: true,
        }
    }
    /// Bare checkerboard, used to measure the unchanged backdrop mean.
    fn raw() -> Self {
        Self {
            fill: None,
            border: None,
            show_card: false,
        }
    }
}

impl App for CardApp {
    fn theme(&self) -> Theme {
        Theme::light()
    }

    fn view(&mut self) -> View {
        let mut layers = vec![View::canvas("checker").frame(Some(WIDTH), Some(HEIGHT))];
        if self.show_card {
            let card = View::surface_styled(
                vec![],
                self.fill.clone(),
                self.border.clone(),
                Some(RADIUS),
                Some(true),
            )
            .frame(Some(CARD_W), Some(CARD_H));
            layers.push(Positioned(Some(CARD_Y), None, None, Some(CARD_X), card));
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
        _tree: &ame_ui::view::ViewTree,
    ) {
        if canvas_id != "checker" {
            return;
        }
        let cols = (bounds.width / CELL).ceil().max(1.0) as i32;
        let rows = (bounds.height / CELL).ceil().max(1.0) as i32;
        for j in 0..rows {
            for i in 0..cols {
                let (r, g, b) = if (i + j) % 2 == 0 { RED } else { BLUE };
                let x0 = bounds.x + i as f32 * CELL;
                let y0 = bounds.y + j as f32 * CELL;
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(r, g, b, 255),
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

fn capture(app: CardApp) -> (UiTestHarness<CardApp>, RgbaImage) {
    let mut h = UiTestHarness::new(
        app,
        Viewport {
            width: WIDTH,
            height: HEIGHT,
        },
    )
    .expect("harness builds");
    let frame = h.capture_snapshot().expect("offscreen frame renders");
    (h, frame)
}

fn card_id(h: &UiTestHarness<CardApp>) -> ViewId {
    fn walk(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::CardStyled { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(walk)
    }
    walk(&h.tree().root).expect("surface lowers to CardStyled")
}

fn bounds_px(h: &UiTestHarness<CardApp>, id: ViewId) -> [u32; 4] {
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

/// Interior rectangle, clear of the 1px rim and the rounded corners.
fn interior(panel: [u32; 4], pad: u32) -> [u32; 4] {
    [
        panel[0] + pad,
        panel[1] + pad,
        panel[2] - pad,
        panel[3] - pad,
    ]
}

/// The 1px top rim band, away from the corners.
fn top_band(panel: [u32; 4]) -> [u32; 4] {
    [panel[0] + 16, panel[1], panel[2] - 16, panel[1] + 1]
}

fn mean_rgb(img: &RgbaImage, box_: [u32; 4]) -> [f64; 3] {
    let [x0, y0, x1, y1] = box_;
    let (mut r, mut g, mut b, mut n) = (0f64, 0f64, 0f64, 0u64);
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.min(img.width()) {
            let px = img.get_pixel(x, y).0;
            r += f64::from(px[0]);
            g += f64::from(px[1]);
            b += f64::from(px[2]);
            n += 1;
        }
    }
    assert!(n > 0, "analysis box must be non-empty: {box_:?}");
    [r / n as f64, g / n as f64, b / n as f64]
}

fn distinct_colours(img: &RgbaImage, box_: [u32; 4]) -> usize {
    use std::collections::HashSet;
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

/// Sum of horizontal neighbour luma deltas: high for the sharp checkerboard,
/// zero for a flat opaque fill.
fn edge_energy(img: &RgbaImage, box_: [u32; 4]) -> u64 {
    let [x0, y0, x1, y1] = box_;
    let luma = |p: &image::Rgba<u8>| {
        let [r, g, b, _] = p.0;
        (u32::from(r) * 2126 + u32::from(g) * 7152 + u32::from(b) * 722) / 10000
    };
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

/// PIN (1): an opaque fill hides the backdrop; a 50%-alpha fill keeps its
/// high-frequency structure and shifts the mean colour toward the card ink.
#[test]
fn opaque_fill_hides_backdrop_translucent_fill_retains_it() {
    let (h_opaque, opaque) = capture(CardApp::solid(FILL, FILL));
    let panel = bounds_px(&h_opaque, card_id(&h_opaque));
    assert!(
        panel[2] - panel[0] >= CARD_W && panel[3] - panel[1] >= CARD_H,
        "card laid out: {panel:?}"
    );
    let inside = interior(panel, 16);

    let (_, translucent) = capture(CardApp::solid("#10182080", FILL));
    let o_mean = mean_rgb(&opaque, inside);
    let t_mean = mean_rgb(&translucent, inside);
    let o_energy = edge_energy(&opaque, inside);
    let t_energy = edge_energy(&translucent, inside);
    eprintln!(
        "fill box={inside:?} opaque mean={o_mean:?} energy={o_energy}; \
         50% mean={t_mean:?} energy={t_energy}"
    );

    assert_eq!(o_energy, 0, "opaque fill must be flat: {o_energy}");
    assert_eq!(
        distinct_colours(&opaque, inside),
        1,
        "opaque fill must be one colour"
    );
    assert!(
        t_energy >= 1_000,
        "translucent fill must retain checkerboard edges: {t_energy}"
    );
    assert!(
        distinct_colours(&translucent, inside) >= 2,
        "translucent region must not be flat"
    );
    assert!(
        (o_mean[0] - t_mean[0]).abs() > 20.0,
        "50% alpha must visibly shift the mean colour: opaque={o_mean:?} translucent={t_mean:?}"
    );
}

/// PIN (2): the alpha byte drives a monotonic source-over blend against the
/// measured backdrop mean. A parser or paint path that dropped alpha would
/// make every frame equal to the opaque ink.
#[test]
fn alpha_byte_drives_monotonic_source_over_blend() {
    // Geometry from a card-bearing harness; the raw frame has no CardStyled.
    let (h_card, _) = capture(CardApp::solid(FILL, FILL));
    let inside = interior(bounds_px(&h_card, card_id(&h_card)), 16);
    let (_, raw) = capture(CardApp::raw());
    let backdrop = mean_rgb(&raw, inside);
    let ink = [16.0_f64, 24.0, 32.0];

    let mut means = Vec::new();
    for (token, alpha) in [
        ("#10182000", 0u32),
        ("#10182020", 32),
        ("#10182040", 64),
        ("#10182080", 128),
        ("#101820ff", 255),
    ] {
        let (_, frame) = capture(CardApp::solid(token, FILL));
        let mean = mean_rgb(&frame, inside);
        let a = alpha as f64 / 255.0;
        let expected = [0, 1, 2].map(|c| a * ink[c] + (1.0 - a) * backdrop[c]);
        eprintln!("{token} measured={mean:?} source-over={expected:?}");
        for c in 0..3 {
            assert!(
                (mean[c] - expected[c]).abs() <= 16.0,
                "{token} channel {c}: measured {:.1} vs source-over {:.1}",
                mean[c],
                expected[c]
            );
        }
        means.push(mean);
    }
    for c in 0..3 {
        for pair in means.windows(2) {
            assert!(
                pair[0][c] >= pair[1][c],
                "higher alpha must move channel {c} toward the ink: {means:?}"
            );
        }
    }
}

/// PIN (3): an 8-digit border colour blends with the backdrop instead of
/// painting an opaque rim. The card interior is opaque black in both frames,
/// so only the 1px rim band can differ.
#[test]
fn eight_digit_border_blends_instead_of_painting_opaque() {
    let (h_opaque, opaque) = capture(CardApp::solid("#000000", "#ff0000"));
    let band = top_band(bounds_px(&h_opaque, card_id(&h_opaque)));

    let (_, translucent) = capture(CardApp::solid("#000000", "#ff000080"));
    let o_mean = mean_rgb(&opaque, band);
    let t_mean = mean_rgb(&translucent, band);
    let o_energy = edge_energy(&opaque, band);
    let t_energy = edge_energy(&translucent, band);
    eprintln!(
        "border band={band:?} opaque mean={o_mean:?} energy={o_energy}; \
         translucent mean={t_mean:?} energy={t_energy}"
    );

    assert!(
        changed_in(&opaque, &translucent, band) >= 20,
        "border alpha must repaint the rim"
    );
    assert_eq!(o_energy, 0, "opaque rim must be flat: {o_energy}");
    assert!(
        t_energy > 0,
        "translucent rim must retain backdrop structure: {t_energy}"
    );
    assert_eq!(
        distinct_colours(&opaque, band),
        1,
        "opaque rim is one colour"
    );
    assert!(
        distinct_colours(&translucent, band) >= 2,
        "translucent rim blends the checkerboard"
    );
}

/// PIN (4): 7-digit, 9-digit, non-hex, empty and malformed-prefix tokens all
/// fail closed to the opaque fallback and never panic.
#[test]
fn hostile_colour_tokens_fall_back_to_opaque_without_panic() {
    let (h_fallback, fallback) = capture(CardApp::fallback());
    let inside = interior(bounds_px(&h_fallback, card_id(&h_fallback)), 16);
    let f_mean = mean_rgb(&fallback, inside);
    assert_eq!(
        edge_energy(&fallback, inside),
        0,
        "fallback surface must be opaque"
    );

    for bad in ["#1122338", "#112233800", "#11223g", "", "##112233", "#"] {
        let (_, frame) = capture(CardApp::solid(bad, bad));
        let mean = mean_rgb(&frame, inside);
        eprintln!("hostile {bad:?} mean={mean:?} fallback={f_mean:?}");
        assert_eq!(
            changed_in(&fallback, &frame, inside),
            0,
            "hostile token {bad:?} must equal the opaque fallback"
        );
        assert_eq!(
            edge_energy(&frame, inside),
            0,
            "hostile token {bad:?} must stay opaque"
        );
    }
}

/// PIN (5): an explicit full-alpha token is pixel-identical to the original
/// 6-digit form, so adding alpha support does not change existing panels.
#[test]
fn full_alpha_eight_digit_equals_six_digit() {
    let (_, six) = capture(CardApp::solid(FILL, FILL));
    let (_, full) = capture(CardApp::solid("#101820ff", "#101820ff"));
    let changed = changed_in(&six, &full, [0, 0, WIDTH, HEIGHT]);
    eprintln!("#101820 vs #101820ff changed pixels = {changed}");
    assert_eq!(
        changed, 0,
        "full-alpha 8-digit must match the 6-digit opaque paint"
    );
}
