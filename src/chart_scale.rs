//! REQ-239 — generic chart axis scaling: linear / log / time / category axes,
//! "nice" tick generation, value <-> normalized mapping and multi-series bounds.
//!
//! This is a self-contained, `std`-only algorithm slice for the *numeric* half
//! of a chart. It deliberately does no painting, owns no `ViewTree` and knows
//! nothing about `.ame`: a host feeds data values in and reads normalized
//! positions, tick values and aggregate bounds back out. The log mapping is
//! reused from [`crate::numeric_control`] so a log axis stays geometrically
//! consistent with sliders, rotary controls and the editing-canvas basis.
//!
//! Three independent pieces compose into the whole scale:
//!
//! * [`AxisScale`] describes the *semantics* of one axis. `Linear` and `Time`
//!   are affine in their own unit; `Log` is geometric and requires `min > 0`
//!   (an invalid log domain falls back to linear, matching `numeric_control`);
//!   `Category` is discrete — a value is an integer index in `0..count` and
//!   maps to the *center* of its bucket.
//! * [`map_value`] / [`unmap_value`] are exact inverses. Screen/value code maps
//!   a data value to a normalized `0.0..=1.0` position and back, so the pins can
//!   assert value -> normalized -> value round-trips on every axis kind.
//! * [`nice_ticks`] (and the scale-aware [`AxisScale::tick_values`]) choose
//!   tick values on the familiar 1/2/5 x 10^n grid, while [`series_bounds`]
//!   folds any number of series into one finite, padded-capable [`Bounds`].
//!
//! Every public entry point sanitizes non-finite input so NaN / infinity can
//! never leak into a tick, a normalized position or an axis bound. The pins at
//! the bottom pin three completion conditions: tick niceness, round-trips and
//! multi-series bounds.

use crate::numeric_control::{ValueScale, denormalize, normalize};

/// Cap on the number of ticks a single call may generate. Guards runaway loops
/// when a caller pairs a huge range with a tiny requested step.
pub const MAX_TICKS: usize = 256;
/// Tolerance used when snapping range endpoints onto the nice-step grid.
const TICK_EPS: f64 = 1.0e-9;

/// Semantics of one chart axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AxisScale {
    /// Plain affine numeric axis: `t = (value - min) / (max - min)`.
    #[default]
    Linear,
    /// Geometric axis: `t = ln(value / min) / ln(max / min)`. Requires
    /// `min > 0`; invalid domains fall back to a linear mapping.
    Log,
    /// Time in seconds on an affine axis. Distinct from `Linear` so hosts can
    /// attach different label/snap policies, but numerically affine.
    Time,
    /// Discrete axis with `count` categories. A value is an integer index in
    /// `0..count`; `min`/`max` arguments to the mapping functions are ignored.
    Category { count: usize },
}

impl AxisScale {
    pub const fn linear() -> Self {
        Self::Linear
    }

    pub const fn log() -> Self {
        Self::Log
    }

    pub const fn time() -> Self {
        Self::Time
    }

    pub const fn category(count: usize) -> Self {
        Self::Category { count }
    }

    /// Stable lowercase name for diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Log => "log",
            Self::Time => "time",
            Self::Category { .. } => "category",
        }
    }

    /// Whether this axis has discrete (category) rather than continuous values.
    pub const fn is_discrete(self) -> bool {
        matches!(self, Self::Category { .. })
    }

    /// Number of categories, or `None` on a continuous axis.
    pub const fn category_count(self) -> Option<usize> {
        match self {
            Self::Category { count } => Some(count),
            _ => None,
        }
    }

    /// Repairs invalid category counts (at least one bucket). Continuous kinds
    /// are returned unchanged.
    pub const fn sanitized(self) -> Self {
        match self {
            Self::Category { count: 0 } => Self::Category { count: 1 },
            other => other,
        }
    }

    /// The continuous mapping used by [`map_value`] / [`unmap_value`].
    /// Category is handled separately and never reaches this helper.
    fn value_scale(self) -> ValueScale {
        match self {
            Self::Log => ValueScale::Log,
            _ => ValueScale::Linear,
        }
    }

    /// Ticks appropriate to this axis kind. Continuous axes use the shared
    /// 1/2/5 grid; `Log` emits decade 1/2/5 multiples and `Category` emits one
    /// tick at the center of each bucket.
    pub fn tick_values(self, min: f64, max: f64, count: usize) -> Vec<f64> {
        match self.sanitized() {
            Self::Log => log_ticks(min, max),
            Self::Category { count } => category_ticks(count),
            _ => nice_ticks(min, max, count),
        }
    }
}

// ---------------------------------------------------------------------------
// Value mapping
// ---------------------------------------------------------------------------

/// Maps a data `value` to a normalized `0.0..=1.0` position on the axis.
///
/// For `Linear`/`Time`/`Log` this is the shared `numeric_control` normalization,
/// clamped to the domain. For `Category` the value is rounded to the nearest
/// integer index, clamped to `0..count`, and mapped to its bucket center;
/// `min`/`max` are ignored on a category axis.
pub fn map_value(value: f64, min: f64, max: f64, scale: AxisScale) -> f64 {
    match scale.sanitized() {
        AxisScale::Category { count } => {
            let idx = if value.is_finite() {
                value.round()
            } else {
                0.0
            };
            let idx = idx.clamp(0.0, (count - 1) as f64);
            (idx + 0.5) / count as f64
        }
        continuous => normalize(value, min, max, continuous.value_scale()),
    }
}

/// Exact inverse of [`map_value`]: normalized position back to a data value.
///
/// A category position resolves to the integer index whose bucket contains it.
pub fn unmap_value(t: f64, min: f64, max: f64, scale: AxisScale) -> f64 {
    match scale.sanitized() {
        AxisScale::Category { count } => {
            let t = if t.is_finite() {
                t.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let idx = (t * count as f64).floor();
            idx.clamp(0.0, (count - 1) as f64)
        }
        continuous => denormalize(t, min, max, continuous.value_scale()),
    }
}

// ---------------------------------------------------------------------------
// Nice ticks
// ---------------------------------------------------------------------------

/// Rounds a raw step up to the nearest 1/2/5 x 10^n grid value.
///
/// Returns `0.0` for non-finite / non-positive input so callers can bail out
/// before generating ticks. When the snapped grid value is not representable
/// in `f64` (overflow near `f64::MAX` or underflow near the smallest
/// subnormal), the raw step is returned unchanged so the result is always
/// finite and positive. Pinned values: `nice_step(1.0) == 1.0`,
/// `nice_step(3.0) == 5.0`, `nice_step(25.0) == 50.0`,
/// `nice_step(0.15) == 0.2`.
pub fn nice_step(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        return 0.0;
    }
    let magnitude = 10.0_f64.powf(raw.log10().floor());
    let factor = if magnitude <= 0.0 {
        1.0
    } else {
        let scaled = raw / magnitude;
        if scaled <= 1.0 {
            1.0
        } else if scaled <= 2.0 {
            2.0
        } else if scaled <= 5.0 {
            5.0
        } else {
            10.0
        }
    };
    let step = magnitude * factor;
    if step.is_finite() && step > 0.0 {
        step
    } else {
        raw
    }
}

/// Generates "nice" tick values covering `[min, max]` with roughly `count`
/// intervals.
///
/// The step is snapped to the 1/2/5 x 10^n grid via [`nice_step`], so every
/// returned tick is an integer multiple of that nice step. Ticks stay inside
/// the requested range and the vector is ascending and free of duplicates.
/// A degenerate or non-finite range yields a single tick (or none when
/// `count == 0`); pathological combinations never loop past [`MAX_TICKS`].
pub fn nice_ticks(min: f64, max: f64, count: usize) -> Vec<f64> {
    let min = if min.is_finite() { min } else { 0.0 };
    let max = if max.is_finite() { max } else { min };
    if count == 0 {
        return Vec::new();
    }
    let count = count.min(MAX_TICKS + 1);
    if max <= min || min.is_nan() || max.is_nan() || count == 1 {
        return vec![min];
    }

    let divisions = (count - 1) as f64;
    let mut raw_step = (max - min) / divisions;
    if !raw_step.is_finite() {
        // `max - min` overflowed: halve the endpoints before subtracting.
        let half_span = max * 0.5 - min * 0.5;
        raw_step = half_span * 2.0 / divisions;
    }
    let mut step = if raw_step.is_finite() && raw_step > 0.0 {
        nice_step(raw_step)
    } else {
        f64::MAX
    };
    if step.is_nan() || step <= 0.0 {
        return Vec::new();
    }

    // A nice step can exceed the range so that no grid multiple lands inside
    // it (`1.1..1.9` with `count == 2`). Fall back to smaller grid steps until
    // the range yields ticks.
    let mut ticks = Vec::new();
    for _ in 0..64 {
        ticks = ticks_at_step(min, max, step);
        if !ticks.is_empty() {
            break;
        }
        let next = previous_nice_step(step);
        if !next.is_finite() || next <= 0.0 || next >= step {
            break;
        }
        step = next;
    }
    ticks
}

fn ticks_at_step(min: f64, max: f64, step: f64) -> Vec<f64> {
    // Subtract/add a tiny epsilon before ceil/floor so a value that lands
    // exactly on the grid is not dropped by representation error (e.g. 0.8 /
    // 0.2 evaluating to 3.9999999999999996).
    let mut index = (min / step - TICK_EPS).ceil();
    let last = (max / step + TICK_EPS).floor();
    let mut ticks = Vec::new();
    while index <= last && ticks.len() < MAX_TICKS {
        let value = index * step;
        if value.is_finite()
            && value >= min - 1.0e-12 * value.abs().max(min.abs())
            && value <= max + 1.0e-12 * value.abs().max(max.abs())
        {
            // Collapse -0.0 to 0.0 for stable comparisons.
            let norm = if value == 0.0 { 0.0 } else { value };
            if ticks.last().is_none_or(|prev| norm > *prev) {
                ticks.push(norm);
            }
        }
        let next_index = index + 1.0;
        if next_index == index {
            break;
        }
        index = next_index;
    }
    ticks
}

/// Next lower 1/2/5 x 10^n grid value below `step`.
fn previous_nice_step(step: f64) -> f64 {
    let magnitude = 10.0_f64.powf(step.log10().floor());
    if !magnitude.is_finite() || magnitude <= 0.0 {
        return 0.0;
    }
    let scaled = step / magnitude;
    let next = if scaled > 4.5 {
        2.0 * magnitude
    } else if scaled > 1.5 {
        magnitude
    } else {
        0.5 * magnitude
    };
    if next.is_finite() { next } else { 0.0 }
}

/// Decade-based ticks for a log axis: for every decade overlapping `[min, max]`
/// emit the 1/2/5 multiples that fall inside the range. Falls back to linear
/// nice ticks when the log domain is invalid (`min <= 0` or `max <= min`).
fn log_ticks(min: f64, max: f64) -> Vec<f64> {
    if !(min > 0.0 && max > min && min.is_finite() && max.is_finite()) {
        return nice_ticks(min, max, 5);
    }
    let first_decade = min.log10().floor() as i32;
    let last_decade = max.log10().floor() as i32;
    let mut ticks = Vec::new();
    for decade in first_decade..=last_decade {
        for multiple in [1.0_f64, 2.0, 5.0] {
            let value = multiple * 10.0_f64.powi(decade);
            let above_min = value >= min || min - value <= TICK_EPS * min;
            let below_max = value <= max || value - max <= TICK_EPS * max;
            if above_min && below_max && value.is_finite() && ticks.len() < MAX_TICKS {
                ticks.push(value);
            }
        }
    }
    ticks
}

/// One tick at the center of each category bucket (`i + 0.5` for `0..count`).
fn category_ticks(count: usize) -> Vec<f64> {
    let count = count.clamp(1, MAX_TICKS);
    (0..count).map(|i| i as f64 + 0.5).collect()
}

// ---------------------------------------------------------------------------
// Multi-series bounds
// ---------------------------------------------------------------------------

/// Inclusive `min..=max` value bounds. `is_empty()` is true before any finite
/// value has been folded in (initialized to `+inf .. -inf`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: f64,
    pub max: f64,
}

impl Bounds {
    pub const fn new(min: f64, max: f64) -> Self {
        Self { min, max }
    }

    /// The empty accumulator used by [`series_bounds`].
    pub const fn empty() -> Self {
        Self {
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
        }
    }

    pub fn is_empty(self) -> bool {
        self.max < self.min || self.min.is_nan() || self.max.is_nan()
    }

    pub fn span(self) -> f64 {
        if self.is_empty() {
            0.0
        } else {
            self.max - self.min
        }
    }

    pub fn contains(self, value: f64) -> bool {
        !self.is_empty() && value >= self.min && value <= self.max
    }

    /// Smallest bounds containing both `self` and `other`.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            other
        } else if other.is_empty() {
            self
        } else {
            Self::new(self.min.min(other.min), self.max.max(other.max))
        }
    }

    /// Expands both ends by `fraction` of the current span (e.g. `0.05` for a
    /// 5% headroom). Negative / non-finite fractions are treated as zero.
    pub fn padded(self, fraction: f64) -> Self {
        if self.is_empty() {
            return self;
        }
        let fraction = if fraction.is_finite() && fraction > 0.0 {
            fraction
        } else {
            0.0
        };
        if fraction == 0.0 {
            return self;
        }
        let pad = self.span() * fraction;
        let min = self.min - pad;
        let max = self.max + pad;
        Self::new(
            if min.is_finite() { min } else { f64::MIN },
            if max.is_finite() { max } else { f64::MAX },
        )
    }
}

/// Folds every finite value of every series into one [`Bounds`].
///
/// Non-finite samples are ignored and empty series contribute nothing. When no
/// finite sample exists at all, the neutral `0.0..=1.0` domain is returned so
/// callers always have a usable axis. Generic over `AsRef<[f64]>` so it accepts
/// `&[Vec<f64>]`, `&[&[f64]]`, arrays and slices alike.
pub fn series_bounds<S: AsRef<[f64]>>(series: &[S]) -> Bounds {
    let mut bounds = Bounds::empty();
    for values in series {
        for &value in values.as_ref() {
            if value.is_finite() {
                bounds.min = bounds.min.min(value);
                bounds.max = bounds.max.max(value);
            }
        }
    }
    if bounds.is_empty() {
        Bounds::new(0.0, 1.0)
    } else {
        bounds
    }
}

/// Evaluates a formula `expr` with variable `x` via [`crate::expression_eval::eval_expression`]
/// and maps the result through `scale` on `[min, max]`.
pub fn map_expression_value(
    scale: AxisScale,
    expr: &str,
    x: f64,
    min: f64,
    max: f64,
) -> Result<f64, String> {
    let mut vars = std::collections::HashMap::new();
    vars.insert("x", x);
    let y = crate::expression_eval::eval_expression(expr, &vars)?;
    Ok(map_value(y, min, max, scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1.0e-9;

    fn close(got: f64, want: f64, label: &str) {
        assert!(
            (got - want).abs() <= EPS * want.abs().max(1.0),
            "{label}: got {got}, want {want}"
        );
    }

    /// PIN (REQ-239 completion condition — tick niceness): every generated
    /// tick lands on the 1/2/5 x 10^n grid (an integer multiple of the chosen
    /// nice step), the vector is ascending, duplicate-free and inside the
    /// requested range. A naive `linspace` implementation fails the grid test.
    #[test]
    fn ticks_are_nice_ascending_and_in_range() {
        assert_eq!(nice_step(1.0), 1.0);
        assert_eq!(nice_step(3.0), 5.0);
        assert_eq!(nice_step(25.0), 50.0);
        close(nice_step(0.15), 0.2, "nice_step sub-unit");
        assert_eq!(nice_step(0.0), 0.0);
        assert_eq!(nice_step(f64::NAN), 0.0);

        let ranges = [
            (0.0, 100.0, 5),
            (0.0, 1.0, 11),
            (0.2, 0.8, 5),
            (-30.0, 70.0, 9),
            (1_000.0, 9_000.0, 5),
        ];
        for &(min, max, count) in &ranges {
            let ticks = nice_ticks(min, max, count);
            assert!(!ticks.is_empty(), "range {min}..{max} produced ticks");
            assert!(ticks.len() <= MAX_TICKS);

            for pair in ticks.windows(2) {
                assert!(pair[1] > pair[0], "ascending in {min}..{max}");
            }
            for &tick in &ticks {
                assert!(tick >= min - EPS && tick <= max + EPS, "in range");
                let step = nice_step((max - min) / (count - 1) as f64);
                let multiple = (tick / step).round();
                assert!(
                    (tick - multiple * step).abs() <= EPS * step.abs().max(1.0),
                    "tick {tick} is a multiple of nice step {step}"
                );
                // The multiple's magnitude must itself be on the 1/2/5 grid.
                assert!(step > 0.0);
                let scaled = step / 10.0_f64.powf(step.log10().floor());
                assert!(
                    (scaled - 1.0).abs() < EPS
                        || (scaled - 2.0).abs() < EPS
                        || (scaled - 5.0).abs() < EPS
                        || (scaled - 10.0).abs() < EPS,
                    "step {step} has a nice factor"
                );
            }
        }

        // Concrete grid: 0..100 with 5 requested intervals collapses to the
        // clean 0/50/100 rather than 0/25/50/75/100.
        assert_eq!(nice_ticks(0.0, 100.0, 5), vec![0.0, 50.0, 100.0]);
        // 0..1 with 11 intervals yields the full tenths.
        let tenths = nice_ticks(0.0, 1.0, 11);
        assert_eq!(tenths.len(), 11);
        close(tenths[0], 0.0, "first tenth");
        close(tenths[10], 1.0, "last tenth");
    }

    /// PIN: degenerate / hostile inputs never produce NaN, infinity or an
    /// unbounded tick vector.
    #[test]
    fn tick_generation_is_finite_safe() {
        assert!(nice_ticks(0.0, 0.0, 5).len() <= 1);
        assert_eq!(nice_ticks(f64::NAN, f64::INFINITY, 5), vec![0.0]);
        assert!(nice_ticks(0.0, 1.0, 0).is_empty());
        assert_eq!(nice_ticks(1.0, 1.0, 0), Vec::<f64>::new());
        // A huge range with an extreme count is capped rather than looping.
        let huge = nice_ticks(0.0, 1e300, usize::MAX);
        assert!(huge.len() <= MAX_TICKS);
        for tick in huge {
            assert!(tick.is_finite());
        }
    }

    /// PIN (REQ-239 completion condition — round-trips): value -> normalized
    /// -> value is exact for linear, time and log axes, and index -> center ->
    /// index is exact for a category axis. A scale that loses precision in log
    /// space, or that maps category edges to the wrong bucket, fails here.
    #[test]
    fn map_unmap_round_trips_every_axis_kind() {
        let axes: [(AxisScale, f64, f64); 3] = [
            (AxisScale::linear(), 0.0, 100.0),
            (AxisScale::time(), 0.0, 60.0),
            (AxisScale::log(), 20.0, 20_000.0),
        ];
        for (scale, min, max) in axes {
            for fraction in [0.0_f64, 0.13, 0.5, 0.87, 1.0] {
                let value = if scale == AxisScale::log() {
                    min * (max / min).powf(fraction)
                } else {
                    min + fraction * (max - min)
                };
                let t = map_value(value, min, max, scale);
                assert!((0.0..=1.0).contains(&t), "normalized in range: {t}");
                close(unmap_value(t, min, max, scale), value, scale.as_str());
            }
        }

        // Normalized -> value -> normalized is exact too.
        let scale = AxisScale::log();
        for t in [0.0_f64, 0.2, 0.5, 0.8, 1.0] {
            let value = unmap_value(t, 20.0, 20_000.0, scale);
            close(
                map_value(value, 20.0, 20_000.0, scale),
                t,
                "log t round-trip",
            );
        }

        // Category: each integer index maps to its bucket center and back.
        let category = AxisScale::category(5);
        for index in 0..5 {
            let t = map_value(index as f64, 0.0, 1.0, category);
            close(t, (index as f64 + 0.5) / 5.0, "bucket center");
            close(unmap_value(t, 0.0, 1.0, category), index as f64, "index");
        }
        assert_eq!(category.as_str(), "category");
        assert!(category.is_discrete());
        assert_eq!(category.category_count(), Some(5));
        assert!(!AxisScale::linear().is_discrete());
    }

    /// PIN (REQ-239 completion condition — multi-series bounds): the aggregate
    /// min/max spans every finite sample of every series, ignores NaN/infinity,
    /// tolerates empty series and falls back to a neutral domain when nothing
    /// is finite. Per-series sliding into `union` composes to the same result.
    #[test]
    fn multi_series_bounds_aggregate_and_ignore_non_finite() {
        let a = vec![3.0, f64::NAN, -2.0, 9.0];
        let b: &[f64] = &[7.0, 1.5];
        let c: Vec<f64> = Vec::new();
        let d = [f64::INFINITY, f64::NEG_INFINITY, 0.0];

        let bounds = series_bounds(&[a.clone(), b.to_vec(), c.clone(), d.to_vec()]);
        close(bounds.min, -2.0, "aggregate min");
        close(bounds.max, 9.0, "aggregate max");
        assert!(bounds.contains(-2.0) && bounds.contains(9.0));
        assert!(!bounds.contains(20.0));

        // Union of per-series bounds is associative and equals the aggregate.
        let folded = series_bounds(&[a])
            .union(series_bounds(&[b]))
            .union(series_bounds(&[c]))
            .union(series_bounds(&[d]));
        assert_eq!(folded, bounds);

        // Single series, empty input and all-non-finite input.
        let single = series_bounds(&[b]);
        assert_eq!(single, Bounds::new(1.5, 7.0));
        close(single.span(), 5.5, "span");
        assert_eq!(series_bounds::<Vec<f64>>(&[]), Bounds::new(0.0, 1.0));
        assert_eq!(series_bounds(&[vec![f64::NAN]]), Bounds::new(0.0, 1.0));

        // Padded bounds expand by a fraction of the span, finite-safe.
        let padded = Bounds::new(1.5, 7.0).padded(0.1);
        close(padded.min, 0.95, "padded min");
        close(padded.max, 7.55, "padded max");
        assert_eq!(
            Bounds::new(0.0, 1.0).padded(f64::NAN),
            Bounds::new(0.0, 1.0)
        );
    }

    /// PIN: scale-aware ticks follow their axis semantics — log ticks are 1/2/5
    /// decade multiples (geometrically spaced), category ticks are bucket
    /// centers, and a degenerate log domain falls back to finite linear ticks.
    #[test]
    fn scale_aware_ticks_respect_axis_kind() {
        let log = AxisScale::log().tick_values(1.0, 100.0, 5);
        assert_eq!(log, vec![1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0]);
        for tick in &log {
            assert!(*tick >= 1.0 && *tick <= 100.0);
        }

        let category = AxisScale::category(3).tick_values(0.0, 1.0, 5);
        assert_eq!(category, vec![0.5, 1.5, 2.5]);

        // Invalid log domain (min <= 0) yields finite, ascending linear ticks.
        let fallback = AxisScale::log().tick_values(-10.0, 10.0, 5);
        assert!(!fallback.is_empty());
        for tick in fallback {
            assert!(tick.is_finite());
        }
        // Count-0 category is repaired to a single bucket.
        assert_eq!(AxisScale::category(0).sanitized().category_count(), Some(1));
    }

    #[test]
    fn map_expression_value_evaluates_and_normalizes() {
        let norm =
            map_expression_value(AxisScale::linear(), "x * 2 + 10", 20.0, 0.0, 100.0).unwrap();
        assert!((norm - 0.5).abs() < 1e-9);
    }
}

#[cfg(test)]
mod large_offset_tick_tests {
    use super::*;

    #[test]
    fn nice_ticks_do_not_repeat_for_large_offset_domain() {
        let ticks = nice_ticks(1e16, 1e16 + 4.0, 20);
        assert!(!ticks.is_empty());
        assert!(ticks.windows(2).all(|w| w[0] < w[1]));
    }
}

#[cfg(test)]
mod tick_regression_tests {
    use super::*;

    fn assert_in_range_ascending(ticks: &[f64], min: f64, max: f64) {
        for pair in ticks.windows(2) {
            assert!(pair[1] > pair[0], "ticks must ascend: {ticks:?}");
        }
        for &tick in ticks {
            assert!(tick.is_finite(), "tick must be finite: {tick}");
            assert!(
                tick >= min && tick <= max,
                "tick {tick} outside [{min}, {max}] in {ticks:?}"
            );
        }
    }

    #[test]
    fn valid_small_ranges_still_produce_ticks() {
        assert_eq!(nice_ticks(1.1, 1.9, 2), vec![1.5]);
        let ranged = nice_ticks(0.5, 3.0, 2);
        assert!(!ranged.is_empty());
        assert_in_range_ascending(&ranged, 0.5, 3.0);
        let linear = AxisScale::linear().tick_values(1.1, 1.9, 2);
        assert!(!linear.is_empty());
        assert_in_range_ascending(&linear, 1.1, 1.9);
    }

    #[test]
    fn ticks_never_fall_outside_a_negative_range() {
        let ticks = nice_ticks(-1e10, -0.1, 5);
        assert!(!ticks.is_empty());
        assert!(ticks.iter().all(|tick| *tick < 0.0), "{ticks:?}");
        assert_in_range_ascending(&ticks, -1e10, -0.1);
        let linear = AxisScale::linear().tick_values(-1e10, -0.1, 5);
        assert_in_range_ascending(&linear, -1e10, -0.1);
    }

    #[test]
    fn log_ticks_stay_finite_near_f64_max() {
        let ticks = AxisScale::log().tick_values(1e300, f64::MAX, 5);
        assert!(!ticks.is_empty());
        assert_in_range_ascending(&ticks, 1e300, f64::MAX);
    }

    #[test]
    fn extreme_finite_steps_are_representable() {
        assert_eq!(nice_step(f64::MAX), f64::MAX);
        assert!(nice_step(5e-324) > 0.0);
        let huge = nice_ticks(0.0, f64::MAX, 2);
        assert!(!huge.is_empty());
        assert_in_range_ascending(&huge, 0.0, f64::MAX);
        let symmetric = nice_ticks(-f64::MAX, f64::MAX, 5);
        assert!(!symmetric.is_empty());
        assert_in_range_ascending(&symmetric, -f64::MAX, f64::MAX);
    }

    #[test]
    fn padded_bounds_stay_finite() {
        let wide = Bounds::new(-1e308, 1e308).padded(0.05);
        assert!(wide.min.is_finite() && wide.max.is_finite());
        let top = Bounds::new(0.0, f64::MAX).padded(0.05);
        assert!(top.min.is_finite() && top.max.is_finite());
        assert_eq!(
            Bounds::new(-1e308, 1e308).padded(0.0),
            Bounds::new(-1e308, 1e308)
        );
    }
}
