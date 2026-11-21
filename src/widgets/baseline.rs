//! Baseline alignment & tabular numerals: pure layout-math slice (REQ-442).
//!
//! Mixed-size text runs (a large number beside a small unit label, or an
//! animated counter next to its caption) look broken when their baselines do
//! not line up, and proportional digits make numeric columns jitter. This
//! module holds only the deterministic, finite-safe arithmetic those two
//! behaviours need:
//!
//! - [`text_baseline_y`] derives a baseline y from a text box's top edge, its
//!   font size, and its line-height factor.
//! - [`align_baselines`] turns a group of `(top, font_size, line_height_factor)`
//!   triples into the y-offsets that land every item's baseline on the group's
//!   maximum baseline.
//! - [`tabular_width`] computes the fixed advance width of a run of digits.
//!
//! This is the layout-math-only slice: the DSL attributes (`baseline-align`,
//! `tabular-nums`), the paint-path baseline shift, the font-feature binding,
//! and the measurement integration are all pending. Nothing in the renderer
//! consults these helpers yet — only the unit tests below do.
#![allow(dead_code)] // layout/paint/DSL wiring pending; tests consume this today

/// Typographic ascent as a fraction of the em square.
///
/// The line box is `font_size * line_height_factor` tall. Half of the
/// difference between that line height and the font size is "leading" split
/// above and below the glyphs; the baseline then sits [`ASCENT_FRACTION`] of
/// the em below the top of the glyph box. `0.8` is the conventional Latin
/// ascent approximation and, being a fixed constant, keeps the result
/// deterministic across platforms and font backends.
const ASCENT_FRACTION: f32 = 0.8;

/// Baseline y measured from a text box's top edge.
///
/// The line height is `font_size * line_height_factor`. The leading
/// (`line_height - font_size`) is split evenly above and below the em box, and
/// the baseline is placed [`ASCENT_FRACTION`] of the em below the em-box top:
///
/// ```text
/// baseline = top + (line_height - font_size) / 2 + font_size * ASCENT_FRACTION
/// ```
///
/// With `line_height_factor == 1` the leading is zero, so the baseline is
/// simply `top + font_size * ASCENT_FRACTION` and therefore scales linearly
/// with `font_size`. Larger factors push the baseline down by the extra
/// half-leading.
///
/// Finite-safe and deterministic:
/// - A non-finite `top`, `font_size`, or `line_height_factor` yields `0.0`.
/// - A negative `font_size` or `line_height_factor` (nonsensical metrics)
///   yields `0.0`.
/// - If the arithmetic itself overflows to a non-finite value, `0.0` is
///   returned. Zero is always finite and is the crate's fail-closed fallback.
///
/// This is a pure function: no state, no rounding, no mutation of inputs.
pub(crate) fn text_baseline_y(top: f32, font_size: f32, line_height_factor: f32) -> f32 {
    if !top.is_finite()
        || !font_size.is_finite()
        || !line_height_factor.is_finite()
        || font_size < 0.0
        || line_height_factor < 0.0
    {
        return 0.0;
    }

    let line_height = font_size * line_height_factor;
    let half_leading = (line_height - font_size) * 0.5;
    let baseline = top + half_leading + font_size * ASCENT_FRACTION;
    if baseline.is_finite() { baseline } else { 0.0 }
}

/// Y-offsets that align every item's baseline to the group's maximum baseline.
///
/// Each item is `(top, font_size, line_height_factor)`; its baseline is
/// [`text_baseline_y`] of those three values. The returned vector has one
/// offset per item, in the same order:
///
/// ```text
/// offset[i] = max_baseline - baseline[i]
/// ```
///
/// Applying `offset[i]` to the item's top lands its baseline on `max_baseline`,
/// so `text_baseline_y(top + offset, font_size, lhf)` is identical for every
/// item. The item that already had the largest baseline receives an offset of
/// `0.0`; all others shift downward.
///
/// Finite-safe and deterministic:
/// - An empty slice returns an empty `Vec`.
/// - Per-item baselines come from [`text_baseline_y`], so they are always
///   finite; the maximum and every difference are therefore finite too.
/// - Ordering of ties in the maximum does not affect any offset (equal maxima
///   are the same number), so the result never depends on iteration order.
pub(crate) fn align_baselines(items: &[(f32, f32, f32)]) -> Vec<f32> {
    if items.is_empty() {
        return Vec::new();
    }

    let baselines: Vec<f32> = items
        .iter()
        .map(|&(top, font_size, line_height_factor)| {
            text_baseline_y(top, font_size, line_height_factor)
        })
        .collect();
    let max_baseline = baselines.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    baselines
        .iter()
        .map(|&baseline| max_baseline - baseline)
        .collect()
}

/// Fixed advance width of `digits` tabular digits.
///
/// Tabular numerals give every digit the same advance, so a column of numbers
/// keeps a stable width regardless of the actual glyphs:
///
/// ```text
/// width = digits as f32 * digit_advance
/// ```
///
/// Finite-safe and deterministic:
/// - A non-finite or negative `digit_advance` yields `0.0`.
/// - `digits == 0` yields `0.0`.
/// - If the product overflows to a non-finite value, `0.0` is returned.
#[allow(clippy::cast_precision_loss)] // usize -> f32 is exact for practical digit counts
pub(crate) fn tabular_width(digits: usize, digit_advance: f32) -> f32 {
    if !digit_advance.is_finite() || digit_advance < 0.0 {
        return 0.0;
    }
    let width = (digits as f32) * digit_advance;
    if width.is_finite() && width >= 0.0 {
        width
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    /// PIN (REQ-442): the baseline offset from the box top scales linearly
    /// with `font_size` (at factor 1.0 the leading is zero), and a larger
    /// line-height factor pushes the baseline down by the extra half-leading.
    #[test]
    fn baseline_scales_with_font_size() {
        assert_close(text_baseline_y(0.0, 20.0, 1.0), 20.0 * ASCENT_FRACTION);
        assert_close(text_baseline_y(0.0, 40.0, 1.0), 40.0 * ASCENT_FRACTION);
        assert_close(
            text_baseline_y(10.0, 20.0, 1.0),
            10.0 + 20.0 * ASCENT_FRACTION,
        );
        // line_height = 40, half_leading = 10, so the baseline moves down 10.
        assert_close(
            text_baseline_y(0.0, 20.0, 2.0),
            10.0 + 20.0 * ASCENT_FRACTION,
        );
    }

    /// PIN (REQ-442): after applying the returned offsets, every item's
    /// resulting baseline is the same, and that shared value equals the
    /// group's maximum unshifted baseline.
    #[test]
    fn align_baselines_makes_baselines_equal() {
        let items = [(10.0, 20.0, 1.5), (3.0, 12.0, 1.2), (25.0, 30.0, 1.0)];
        let offsets = align_baselines(&items);
        assert_eq!(offsets.len(), items.len());

        let aligned: Vec<f32> = items
            .iter()
            .zip(&offsets)
            .map(|(&(top, font_size, lhf), &offset)| text_baseline_y(top + offset, font_size, lhf))
            .collect();
        for &baseline in &aligned {
            assert_close(baseline, aligned[0]);
        }

        let max_baseline = items
            .iter()
            .map(|&(top, font_size, lhf)| text_baseline_y(top, font_size, lhf))
            .fold(f32::NEG_INFINITY, f32::max);
        assert_close(aligned[0], max_baseline);
        // The item already at the maximum needs no shift.
        assert_close(*offsets.iter().min_by(|a, b| a.total_cmp(b)).unwrap(), 0.0);
    }

    /// PIN (REQ-442): tabular width is linear in both digit count and advance.
    #[test]
    fn tabular_width_is_linear() {
        assert_close(tabular_width(5, 10.0), 50.0);
        assert_close(tabular_width(10, 10.0), 100.0); // twice the digits
        assert_close(tabular_width(5, 20.0), 100.0); // twice the advance
        assert_eq!(tabular_width(0, 10.0), 0.0);
    }

    /// PIN (REQ-442): non-finite/nonsensical metrics fail closed to `0.0`.
    #[test]
    fn baseline_is_finite_safe() {
        for top in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(text_baseline_y(top, 20.0, 1.0), 0.0);
        }
        for font_size in [f32::NAN, f32::INFINITY, -1.0] {
            assert_eq!(text_baseline_y(0.0, font_size, 1.0), 0.0);
        }
        for factor in [f32::NAN, f32::NEG_INFINITY, -1.0] {
            assert_eq!(text_baseline_y(0.0, 20.0, factor), 0.0);
        }
        // Overflowing arithmetic also fails closed.
        assert_eq!(text_baseline_y(0.0, f32::MAX, f32::MAX), 0.0);
    }

    /// PIN (REQ-442): empty groups yield no offsets, and invalid items never
    /// leak a non-finite value into the output.
    #[test]
    fn align_baselines_is_finite_safe() {
        assert!(align_baselines(&[]).is_empty());
        let offsets = align_baselines(&[
            (f32::NAN, 20.0, 1.0),
            (0.0, f32::INFINITY, 1.0),
            (10.0, 16.0, 1.2),
        ]);
        assert_eq!(offsets.len(), 3);
        assert!(offsets.iter().all(|offset| offset.is_finite()));
    }

    /// PIN (REQ-442): invalid advances and overflowing products fail closed.
    #[test]
    fn tabular_width_is_finite_safe() {
        assert_eq!(tabular_width(5, f32::NAN), 0.0);
        assert_eq!(tabular_width(5, f32::INFINITY), 0.0);
        assert_eq!(tabular_width(5, -1.0), 0.0);
        assert_eq!(tabular_width(usize::MAX, f32::MAX), 0.0);
    }
}
