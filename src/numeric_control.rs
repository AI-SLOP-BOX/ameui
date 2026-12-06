//! REQ-544: a shared, pure numeric value model for linear / log / curve
//! controls with units, precision and format/parse round-tripping.
//!
//! The same [`NumericValue`] backs a slider, a rotary knob and a text field:
//! the slider/knob drive [`NumericValue::set_normalized`] (a `0.0..=1.0` track
//! position), the text field drives [`NumericValue::from_display`], and both
//! read back through [`NumericValue::to_display`]. No widget, event, DSL or
//! paint wiring lives here — this is the `std`-only algorithm slice whose pins
//! are consumed by the tests at the bottom of this file.
//!
//! Two interaction affordances from the request are modelled explicitly:
//!
//! - [`NumericValue::fine_tune`] applies a configured step (or a smaller
//!   configured `fine_step` while a modifier key is held).
//! - [`NumericValue::reset`] restores the configured default — the pure half
//!   of a double-click-to-reset gesture.
//!
//! Every public entry point sanitizes non-finite input so NaN / infinity can
//! never leak into a display string, a normalized position or stored state.

use std::fmt;

/// Cap applied to `UnitSpec::precision` so a hostile precision cannot produce
/// runaway format strings.
const MAX_PRECISION: usize = 12;

/// How a normalized `0.0..=1.0` track position maps onto an absolute value.
///
/// The log mapping is base-independent (`ln` ratios cancel the base), which is
/// why [`ValueScale::Log`] carries no base field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ValueScale {
    /// `value = min + t * (max - min)`.
    Linear,
    /// `value = min * (max / min).powf(t)`. Requires `min > 0`; an invalid
    /// (non-positive) log domain falls back to a linear mapping so callers
    /// always get a finite result.
    Log,
    /// `value = min + (max - min) * t.powf(exponent)`. `exponent == 1.0` is
    /// exactly [`ValueScale::Linear`]; `exponent < 1` biases toward `min`,
    /// `exponent > 1` biases toward `max`. A non-positive / non-finite
    /// exponent falls back to `1.0` (linear).
    Curve { exponent: f64 },
}

impl ValueScale {
    /// Convenience constructor for a curve scale.
    pub fn curve(exponent: f64) -> Self {
        ValueScale::Curve { exponent }
    }
}

impl Default for ValueScale {
    fn default() -> Self {
        ValueScale::Linear
    }
}

/// Strategy used by [`UnitSpec::format`] to render the numeric part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formatter {
    /// Fixed-point with the spec's precision, e.g. `1000.00 Hz`.
    Fixed,
    /// Scientific notation, e.g. `1.00e3 Hz`.
    Scientific,
    /// Fixed-point with thousands grouping, e.g. `12,345.67 Hz`.
    Grouped,
}

impl Default for Formatter {
    fn default() -> Self {
        Formatter::Fixed
    }
}

/// Display metadata shared by every view of one value: unit symbol, decimal
/// precision and a formatter strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitSpec {
    /// Suffix appended after a single space, e.g. `"Hz"`, `"dB"`, `"ms"`.
    /// An empty symbol renders a bare number.
    pub symbol: &'static str,
    /// Number of fractional digits. Clamped to [`MAX_PRECISION`] when used.
    pub precision: usize,
    /// How to lay out the numeric part.
    pub formatter: Formatter,
}

impl UnitSpec {
    /// Creates a unit spec. `precision` is kept as passed here and clamped at
    /// format time so callers can inspect what they supplied.
    pub const fn new(symbol: &'static str, precision: usize, formatter: Formatter) -> Self {
        Self {
            symbol,
            precision,
            formatter,
        }
    }

    /// A plain fixed-point spec with the given symbol and precision.
    pub const fn fixed(symbol: &'static str, precision: usize) -> Self {
        Self::new(symbol, precision, Formatter::Fixed)
    }

    /// Formats `value` exactly as [`NumericValue::to_display`] would.
    pub fn format(&self, value: f64) -> String {
        // A non-finite value is a host bug; render the spec's zero rather than
        // leaking "NaN"/"inf" into an editable text field.
        let value = if value.is_finite() { value } else { 0.0 };
        let precision = self.precision.min(MAX_PRECISION);
        let mut out = match self.formatter {
            Formatter::Fixed => format!("{:.*}", precision, value),
            Formatter::Scientific => format!("{:.*e}", precision, value),
            Formatter::Grouped => group_fixed(value, precision),
        };
        if !self.symbol.is_empty() {
            out.push(' ');
            out.push_str(self.symbol);
        }
        out
    }
}

impl Default for UnitSpec {
    fn default() -> Self {
        Self {
            symbol: "",
            precision: 2,
            formatter: Formatter::Fixed,
        }
    }
}

/// Why [`NumericValue::from_display`] rejected an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// Nothing but whitespace was supplied.
    Empty,
    /// The text is not a number (and does not carry this spec's symbol).
    InvalidNumber,
    /// The numeric part parsed to NaN or infinity.
    NonFinite,
    /// A trailing unit token was present but did not match `UnitSpec::symbol`.
    SymbolMismatch,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            ParseError::Empty => "empty numeric input",
            ParseError::InvalidNumber => "not a number",
            ParseError::NonFinite => "non-finite number",
            ParseError::SymbolMismatch => "unit symbol does not match",
        };
        f.write_str(text)
    }
}

impl std::error::Error for ParseError {}

/// One value shared by every control view (slider, knob, text).
///
/// The absolute value is the source of truth; normalized positions and display
/// strings are derived from it. `min`/`max` are always stored ordered and
/// finite, and `value`/`default` are clamped into that range at construction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumericValue {
    value: f64,
    min: f64,
    max: f64,
    default: f64,
    scale: ValueScale,
    step: f64,
    fine_step: f64,
}

impl NumericValue {
    /// Creates a value model. Invalid ranges are repaired (`min`/`max` are
    /// ordered and sanitized), and the initial value / default are clamped.
    /// A non-positive or non-finite `fine_step` falls back to `step`.
    pub fn new(
        value: f64,
        min: f64,
        max: f64,
        default: f64,
        scale: ValueScale,
        step: f64,
        fine_step: f64,
    ) -> Self {
        let (min, max) = ordered(min, max);
        let step = if step.is_finite() && step > 0.0 {
            step
        } else {
            0.0
        };
        let fine_step = if fine_step.is_finite() && fine_step > 0.0 {
            fine_step
        } else {
            step
        };
        let mut this = Self {
            value: min,
            min,
            max,
            default: min,
            scale,
            step,
            fine_step,
        };
        this.default = clamp_finite(default, min, max).unwrap_or(min);
        this.value = clamp_finite(value, min, max).unwrap_or(this.default);
        this
    }

    /// Current absolute value.
    pub fn value(&self) -> f64 {
        self.value
    }

    /// Sanitized lower bound.
    pub fn min(&self) -> f64 {
        self.min
    }

    /// Sanitized upper bound.
    pub fn max(&self) -> f64 {
        self.max
    }

    /// Clamped reset target (double-click value).
    pub fn default(&self) -> f64 {
        self.default
    }

    /// Active scale.
    pub fn scale(&self) -> ValueScale {
        self.scale
    }

    /// Step used by [`Self::fine_tune`] without a modifier.
    pub fn step(&self) -> f64 {
        self.step
    }

    /// Step used by [`Self::fine_tune`] with a modifier.
    pub fn fine_step(&self) -> f64 {
        self.fine_step
    }

    /// Sets the absolute value, clamping to `min..=max`. A non-finite input
    /// restores the default. Returns the stored value.
    pub fn set_value(&mut self, value: f64) -> f64 {
        self.value = clamp_finite(value, self.min, self.max).unwrap_or(self.default);
        self.value
    }

    /// Absolute value mapped to a `0.0..=1.0` track position via `scale`.
    pub fn normalized(&self) -> f64 {
        normalize(self.value, self.min, self.max, self.scale)
    }

    /// Sets the absolute value from a `0.0..=1.0` track position (slider /
    /// knob path) and returns the stored value. Out-of-range positions clamp.
    pub fn set_normalized(&mut self, t: f64) -> f64 {
        let value = denormalize(t, self.min, self.max, self.scale);
        self.set_value(value)
    }

    /// Renders the current value through `unit` (text-field readout).
    pub fn to_display(&self, unit: &UnitSpec) -> String {
        unit.format(self.value)
    }

    /// Parses a user edit (symbol optional; thousands separators accepted),
    /// then stores the result. A parse error leaves the value untouched.
    pub fn from_display(&mut self, text: &str, unit: &UnitSpec) -> Result<f64, ParseError> {
        let parsed = parse_display(text, unit)?;
        Ok(self.set_value(parsed))
    }

    /// Steps the value by `steps * step`, or `steps * fine_step` when a
    /// modifier key is held. Negative `steps` move toward `min`; the result is
    /// clamped and quantized to the step grid so repeated nudges do not drift.
    /// A configured step of `0` makes this a no-op.
    pub fn fine_tune(&mut self, steps: i32, modifier: bool) -> f64 {
        let step = if modifier { self.fine_step } else { self.step };
        if step <= 0.0 || !step.is_finite() {
            return self.value;
        }
        let delta = (steps as f64) * step;
        let candidate = quantize(self.value + delta, step);
        self.set_value(candidate)
    }

    /// Restores the configured default (the pure half of double-click-reset).
    pub fn reset(&mut self) -> f64 {
        self.set_value(self.default)
    }

    /// Whether the current value equals the default within a tiny tolerance.
    pub fn is_default(&self) -> bool {
        (self.value - self.default).abs() <= 1e-9 * self.default.abs().max(1.0)
    }
}

impl Default for NumericValue {
    fn default() -> Self {
        Self::new(0.0, 0.0, 1.0, 0.0, ValueScale::Linear, 0.0, 0.0)
    }
}

/// Maps an absolute `value` to `0.0..=1.0` under `scale`.
///
/// The log branch uses the ratio of natural logs, so the mapping is identical
/// for every base: the midpoint of `20..20000` is `sqrt(20 * 20000)`, not the
/// arithmetic midpoint. Invalid log domains fall back to linear.
pub fn normalize(value: f64, min: f64, max: f64, scale: ValueScale) -> f64 {
    let (min, max) = ordered(min, max);
    let value = if value.is_finite() { value } else { min };
    if !(max > min) {
        return 0.0;
    }
    match scale {
        ValueScale::Linear => clamp01((value - min) / (max - min)),
        ValueScale::Log => {
            if min > 0.0 && value > 0.0 {
                let span = (max / min).ln();
                if span.is_finite() && span > 0.0 {
                    return clamp01((value / min).ln() / span);
                }
            }
            clamp01((value - min) / (max - min))
        }
        ValueScale::Curve { exponent } => {
            let exponent = valid_exponent(exponent);
            let frac = clamp01((value - min) / (max - min));
            let t = frac.powf(1.0 / exponent);
            if t.is_finite() { t } else { 0.0 }
        }
    }
}

/// Inverse of [`normalize`]: maps `0.0..=1.0` to an absolute value under
/// `scale`, clamped to `min..=max` and always finite.
pub fn denormalize(t: f64, min: f64, max: f64, scale: ValueScale) -> f64 {
    let (min, max) = ordered(min, max);
    let t = clamp01(t);
    if !(max > min) {
        return min;
    }
    let value = match scale {
        ValueScale::Linear => min + t * (max - min),
        ValueScale::Log => {
            if min > 0.0 {
                min * (max / min).powf(t)
            } else {
                min + t * (max - min)
            }
        }
        ValueScale::Curve { exponent } => {
            let exponent = valid_exponent(exponent);
            min + (max - min) * t.powf(exponent)
        }
    };
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        min
    }
}

/// Parses a display string into a finite number without touching any state.
/// The symbol is optional; a *different* trailing unit token is rejected.
fn parse_display(text: &str, unit: &UnitSpec) -> Result<f64, ParseError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ParseError::Empty);
    }
    // Thousands separators are an output of `Formatter::Grouped`, so accept
    // them on input for every formatter.
    let cleaned: String = trimmed.chars().filter(|c| *c != ',').collect();

    if let Ok(value) = cleaned.parse::<f64>() {
        return finite(value).ok_or(ParseError::NonFinite);
    }
    if !unit.symbol.is_empty() && cleaned.ends_with(unit.symbol) {
        let head = cleaned[..cleaned.len() - unit.symbol.len()].trim();
        if let Ok(value) = head.parse::<f64>() {
            return finite(value).ok_or(ParseError::NonFinite);
        }
    }
    // Diagnose a mismatched unit such as "1000 kHz" typed into a Hz field.
    // Only treat a trailing token as a unit when something numeric precedes
    // it, so garbage like "abc" stays a plain InvalidNumber.
    let without_ws = cleaned.trim_end();
    let tail_start = without_ws
        .char_indices()
        .rfind(|(_, c)| !c.is_ascii_alphabetic())
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    if tail_start > 0 && &without_ws[tail_start..] != unit.symbol {
        return Err(ParseError::SymbolMismatch);
    }
    Err(ParseError::InvalidNumber)
}

fn finite(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

fn valid_exponent(exponent: f64) -> f64 {
    if exponent.is_finite() && exponent > 0.0 {
        exponent
    } else {
        1.0
    }
}

fn ordered(min: f64, max: f64) -> (f64, f64) {
    let min = if min.is_finite() { min } else { 0.0 };
    let max = if max.is_finite() { max } else { min };
    if min <= max { (min, max) } else { (max, min) }
}

fn clamp01(value: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

fn clamp_finite(value: f64, min: f64, max: f64) -> Option<f64> {
    let (lo, hi) = ordered(min, max);
    finite(value).map(|v| v.clamp(lo, hi))
}

/// Rounds `value` to the nearest multiple of `step` to cancel float drift
/// (`0.1 + 0.2`-style) during repeated fine-tuning.
fn quantize(value: f64, step: f64) -> f64 {
    let inv = 1.0 / step;
    if !inv.is_finite() {
        return value;
    }
    let snapped = (value * inv).round() / inv;
    if snapped.is_finite() { snapped } else { value }
}

/// Fixed-point formatting with commas inserted every three integer digits.
fn group_fixed(value: f64, precision: usize) -> String {
    let raw = format!("{:.*}", precision, value);
    let (sign, digits) = match raw.as_str() {
        rest if rest.starts_with('-') => ("-", &rest[1..]),
        rest => ("", rest),
    };
    let (int_part, frac_part) = match digits.find('.') {
        Some(i) => (&digits[..i], Some(&digits[i..])),
        None => (digits, None),
    };
    let mut out = String::with_capacity(raw.len() + 4);
    out.push_str(sign);
    let n = int_part.len();
    for (i, byte) in int_part.bytes().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(byte as char);
    }
    if let Some(frac) = frac_part {
        out.push_str(frac);
    }
    out
}

#[cfg(test)]
mod tests {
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
        assert!((curved - 0.7071067811865476).abs() < 1e-12);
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
        let mut value =
            NumericValue::new(1_230.0, 20.0, 20_000.0, 1_000.0, ValueScale::Log, 1.0, 1.0);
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
}
