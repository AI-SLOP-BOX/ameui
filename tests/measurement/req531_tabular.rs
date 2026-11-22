//! REQ-531 measurement pins — tabular figures and cap-height alignment.
//!
//! These re-pin the two discriminating properties of the pure module through
//! its public API, alongside the crate's other measurement checks:
//!
//! * proportional digits make equal-length numeric runs differ in width, while
//!   `tabular_numbers: true` collapses them to one fixed advance;
//! * an icon centred on a Japanese run's cap band differs from naive line-box
//!   centring, and applying `baseline_delta` lands two runs on one baseline.

use ame_ui::tabular_align::{FontVerticalMetrics, TabularText, VerticalAlign};

/// A deliberately proportional advance model (`1` narrow, `8` wide). The
/// fixture is only discriminating because these differ.
fn proportional_advance(glyph: char) -> f32 {
    match glyph {
        '1' => 0.5,
        '8' => 0.62,
        '.' => 0.3,
        _ => 0.6,
    }
}

/// PIN (REQ-531): `tabular_numbers: true` makes `111` and `888` exactly equal
/// in width, while the same runs under the proportional policy differ. Removing
/// the per-digit normalization lets the ~0.36 gap through and fails this test.
#[test]
fn req531_tabular_numbers_equalize_digit_widths() {
    let advance = 0.6f32;
    let proportional = TabularText::proportional();
    let raw_ones = proportional.width("111", proportional_advance, advance);
    let raw_eights = proportional.width("888", proportional_advance, advance);
    assert!(
        (raw_eights - raw_ones).abs() > 0.1,
        "fixture must be discriminating: {raw_ones} vs {raw_eights}"
    );

    let tabular = TabularText::tabular();
    let ones = tabular.width("111", proportional_advance, advance);
    let eights = tabular.width("888", proportional_advance, advance);
    assert!(
        (ones - eights).abs() <= 1e-4,
        "tabular figures must equalize digit advances: {ones} vs {eights}"
    );
    assert!((ones - 3.0 * advance).abs() <= 1e-4, "expected 3 * advance");

    // Size/date cells with the same shape share a canonical key under the
    // tabular policy, which is what keeps their columns aligned.
    assert_eq!(
        tabular.canonical_key("38.7 KB"),
        tabular.canonical_key("24.0 KB")
    );
}

/// PIN (REQ-531): cap-band centring of an icon beside Japanese text differs
/// from line-box centring, and metric-derived baselines of mixed-size runs
/// coincide once `baseline_delta` is applied.
#[test]
fn req531_cap_height_aligns_icons_and_baselines() {
    let lhf = 1.35f32;
    let text = VerticalAlign::new(20.0, FontVerticalMetrics::japanese());
    let line_height = text.font_size * lhf;
    let icon_height = 20.0f32;

    let cap_top = text.icon_top_for_cap_center(line_height, icon_height);
    let box_top = (line_height - icon_height) * 0.5;
    assert!(
        (cap_top - box_top).abs() > 0.5,
        "cap-centring must differ from naive box-centring: {cap_top} vs {box_top}"
    );
    assert!(
        (cap_top + icon_height * 0.5 - text.cap_center(line_height)).abs() <= 1e-4,
        "icon centre must meet the text cap-band centre"
    );

    let small = VerticalAlign::new(14.0, FontVerticalMetrics::japanese());
    let delta = text.baseline_delta(line_height, small, small.font_size * lhf);
    assert!(
        (small.baseline_offset(small.font_size * lhf) + delta - text.baseline_offset(line_height))
            .abs()
            <= 1e-4,
        "baseline delta must land both runs on one baseline"
    );
}
