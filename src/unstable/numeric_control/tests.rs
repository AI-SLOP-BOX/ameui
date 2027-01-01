use super::*;

const HZ: UnitSpec = UnitSpec::new("Hz", 2, Formatter::Fixed);
const DB: UnitSpec = UnitSpec::new("dB", 1, Formatter::Fixed);

fn log_hz(value: f64) -> NumericValue {
    NumericValue::new(value, 20.0, 20_000.0, 1_000.0, ValueScale::Log, 100.0, 1.0)
}

/// PIN (REQ-544): a log scale is geometric, not linear. The midpoint of a
/// 20..20000 decade-span is sqrt(20*20000), and normalize/denormalize are
/// inverses. A linear implementation fails every fractional pin here.
#[test]
fn log_mapping_is_geometric_and_inverts() {
    let lo = 20.0;
    let hi = 20_000.0;
    assert_eq!(normalize(lo, lo, hi, ValueScale::Log), 0.0);
    assert_eq!(normalize(hi, lo, hi, ValueScale::Log), 1.0);
    let third = normalize(2_000.0, lo, hi, ValueScale::Log);
    assert!(
        (third - 2.0 / 3.0).abs() < 1e-12,
        "2000 Hz sits 2/3 up a 20..20000 log track, got {}",
        third
    );

    assert_eq!(denormalize(0.0, lo, hi, ValueScale::Log), lo);
    assert_eq!(denormalize(1.0, lo, hi, ValueScale::Log), hi);
    let midpoint = denormalize(0.5, lo, hi, ValueScale::Log);
    assert!(
        (midpoint - 632.4555320336759).abs() < 1e-9,
        "log midpoint must be geometric mean, got {}",
        midpoint
    );
    for v in [20.0, 100.0, 440.0, 1_000.0, 5_000.0, 20_000.0] {
        let round = denormalize(
            normalize(v, lo, hi, ValueScale::Log),
            lo,
            hi,
            ValueScale::Log,
        );
        assert!((round - v).abs() < 1e-9 * v, "log round-trip for {}", v);
    }
    // Linear and curve scales keep their distinct shapes.
    assert_eq!(normalize(5.0, 0.0, 10.0, ValueScale::Linear), 0.5);
    assert_eq!(denormalize(0.25, 0.0, 10.0, ValueScale::Linear), 2.5);
    let curve = ValueScale::curve(2.0);
    let curved = normalize(5.0, 0.0, 10.0, curve);
    assert!((curved - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    assert_eq!(denormalize(0.5, 0.0, 10.0, curve), 2.5);
}

/// PIN (REQ-544): the SAME value model produces the right Hz display string
/// and survives a parse round-trip. Slider (normalized) and text (parsed)
/// paths converge on one stored value and one readout.
#[test]
fn hz_log_scale_display_and_parse_round_trip() {
    let via_text = log_hz(2_000.0);
    assert_eq!(via_text.to_display(&HZ), "2000.00 Hz");

    let mut parsed = log_hz(1_000.0);
    assert_eq!(parsed.from_display("2000.00 Hz", &HZ).unwrap(), 2_000.0);
    assert_eq!(parsed.to_display(&HZ), "2000.00 Hz");
    assert_eq!(parsed.value(), via_text.value());

    // Symbol-less and grouped edits are accepted too.
    let mut bare = log_hz(1_000.0);
    assert_eq!(bare.from_display("2000", &HZ).unwrap(), 2_000.0);
    let mut grouped = log_hz(1_000.0);
    assert_eq!(grouped.from_display("2,000.00 Hz", &HZ).unwrap(), 2_000.0);

    // The knob/slider path on a log track lands on the same value: 2/3 of
    // the way from 20 to 20000 is 2000 Hz.
    let mut via_knob = log_hz(1_000.0);
    via_knob.set_normalized(2.0 / 3.0);
    assert!((via_knob.value() - 2_000.0).abs() < 1e-9);
    assert_eq!(via_knob.to_display(&HZ), via_text.to_display(&HZ));
}

/// PIN (REQ-544): dB uses the same model. A positive log range round-trips
/// on the log scale, and a realistic negative range round-trips linearly —
/// shared code, different units and scales.
#[test]
fn db_display_and_parse_round_trip() {
    let mut log_db = NumericValue::new(12.5, 1.0, 60.0, 6.0, ValueScale::Log, 1.0, 0.1);
    assert_eq!(log_db.to_display(&DB), "12.5 dB");
    assert_eq!(log_db.from_display("12.5 dB", &DB).unwrap(), 12.5);
    assert_eq!(log_db.to_display(&DB), "12.5 dB");

    let mut linear_db = NumericValue::new(-6.0, -60.0, 6.0, 0.0, ValueScale::Linear, 1.0, 0.1);
    assert_eq!(linear_db.to_display(&DB), "-6.0 dB");
    assert_eq!(linear_db.from_display("-6.0 dB", &DB).unwrap(), -6.0);
    assert_eq!(linear_db.to_display(&DB), "-6.0 dB");
    // Negative values still map to a valid track position.
    let t = linear_db.normalized();
    assert!((t - 54.0 / 66.0).abs() < 1e-12);
}

/// PIN (REQ-544): fine-tune moves by exactly the configured step, and by
/// exactly the configured fine step while a modifier is held. Clamping at
/// the bounds is exact as well.
#[test]
fn fine_tune_uses_configured_steps() {
    let mut value = log_hz(1_000.0);
    assert_eq!(value.step(), 100.0);
    assert_eq!(value.fine_step(), 1.0);

    assert_eq!(value.fine_tune(1, false), 1_100.0);
    assert_eq!(value.fine_tune(-1, false), 1_000.0);
    assert_eq!(value.fine_tune(1, true), 1_001.0);
    assert_eq!(value.fine_tune(-5, true), 996.0);

    value.set_value(19_950.0);
    assert_eq!(value.fine_tune(1, false), 20_000.0, "clamp at max");
    value.set_value(20.5);
    assert_eq!(value.fine_tune(-1, true), 20.0, "clamp at min");

    // A missing step disables tuning, and a missing fine step inherits
    // the normal step (no silent zero-motion modifier).
    let mut no_step = NumericValue::new(5.0, 0.0, 10.0, 5.0, ValueScale::Linear, 0.0, 0.0);
    assert_eq!(no_step.fine_tune(3, false), 5.0);
    let mut inherited = NumericValue::new(5.0, 0.0, 10.0, 5.0, ValueScale::Linear, 0.5, 0.0);
    assert_eq!(inherited.fine_step(), 0.5);
    assert_eq!(inherited.fine_tune(1, true), 5.5);
}

/// PIN (REQ-544): double-click reset restores the default and flips the
/// `is_default` flag back on; tuning it away flips the flag off.
#[test]
fn reset_restores_default() {
    let mut value = log_hz(2_000.0);
    assert!(!value.is_default());
    assert_eq!(value.reset(), 1_000.0);
    assert_eq!(value.value(), 1_000.0);
    assert!(value.is_default());
    value.fine_tune(1, true);
    assert!(!value.is_default());
    value.reset();
    assert_eq!(value.to_display(&HZ), "1000.00 Hz");
}

/// PIN (REQ-544): malformed edits are rejected without corrupting the
/// value, and non-finite host input sanitizes to default / min.
#[test]
fn invalid_edits_and_non_finite_input_are_safe() {
    let mut value = log_hz(1_000.0);
    assert_eq!(value.from_display("", &HZ), Err(ParseError::Empty));
    assert_eq!(
        value.from_display("bogus", &HZ),
        Err(ParseError::InvalidNumber)
    );
    assert_eq!(
        value.from_display("1000 kHz", &HZ),
        Err(ParseError::SymbolMismatch)
    );
    assert_eq!(
        value.from_display("NaN Hz", &HZ),
        Err(ParseError::NonFinite)
    );
    assert_eq!(value.value(), 1_000.0, "failed edits must not mutate");

    assert_eq!(value.set_value(f64::NAN), 1_000.0);
    assert_eq!(value.set_value(f64::INFINITY), 1_000.0);
    assert_eq!(value.set_normalized(f64::NAN), 20.0, "NaN maps to min");
    assert_eq!(value.set_normalized(5.0), 20_000.0, "overshoot clamps");
    assert!(value.normalized().is_finite());
}

/// PIN (REQ-544): the alternate formatter strategies round-trip through
/// the very parser they feed, including exponent and grouped forms.
#[test]
fn scientific_and_grouped_formatters_round_trip() {
    let sci = UnitSpec::new("Hz", 2, Formatter::Scientific);
    let mut value = NumericValue::new(1_230.0, 20.0, 20_000.0, 1_000.0, ValueScale::Log, 1.0, 1.0);
    let shown = value.to_display(&sci);
    assert_eq!(shown, "1.23e3 Hz");
    assert_eq!(value.from_display(&shown, &sci).unwrap(), 1_230.0);

    let grouped = UnitSpec::new("Hz", 2, Formatter::Grouped);
    let mut value = NumericValue::new(
        12_345.67,
        0.0,
        20_000.0,
        1_000.0,
        ValueScale::Linear,
        1.0,
        1.0,
    );
    let shown = value.to_display(&grouped);
    assert_eq!(shown, "12,345.67 Hz");
    assert_eq!(value.from_display(&shown, &grouped).unwrap(), 12_345.67);
}

#[test]
fn parse_display_handles_multibyte_utf8_before_ascii_unit_suffix() {
    let unit = UnitSpec::fixed("Hz", 2);
    let mut value = <NumericValue as Default>::default();
    assert_eq!(
        value.from_display("100°C", &unit),
        Err(ParseError::SymbolMismatch)
    );
    assert_eq!(
        value.from_display("50あa", &unit),
        Err(ParseError::SymbolMismatch)
    );
}

#[test]
fn curve_scale_wide_finite_domain_does_not_overflow() {
    let scale = ValueScale::Curve { exponent: 2.0 };
    let (lo, hi) = (-1e308, 1e308);
    let mid = denormalize(0.5, lo, hi, scale);
    assert!(mid.is_finite(), "wide finite curve domain must stay finite");
    assert!(
        (normalize(mid, lo, hi, scale) - 0.5).abs() < 1e-12,
        "curve normalize/denormalize must round-trip across a wide finite domain"
    );
}
