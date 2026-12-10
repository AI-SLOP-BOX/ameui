//! REQ-TEXT-TRACKING completion pins — sub-pixel letter spacing that actually
//! reaches the shaper.
//!
//! AmeUI historically expressed tracking only in whole logical pixels
//! (`TextSpan.letter_spacing: Option<i16>`), which cannot represent Linear's
//! -0.05px..-0.6px ramp. This slice pins the new `letter_spacing_milli` field
//! (1/1000 logical px), its deterministic ramp helper, serde compatibility with
//! `deny_unknown_fields`, whole-pixel priority, and — offscreen — that two
//! otherwise identical text frames rasterize to different pixel widths.

use super::*;
use ame_ui::view::{TextSpan, TextSpanStyle, tracking_for_font_size};

const FRAME_W: u32 = 800;
const FRAME_H: u32 = 72;
/// 32 wide glyphs: at the default body size the run stays on one line inside
/// FRAME_W, and 0.6px/glyph tracking moves its right edge by ~19px.
const GLYPHS: usize = 32;

fn probe_text() -> String {
    "W".repeat(GLYPHS)
}

fn span(milli: Option<i16>, whole: Option<i16>) -> TextSpan {
    TextSpan {
        text: probe_text(),
        style: TextSpanStyle::Plain,
        role: None,
        target: None,
        letter_spacing: whole,
        letter_spacing_milli: milli,
        font_family: None,
        font_scale_per_mille: None,
        font_feature: None,
        color: None,
    }
}

struct TrackingProbe {
    span: TextSpan,
}

impl App for TrackingProbe {
    fn view(&mut self) -> View {
        View::Markdown(vec![self.span.clone()]).frame(Some(FRAME_W), Some(FRAME_H))
    }
}

fn harness(span: TextSpan) -> UiTestHarness<TrackingProbe> {
    UiTestHarness::new(
        TrackingProbe { span },
        Viewport {
            width: FRAME_W,
            height: FRAME_H,
        },
    )
    .expect("harness builds")
}

/// Painted text width from the public measurement report (no GPU needed).
fn reported_width(span: TextSpan) -> f32 {
    let text = span.text.clone();
    let mut harness = harness(span);
    let report = harness.measurement_report().expect("measurement report");
    report
        .nodes
        .iter()
        .find(|node| node.label.as_deref() == Some(text.as_str()))
        .and_then(|node| node.geometry)
        .map(|geometry| geometry.bounds[2])
        .unwrap_or_else(|| panic!("painted text node `{text}` is missing"))
}

/// Rightmost inked column of an offscreen frame. The harness paints onto the
/// theme background, so "ink" means "differs from the corner background".
fn ink_width(image: &image::RgbaImage) -> u32 {
    let background = image.get_pixel(0, 0).0;
    let mut max_x = 0u32;
    for y in 0..image.height() {
        for x in 0..image.width() {
            let pixel = image.get_pixel(x, y).0;
            if (0..3).any(|channel| pixel[channel].abs_diff(background[channel]) > 8) {
                max_x = max_x.max(x);
            }
        }
    }
    assert!(
        max_x > 0,
        "probe text must paint ink into the offscreen frame"
    );
    max_x + 1
}

fn offscreen_ink_width(span: TextSpan) -> u32 {
    let mut harness = harness(span);
    let image = harness.capture_snapshot().expect("offscreen frame renders");
    ink_width(&image)
}

/// PIN (a): the helper reproduces Linear's headline/body/eyebrow anchors and
/// clamps hostile input instead of feeding NaN or out-of-range sizes to the
/// shaper. Non-finite input resolves to the zero-tracking tier.
#[test]
fn tracking_helper_matches_linear_table_and_clamps_hostile_values() {
    assert_eq!(tracking_for_font_size(80.0), -3000); // -3.0px display-xl
    assert_eq!(tracking_for_font_size(28.0), -600); // -0.6px headline
    assert_eq!(tracking_for_font_size(16.0), -50); // -0.05px body
    assert_eq!(tracking_for_font_size(13.0), 400); // +0.4px eyebrow
    assert_eq!(tracking_for_font_size(56.0), -1800);
    assert_eq!(tracking_for_font_size(40.0), -1000);
    assert_eq!(tracking_for_font_size(22.0), -400);
    assert_eq!(tracking_for_font_size(20.0), -200);
    assert_eq!(tracking_for_font_size(18.0), -100);

    assert_eq!(tracking_for_font_size(-100.0), 0); // clamped to 12px
    assert_eq!(tracking_for_font_size(0.0), 0);
    assert_eq!(tracking_for_font_size(1000.0), -3000); // clamped to 80px
    assert_eq!(tracking_for_font_size(f32::NAN), 0);
    assert_eq!(tracking_for_font_size(f32::INFINITY), 0);
    assert_eq!(tracking_for_font_size(f32::NEG_INFINITY), 0);
}

/// PIN (b): the new optional field round-trips through serde, is skipped when
/// absent (matching the existing field's style), and `deny_unknown_fields`
/// still rejects foreign keys now that both tracking fields coexist.
#[test]
fn milli_tracking_survives_serde_roundtrip() {
    let tracked = span(Some(-600), None);
    let json = serde_json::to_string(&tracked).expect("span serializes");
    assert!(
        json.contains("\"letter_spacing_milli\":-600"),
        "json: {json}"
    );
    assert!(
        !json.contains("\"letter_spacing\":"),
        "absent whole px must be skipped: {json}"
    );
    let back: TextSpan = serde_json::from_str(&json).expect("span deserializes");
    assert_eq!(back, tracked);

    let plain = span(None, None);
    let plain_json = serde_json::to_string(&plain).expect("plain span serializes");
    assert!(!plain_json.contains("letter_spacing"), "json: {plain_json}");
    let plain_back: TextSpan = serde_json::from_str(&plain_json).expect("plain span deserializes");
    assert_eq!(plain_back, plain);

    let unknown = r#"{"text":"x","letter_spacing_milli":-50,"bogus":1}"#;
    assert!(
        serde_json::from_str::<TextSpan>(unknown).is_err(),
        "deny_unknown_fields must survive the added field"
    );
}

/// PIN (c): when both fields are set, whole-pixel tracking wins. The control
/// pair proves the fixture is discriminating: milli-only really is narrower.
#[test]
fn whole_pixel_tracking_takes_priority_over_milli() {
    let both = reported_width(span(Some(-600), Some(2)));
    let whole_only = reported_width(span(None, Some(2)));
    assert!(
        (both - whole_only).abs() <= 0.5,
        "whole px must win when both are set: both={both}, whole_only={whole_only}"
    );

    let milli_only = reported_width(span(Some(-600), None));
    assert!(
        (whole_only - milli_only).abs() > 8.0,
        "fixture must discriminate milli tracking: whole_only={whole_only}, milli_only={milli_only}"
    );
}

/// PIN (d): the ramp tightens monotonically across display/body sizes and
/// stays at zero for small body-sm/caption/button tiers.
#[test]
fn tracking_ramp_is_monotonic_and_zero_at_body_sm() {
    let sizes = [16.0f32, 18.0, 20.0, 22.0, 28.0, 40.0, 56.0, 80.0];
    let values: Vec<i16> = sizes
        .iter()
        .map(|&size| tracking_for_font_size(size))
        .collect();
    for pair in values.windows(2) {
        assert!(
            pair[0] > pair[1],
            "larger type must track more negatively: {sizes:?} -> {values:?}"
        );
    }
    assert_eq!(tracking_for_font_size(14.0), 0); // body-sm
    assert_eq!(tracking_for_font_size(12.0), 0);
    // The eyebrow is a taxonomy exception, intentionally positive and outside
    // the monotonic display/body segment above.
    assert!(tracking_for_font_size(13.0) > 0);
}

/// PIN (e): the two spans differ only in milli tracking, yet their offscreen
/// rasters have different right edges. This proves the value reaches the
/// shaper (and that the cache key splits the two spans) rather than merely
/// existing in the model.
#[test]
fn milli_tracking_changes_offscreen_pixel_width() {
    let zero = offscreen_ink_width(span(Some(0), None));
    let tight = offscreen_ink_width(span(Some(-600), None));
    assert!(
        zero > tight + 4,
        "0px vs -0.6px tracking must change raster width: zero={zero}, tight={tight}"
    );
}

/// PIN (f): a fractional tracking value that is not one of the named anchors
/// still resolves deterministically between its neighbours.
#[test]
fn tracking_between_anchors_is_deterministic() {
    let a = tracking_for_font_size(34.0);
    assert_eq!(a, tracking_for_font_size(34.0));
    assert!(a <= tracking_for_font_size(28.0));
    assert!(a >= tracking_for_font_size(40.0));
    // Midpoint between 28 (-0.6px) and 40 (-1.0px) is -0.8px = -800 milli.
    assert_eq!(a, -800);
}
