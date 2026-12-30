use super::*;

use ame_ui::view::{CrossAlignment, StackAxis, TextSpan, TextSpanStyle};

/// REQ-442: a baseline-aligned row must land differently sized text on one
/// baseline. The two children differ only in font size, so the reported
/// baseline must coincide once the paint-time correction is applied.
struct BaselineProbe;

impl App for BaselineProbe {
    fn view(&mut self) -> View {
        View::AlignedStack {
            axis: StackAxis::Horizontal,
            spacing: 12,
            align_items: CrossAlignment::Baseline,
            children: vec![
                View::TextSized {
                    text: "60".to_owned(),
                    size: 60,
                    role: ame_ui::view::TextRole::Body,
                    line_height: None,
                    decoration: None,
                    text_overflow: None,
                    max_lines: None,
                    color: None,
                },
                View::TextSized {
                    text: "fps".to_owned(),
                    size: 14,
                    role: ame_ui::view::TextRole::Caption,
                    line_height: None,
                    decoration: None,
                    text_overflow: None,
                    max_lines: None,
                    color: None,
                },
            ],
        }
        .frame(Some(320), Some(140))
    }
}

/// PIN (REQ-442): the 60-unit and 14-unit runs share one modelled baseline Y
/// in `measurement_report`, which is derived from their *painted* bounds.
///
/// Removing the baseline correction leaves Taffy's bottom-edge alignment: the
/// small run's painted top drops by `(60 - 14) * 1.35`, so the two reported
/// baselines differ by about 24 px and this assertion fails.
#[test]
fn differently_sized_text_shares_one_baseline() {
    let mut harness = UiTestHarness::new(
        BaselineProbe,
        Viewport {
            width: 400,
            height: 200,
        },
    )
    .expect("harness builds");
    let report = harness.measurement_report().expect("measurement report");

    let measured: Vec<(String, f32)> = report
        .nodes
        .iter()
        .filter_map(|node| {
            node.text_baseline
                .map(|baseline| (node.label.clone().unwrap_or_default(), baseline))
        })
        .collect();
    assert_eq!(
        measured.len(),
        2,
        "both text leaves must expose a baseline: {measured:?}"
    );
    let delta = (measured[0].1 - measured[1].1).abs();
    assert!(
        delta <= 0.01,
        "baseline-aligned text must share a baseline: {measured:?} (delta {delta})"
    );
}

struct TnumProbe {
    text: String,
    spacing: i16,
    feature: Option<&'static str>,
}

impl App for TnumProbe {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Markdown(vec![TextSpan {
            text: self.text.clone(),
            style: TextSpanStyle::Plain,
            role: None,
            target: None,
            // A controlled per-glyph spacing makes the two raw widths differ
            // on *any* font, including a monospace CI font. The tnum path must
            // normalize it away for an all-digit run.
            letter_spacing: Some(self.spacing),
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: self.feature.map(str::to_owned),
            color: None,
        }])])
        .frame(Some(480), Some(120))
    }
}

fn painted_text_width(text: &str, spacing: i16, feature: Option<&'static str>) -> f32 {
    let mut harness = UiTestHarness::new(
        TnumProbe {
            text: text.to_owned(),
            spacing,
            feature,
        },
        Viewport {
            width: 480,
            height: 120,
        },
    )
    .expect("harness builds");
    let report = harness.measurement_report().expect("measurement report");
    report
        .nodes
        .iter()
        .find(|node| node.label.as_deref() == Some(text))
        .and_then(|node| node.geometry)
        .map(|geometry| geometry.bounds[2])
        .unwrap_or_else(|| panic!("painted text node `{text}` is missing"))
}

/// PIN (REQ-442): with `font_feature: "tnum"`, `"111"` and `"888"` have equal
/// painted width even though their un-normalized runs differ.
///
/// The first assertion proves the fixture is discriminating: without the tnum
/// width normalization the second assertion sees the same ~27 px gap as the
/// first pair and fails. Removing the `font_feature` field from the span or
/// the check in `tabular_display_width` has the same effect.
#[test]
fn tnum_makes_111_and_888_equal_width() {
    let plain_ones = painted_text_width("111", 0, None);
    let plain_eights = painted_text_width("888", 9, None);
    assert!(
        (plain_eights - plain_ones).abs() > 1.0,
        "fixture raw widths must differ: 111={plain_ones}, 888={plain_eights}"
    );

    let tnum_ones = painted_text_width("111", 0, Some("tnum"));
    let tnum_eights = painted_text_width("888", 9, Some("tnum"));
    assert!(
        (tnum_ones - tnum_eights).abs() <= 0.01,
        "tnum must equalize digit advances: 111={tnum_ones}, 888={tnum_eights}"
    );
}
