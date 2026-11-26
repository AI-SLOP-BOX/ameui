//! REQ-default-squircle completion pin.
//!
//! Two offscreen frames differ in exactly one way: the surface is a plain
//! `View::Card` (which now paints a subtle G2-continuous corner by default) or
//! a `CardStyled` with an explicit `corner_smoothing: 0.0` (the circular
//! control). Radius, colors, size, theme and viewport are identical. The pin
//! first checks the two nodes lowered as intended, then compares corner
//! pixels: the default-smoothed corner must fill measurably more of the corner
//! box than the circular control while the flat interior stays identical.
//!
//! Neutering the default (plain Card back to `0.0`) makes both frames
//! byte-identical and trips every assertion below.

use super::*;

use ame_ui::testing::compare_snapshots;
use ame_ui::view::ViewId;

/// Mirrors `DEFAULT_CARD_CORNER_SMOOTHING` in the paint path by contract. The
/// pixel assertions, not this constant, decide whether the pin passes.
const DEFAULT_SMOOTHING: f32 = 0.35;
const RADIUS: f64 = 36.0;
const FRAME: (u32, u32) = (180, 150);
const VIEW: Viewport = Viewport {
    width: 220,
    height: 190,
};

/// High-contrast palette: an un-filled corner pixel reads as the black canvas,
/// a filled one as the white card surface. Both frames share this theme, so
/// any difference is attributable to the corner path alone.
fn themed() -> Theme {
    let mut theme = Theme::light();
    theme.panel_radius = RADIUS;
    theme.background = vello::peniko::Color::from_rgb8(0, 0, 0);
    theme.surface = vello::peniko::Color::from_rgb8(255, 255, 255);
    theme.surface_border = vello::peniko::Color::from_rgb8(128, 128, 128);
    theme
}

struct PlainCardApp;

impl App for PlainCardApp {
    fn theme(&self) -> Theme {
        themed()
    }

    fn view(&mut self) -> View {
        View::Card(vec![]).frame(Some(FRAME.0), Some(FRAME.1))
    }
}

struct CircularControlApp;

impl App for CircularControlApp {
    fn theme(&self) -> Theme {
        themed()
    }

    fn view(&mut self) -> View {
        // Explicit radius + smoothing 0.0 reproduces the old circular corner
        // with the same colors and size as the plain Card above.
        View::card_smoothed(vec![], Some(RADIUS as f32), 0.0)
            .frame(Some(FRAME.0), Some(FRAME.1))
    }
}

struct ExplicitSmoothApp;

impl App for ExplicitSmoothApp {
    fn theme(&self) -> Theme {
        themed()
    }

    fn view(&mut self) -> View {
        // The same factor, stated explicitly, must match the plain Card's
        // default paint exactly.
        View::card_smoothed(vec![], Some(RADIUS as f32), DEFAULT_SMOOTHING)
            .frame(Some(FRAME.0), Some(FRAME.1))
    }
}

fn find_cards(node: &ViewNode, out: &mut Vec<(ViewId, bool)>) {
    match &node.kind {
        ViewKind::Card => out.push((node.id, true)),
        ViewKind::CardStyled { .. } => out.push((node.id, false)),
        _ => {}
    }
    for child in &node.children {
        find_cards(child, out);
    }
}

/// `(radius, corner_smoothing)` carried by the first CardStyled in the tree.
fn control_options(node: &ViewNode) -> Option<(Option<f32>, Option<f32>)> {
    if let ViewKind::CardStyled {
        radius,
        corner_smoothing,
        ..
    } = &node.kind
    {
        return Some((*radius, *corner_smoothing));
    }
    node.children.iter().find_map(control_options)
}

fn luminance(pixel: &image::Rgba<u8>) -> f64 {
    let [r, g, b, _] = pixel.0;
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

/// Pixels in a corner box whose largest channel delta exceeds `threshold`.
fn changed_in_box(
    base: &image::RgbaImage,
    other: &image::RgbaImage,
    left: u32,
    top: u32,
    size: u32,
    threshold: u8,
) -> u64 {
    let mut changed = 0;
    for y in top..top + size {
        for x in left..left + size {
            let a = base.get_pixel(x, y).0;
            let b = other.get_pixel(x, y).0;
            if (0..4).any(|channel| a[channel].abs_diff(b[channel]) > threshold) {
                changed += 1;
            }
        }
    }
    changed
}

/// Bright (card-surface) pixels in a corner box. A squircle corner pulls the
/// fill closer to the rectangle corner, so it must outnumber the circular one.
fn bright_in_box(image: &image::RgbaImage, left: u32, top: u32, size: u32) -> u64 {
    let mut bright = 0;
    for y in top..top + size {
        for x in left..left + size {
            if luminance(image.get_pixel(x, y)) > 128.0 {
                bright += 1;
            }
        }
    }
    bright
}

/// PIN (default squircle): the plain Card's corner differs from an otherwise
/// identical circular control, and the change is confined to the corners.
#[test]
fn default_card_corner_is_smoothed_vs_circular_control() {
    let mut plain = UiTestHarness::new(PlainCardApp, VIEW).expect("plain harness builds");
    let mut control = UiTestHarness::new(CircularControlApp, VIEW).expect("control harness builds");

    let mut cards = Vec::new();
    find_cards(&plain.tree().root, &mut cards);
    assert!(
        cards.iter().any(|(_, is_plain)| *is_plain),
        "smoothed frame must lower to a plain ViewKind::Card"
    );
    assert_eq!(
        control_options(&control.tree().root),
        Some((Some(RADIUS as f32), Some(0.0))),
        "circular control must keep the same radius with explicit smoothing 0.0"
    );

    let smoothed_frame = plain.capture_snapshot().expect("plain card renders");
    let circular_frame = control.capture_snapshot().expect("control renders");

    let card_id = cards
        .iter()
        .find(|(_, is_plain)| *is_plain)
        .map(|(id, _)| *id)
        .expect("plain card id");
    let bounds = plain.layout_metrics(card_id).expect("card layout").bounds;
    assert_eq!(bounds[2], FRAME.0 as f32, "card width matches frame");
    assert_eq!(bounds[3], FRAME.1 as f32, "card height matches frame");
    let left = bounds[0] as u32;
    let top = bounds[1] as u32;
    let corner = RADIUS as u32 + 6;

    let diff = compare_snapshots(&circular_frame, &smoothed_frame, 8).expect("snapshot statistics");
    assert!(
        diff.changed_pixels >= 20,
        "default smoothing must repaint the plain card: changed={} total={}",
        diff.changed_pixels,
        diff.total_pixels
    );

    let corner_changed = changed_in_box(&circular_frame, &smoothed_frame, left, top, corner, 8);
    assert!(
        corner_changed >= 12,
        "top-left corner must differ between default-smoothed and circular: \
         changed={corner_changed}, whole frame={}",
        diff.changed_pixels
    );

    let circular_bright = bright_in_box(&circular_frame, left, top, corner);
    let smoothed_bright = bright_in_box(&smoothed_frame, left, top, corner);
    assert!(
        smoothed_bright >= circular_bright + 8,
        "the G2 corner must fill more of the corner box: \
         circular={circular_bright}, smoothed={smoothed_bright}"
    );

    // The difference is a localized shape change, not a global repaint.
    let interior_changed = changed_in_box(
        &circular_frame,
        &smoothed_frame,
        left + corner + 4,
        top + corner + 4,
        24,
        8,
    );
    assert_eq!(
        interior_changed, 0,
        "corner smoothing must not repaint the flat card interior"
    );
}

/// PIN (explicit override): stating the same factor explicitly reproduces the
/// plain Card's default paint. This keeps the new default from clobbering
/// `CardStyled.corner_smoothing`.
#[test]
fn explicit_corner_smoothing_still_overrides_default() {
    let mut plain = UiTestHarness::new(PlainCardApp, VIEW).expect("plain harness builds");
    let mut explicit = UiTestHarness::new(ExplicitSmoothApp, VIEW).expect("explicit harness builds");

    assert_eq!(
        control_options(&explicit.tree().root),
        Some((Some(RADIUS as f32), Some(DEFAULT_SMOOTHING))),
        "explicit smoothing must survive lowering"
    );

    let smoothed_frame = plain.capture_snapshot().expect("plain card renders");
    let explicit_frame = explicit.capture_snapshot().expect("explicit card renders");
    let diff = compare_snapshots(&smoothed_frame, &explicit_frame, 8).expect("snapshot statistics");
    assert_eq!(
        diff.changed_pixels, 0,
        "explicit {DEFAULT_SMOOTHING} must match the plain Card default exactly"
    );
}
