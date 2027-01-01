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
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ValueScale {
    /// `value = min + t * (max - min)`.
    #[default]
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

/// Strategy used by [`UnitSpec::format`] to render the numeric part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Formatter {
    /// Fixed-point with the spec's precision, e.g. `1000.00 Hz`.
    #[default]
    Fixed,
    /// Scientific notation, e.g. `1.00e3 Hz`.
    Scientific,
    /// Fixed-point with thousands grouping, e.g. `12,345.67 Hz`.
    Grouped,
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
        if steps == 0 {
            return self.value;
        }
        let step = if modifier { self.fine_step } else { self.step };
        if step <= 0.0 || !step.is_finite() {
            return self.value;
        }
        let delta = (steps as f64) * step;
        let candidate = quantize(self.value + delta, step);
        if candidate.is_infinite() {
            return self.set_value(if candidate.is_sign_positive() {
                self.max
            } else {
                self.min
            });
        }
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
    if max <= min || min.is_nan() || max.is_nan() {
        return 0.0;
    }
    match scale {
        ValueScale::Linear => {
            if value <= min {
                0.0
            } else if value >= max {
                1.0
            } else {
                let span = max - min;
                if span.is_finite() {
                    clamp01((value - min) / span)
                } else {
                    let half_span = max * 0.5 - min * 0.5;
                    clamp01((value * 0.5 - min * 0.5) / half_span)
                }
            }
        }
        ValueScale::Log => {
            if min > 0.0 && value > 0.0 {
                let ln_min = min.ln();
                let span = max.ln() - ln_min;
                if span.is_finite() && span > 0.0 {
                    return clamp01((value.ln() - ln_min) / span);
                }
            }
            clamp01((value - min) / (max - min))
        }
        ValueScale::Curve { exponent } => {
            let exponent = valid_exponent(exponent);
            let frac = if value <= min {
                0.0
            } else if value >= max {
                1.0
            } else {
                let span = max - min;
                if span.is_finite() {
                    clamp01((value - min) / span)
                } else {
                    clamp01((value * 0.5 - min * 0.5) / (max * 0.5 - min * 0.5))
                }
            };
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
    if max <= min || min.is_nan() || max.is_nan() {
        return min;
    }
    let value = match scale {
        ValueScale::Linear => {
            if t <= 0.0 {
                min
            } else if t >= 1.0 {
                max
            } else {
                let span = max - min;
                if span.is_finite() {
                    min + t * span
                } else {
                    min * (1.0 - t) + max * t
                }
            }
        }
        ValueScale::Log => {
            if min > 0.0 {
                if t == 0.0 {
                    min
                } else if t == 1.0 {
                    max
                } else {
                    let ln_min = min.ln();
                    (ln_min + t * (max.ln() - ln_min)).exp()
                }
            } else {
                min + t * (max - min)
            }
        }
        ValueScale::Curve { exponent } => {
            let exponent = valid_exponent(exponent);
            let eased = t.powf(exponent);
            // Weighted blend instead of `min + (max - min) * eased` so a
            // finite but overflowing span (e.g. -1e308..1e308) stays finite.
            min * (1.0 - eased) + max * eased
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

fn valid_thousands_grouping(s: &str) -> bool {
    let body = s
        .strip_prefix('-')
        .or_else(|| s.strip_prefix('+'))
        .unwrap_or(s);
    if body.contains('e') || body.contains('E') {
        return false;
    }
    let (int_part, frac_part) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    if let Some(f) = frac_part
        && f.contains(',')
    {
        return false;
    }
    let mut parts = int_part.split(',');
    let Some(first) = parts.next() else {
        return false;
    };
    if first.is_empty() || first.len() > 3 || !first.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    parts.all(|g| g.len() == 3 && g.bytes().all(|b| b.is_ascii_digit()))
}

fn parse_display(text: &str, unit: &UnitSpec) -> Result<f64, ParseError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ParseError::Empty);
    }
    // Thousands separators are an output of `Formatter::Grouped`; validate
    // grouping before stripping so malformed commas never alter user input (#1605).
    let numeric_head = if !unit.symbol.is_empty() && trimmed.ends_with(unit.symbol) {
        trimmed[..trimmed.len() - unit.symbol.len()].trim()
    } else {
        trimmed
    };
    if numeric_head.contains(',') && !valid_thousands_grouping(numeric_head) {
        return Err(ParseError::InvalidNumber);
    }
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
mod tests;

#[cfg(test)]
mod thousands_separator_tests {
    use super::*;

    #[test]
    fn rejects_malformed_thousands_separators() {
        let mut v = NumericValue::new(10., 0., 10000., 10., ValueScale::Linear, 1., 0.1);
        let unit = UnitSpec::fixed("Hz", 2);
        assert!(v.from_display("1,2 Hz", &unit).is_err());
        assert!(v.from_display("1.2,3 Hz", &unit).is_err());
        assert!(v.from_display("1e,2 Hz", &unit).is_err());
        assert_eq!(v.from_display("1,234.5 Hz", &unit).unwrap(), 1234.5);
    }
}

#[cfg(test)]
mod zero_step_tests {
    use super::*;

    #[test]
    fn fine_tune_zero_steps_preserves_off_grid_value() {
        let mut v = NumericValue::new(0.3, 0.0, 1.0, 0.3, ValueScale::Linear, 0.2, 0.1);
        assert_eq!(v.fine_tune(0, false), 0.3);
        assert_eq!(v.value(), 0.3);
        assert_eq!(v.fine_tune(0, true), 0.3);
    }
}

#[cfg(test)]
mod log_overflow_tests {
    use super::*;

    #[test]
    fn wide_finite_log_domain_does_not_overflow() {
        let (lo, hi) = (1e-200, 1e200);
        let s = ValueScale::Log;
        assert!((normalize(1.0, lo, hi, s) - 0.5).abs() < 1e-12);
        assert!((denormalize(0.5, lo, hi, s) - 1.0).abs() < 1e-12);
        assert!((denormalize(1.0, lo, hi, s) - hi).abs() / hi < 1e-12);
    }
}
