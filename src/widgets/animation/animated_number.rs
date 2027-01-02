//! AnimatedNumber roll + TextStagger timing: pure interpolation slice (REQ-438).
//!
//! A numeric roll (the `AnimatedNumber` half of REQ-438) samples an old value
//! to a new one into a short sequence of frames. Painting those frames as a
//! vertically sliding, clipped digit column gives the drum-roll effect; the
//! important data property is that every frame is formatted to the *same*
//! width, so the digit columns never jitter sideways while they slide.
//!
//! A text stagger (the `TextStagger` half of REQ-438) needs the complementary
//! piece: a per-character start time. [`stagger_delays`] turns a count, a fixed
//! interval and a base timestamp into the deterministic list of offsets a
//! paint pass would use to reveal characters one at a time.
//!
//! Both helpers are stateless and renderer-agnostic: no view tree, no theme,
//! no wall clock, no `View` variants. Every result depends only on the
//! arguments, and all arithmetic is guarded so no input can produce `NaN`,
//! `inf`, or a wrapping timestamp.
//!
//! Wired: [`roll_digit_frames`] is consumed by the `RollingNumber` paint arm
//! (REQ-438 fixed-width numeric roll) and [`stagger_delays`] drives the
//! per-character schedule of the `.text_stagger(...)` feel modifier. The paint
//! arm also consumes [`glyph_columns`] / [`column_slide_progress`] to draw the
//! roll as a clipped, per-column vertical glyph slide: every column is painted
//! inside a fixed-width clip and only the columns whose digit changed slide
//! from the previous glyph to the next one. Fixed-width columns are the
//! data-side analogue of `tabular-nums` (Vello text drawing does not expose
//! OpenType font features here).

/// Upper bound on roll interpolation steps so a hostile step count cannot
/// allocate an unbounded frame list (or overflow `steps as usize + 1` on
/// 32-bit targets).
pub(crate) const MAX_ROLL_STEPS: u32 = 1024;

/// Width-shaped frames for one numeric roll from `from` to `to`.
///
/// Returns `steps + 1` strings (steps clamped to [`MAX_ROLL_STEPS`]): one per
/// position of the interpolation parameter `t = 0, 1/steps, ..., 1`. Therefore
/// both endpoints are present —
/// frame `0` is `from` and the last frame is `to`, pinned to the exact input
/// values rather than reconstructed through floating-point arithmetic.
///
/// Formatting uses a fixed single decimal place, which keeps the decimal
/// point in the same column for every frame. Each formatted frame is then
/// left-padded with `0` to the widest frame in the sequence (after the sign,
/// so negative values stay parseable). This is the data-side analogue of
/// `tabular-nums`: constant width means the slide never shifts columns.
///
/// Finite safety / degenerate inputs:
/// - Non-finite `from` / `to` fail closed to `0.0` independently.
/// - Interpolation is a convex combination `(1 - t) * from + t * to`, so even
///   extreme opposite-sign endpoints stay finite (no `to - from` overflow).
/// - `steps == 0` is an instantaneous roll: a single frame at `to`.
/// - `from == to` yields `steps + 1` identical frames.
///
/// Deterministic: no state, no rounding mode dependence, no clock reads.
pub(crate) fn roll_digit_frames(from: f64, to: f64, steps: u32) -> Vec<String> {
    let from = finite_or_zero(from);
    let to = finite_or_zero(to);

    // An instantaneous roll has no intermediate frames; it resolves at once.
    if steps == 0 {
        return vec![pad_numeric(format_value(to), 0)];
    }
    let steps = steps.min(MAX_ROLL_STEPS);

    let steps_f = steps as f64;
    let mut frames = Vec::with_capacity(steps as usize + 1);
    for step in 0..=steps {
        let value = if step == 0 {
            from
        } else if step == steps {
            to
        } else {
            let t = step as f64 / steps_f;
            (1.0 - t) * from + t * to
        };
        frames.push(format_value(value));
    }

    let width = frames.iter().map(String::len).max().unwrap_or(0);
    for frame in &mut frames {
        let padded = pad_numeric(std::mem::take(frame), width);
        *frame = padded;
    }
    frames
}

/// Per-item start times for a text stagger.
///
/// Item `i` (zero-based) starts at `start_ms + i * interval_ms`, so the result
/// has `count` evenly spaced timestamps beginning at `start_ms` itself.
///
/// All arithmetic is saturating: an interval or base time that would overflow
/// `u64` clamps to `u64::MAX` instead of wrapping to a small value, which
/// keeps the schedule monotonic and deterministic. Degenerate inputs:
/// - `count == 0` → empty vector.
/// - `count == 1` → `[start_ms]`.
/// - `interval_ms == 0` → `count` copies of `start_ms` (a simultaneous reveal).
pub(crate) fn stagger_delays(count: usize, interval_ms: u64, start_ms: u64) -> Vec<u64> {
    (0..count)
        .map(|i| start_ms.saturating_add((i as u64).saturating_mul(interval_ms)))
        .collect()
}

/// One fixed-width glyph column of a numeric roll: the glyph shown before the
/// roll segment and the glyph it slides to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct GlyphColumn {
    pub(crate) before: char,
    pub(crate) after: char,
}

/// Split two same-width roll frames into their fixed-width glyph columns.
///
/// Frames from [`roll_digit_frames`] share one byte width, so zipping their
/// characters lines up the columns that never move sideways while they slide.
/// If the frames differ in length (caller-supplied strings), the shorter side
/// repeats its last character so every column still has a `before`/`after`
/// pair.
pub(crate) fn glyph_columns(before: &str, after: &str) -> Vec<GlyphColumn> {
    let before_chars: Vec<char> = before.chars().collect();
    let after_chars: Vec<char> = after.chars().collect();
    let columns = before_chars.len().max(after_chars.len());
    let fallback = |chars: &[char]| chars.last().copied().unwrap_or(' ');
    let mut out = Vec::with_capacity(columns);
    for index in 0..columns {
        let b = before_chars
            .get(index)
            .copied()
            .unwrap_or_else(|| fallback(&before_chars));
        let a = after_chars
            .get(index)
            .copied()
            .unwrap_or_else(|| fallback(&after_chars));
        out.push(GlyphColumn {
            before: b,
            after: a,
        });
    }
    out
}

/// Per-column vertical slide progress for one roll segment.
///
/// Each column maps to `1.0` when the glyph did not change (the paint arm
/// draws it statically) and to the clamped `progress` otherwise. Non-finite
/// progress resolves to `1.0` so a bad clock lands on the final frame rather
/// than leaving a column mid-slide.
pub(crate) fn column_slide_progress(before: &str, after: &str, progress: f32) -> Vec<f32> {
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    glyph_columns(before, after)
        .into_iter()
        .map(|column| {
            if column.before == column.after {
                1.0
            } else {
                p
            }
        })
        .collect()
}

/// Maps a non-finite `f64` to `0.0` before it can enter the roll math.
fn finite_or_zero(x: f64) -> f64 {
    if x.is_finite() { x } else { 0.0 }
}

/// One decimal place keeps the decimal point in a stable column.
fn format_value(value: f64) -> String {
    format!("{value:.1}")
}

/// Left-pad a numeric string with `0` to `width` bytes, leaving a leading
/// minus sign in place (`-5.0` -> `-05.0` for a width of 5). Digits and the
/// decimal point therefore line up from the right on every frame, and the
/// padded text still parses back as the original number.
fn pad_numeric(text: String, width: usize) -> String {
    let missing = width.saturating_sub(text.len());
    if missing == 0 {
        return text;
    }
    let zeros = "0".repeat(missing);
    if let Some(rest) = text.strip_prefix('-') {
        format!("-{zeros}{rest}")
    } else {
        format!("{zeros}{text}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-438): the roll includes both endpoints as its first and last
    /// frames, with `steps + 1` frames in between. Endpoints are the exact
    /// input values, not an arithmetic reconstruction of them.
    #[test]
    fn roll_includes_both_endpoints() {
        let frames = roll_digit_frames(0.0, 100.0, 4);
        assert_eq!(frames.len(), 5, "steps + 1 frames: {frames:?}");
        assert_eq!(frames[0].parse::<f64>(), Ok(0.0), "first frame is `from`");
        assert_eq!(frames[4].parse::<f64>(), Ok(100.0), "last frame is `to`");
        // The intermediate sample is the linear midpoint.
        assert_eq!(frames[2].parse::<f64>(), Ok(50.0));
    }

    /// PIN (REQ-438): every frame has the same width even when the integer
    /// part grows (the tabular-nums data analogue). A frame whose integer
    /// part is narrower is zero-padded so digit columns stay put while the
    /// painted column slides vertically.
    #[test]
    fn roll_constant_width_across_frames() {
        let frames = roll_digit_frames(8.0, 1234.0, 3);
        assert_eq!(frames.len(), 4);
        let widths: Vec<usize> = frames.iter().map(|f| f.len()).collect();
        assert!(
            widths.iter().all(|&w| w == widths[0]),
            "every frame must have one constant width: {frames:?}"
        );
        // The width is that of the widest (unpadded) formatted value.
        assert_eq!(widths[0], format_value(1234.0).len());
        // Padding is zeros and the values remain parseable / monotonic.
        let values: Vec<f64> = frames
            .iter()
            .map(|f| f.parse::<f64>().expect("padded frame parses"))
            .collect();
        assert_eq!(values[0], 8.0);
        assert_eq!(values[3], 1234.0);
        assert!(
            values.windows(2).all(|w| w[0] <= w[1]),
            "monotonic: {values:?}"
        );
    }

    /// PIN (REQ-438): degenerate and hostile roll inputs stay finite and
    /// deterministic — instant rolls, stationary rolls, non-finite endpoints
    /// and opposite extreme endpoints all produce parseable same-width frames.
    #[test]
    fn roll_degenerate_and_non_finite_inputs() {
        // Zero steps resolves instantly to `to`.
        assert_eq!(roll_digit_frames(5.0, 9.0, 0), vec!["9.0"]);

        // A stationary roll repeats the same value.
        let still = roll_digit_frames(7.0, 7.0, 3);
        assert_eq!(still, vec!["7.0", "7.0", "7.0", "7.0"]);

        // Non-finite endpoints degrade to 0.0 independently.
        let nan_start = roll_digit_frames(f64::NAN, 10.0, 2);
        assert_eq!(nan_start[0].parse::<f64>(), Ok(0.0));
        assert_eq!(nan_start[2].parse::<f64>(), Ok(10.0));
        let inf_end = roll_digit_frames(2.0, f64::INFINITY, 2);
        assert_eq!(inf_end[2].parse::<f64>(), Ok(0.0));

        // A convex combination cannot overflow even for opposite extremes.
        let extremes = roll_digit_frames(f64::MAX, -f64::MAX, 4);
        assert_eq!(extremes.len(), 5);
        assert!(
            extremes
                .iter()
                .all(|f| f.parse::<f64>().is_ok_and(|v| v.is_finite())),
            "no NaN/inf: {extremes:?}"
        );

        // Hostile step counts are clamped before the frame vector is allocated.
        let capped = roll_digit_frames(0.0, 10.0, u32::MAX);
        assert_eq!(capped.len(), MAX_ROLL_STEPS as usize + 1);
        assert_eq!(capped[0].parse::<f64>(), Ok(0.0));
        assert_eq!(
            capped.last().and_then(|frame| frame.parse::<f64>().ok()),
            Some(10.0)
        );
    }

    /// PIN (REQ-438): stagger timestamps begin at `start_ms` and are evenly
    /// spaced by `interval_ms` for every item.
    #[test]
    fn stagger_delays_are_evenly_spaced() {
        assert_eq!(stagger_delays(4, 80, 200), vec![200, 280, 360, 440]);
        assert_eq!(stagger_delays(3, 1, 0), vec![0, 1, 2]);
        let delays = stagger_delays(5, 25, 1_000);
        assert!(delays.windows(2).all(|w| w[1] - w[0] == 25), "{delays:?}");
    }

    /// PIN (REQ-438): degenerate stagger inputs (zero/one item, zero interval)
    /// and overflow all stay deterministic and monotonic — timestamps never
    /// wrap around to a small value.
    #[test]
    fn stagger_degenerate_inputs_and_overflow() {
        assert!(stagger_delays(0, 50, 10).is_empty());
        assert_eq!(stagger_delays(1, 50, 10), vec![10]);
        assert_eq!(stagger_delays(3, 0, 40), vec![40, 40, 40]);

        let saturated = stagger_delays(3, u64::MAX, 10);
        assert_eq!(saturated, vec![10, u64::MAX, u64::MAX]);
        assert!(saturated.windows(2).all(|w| w[0] <= w[1]));
    }

    /// PIN (REQ-438): fixed-width roll frames align into glyph columns, and
    /// only the columns whose glyph changed slide with the segment progress.
    #[test]
    fn glyph_columns_align_frames_and_slide_only_changed_columns() {
        let columns = glyph_columns("12.0", "13.0");
        assert_eq!(
            columns,
            vec![
                GlyphColumn {
                    before: '1',
                    after: '1'
                },
                GlyphColumn {
                    before: '2',
                    after: '3'
                },
                GlyphColumn {
                    before: '.',
                    after: '.'
                },
                GlyphColumn {
                    before: '0',
                    after: '0'
                },
            ]
        );
        let slides = column_slide_progress("12.0", "13.0", 0.25);
        assert_eq!(slides, vec![1.0, 0.25, 1.0, 1.0]);

        // Every frame from the roll shares one width, so columns line up.
        let frames = roll_digit_frames(8.0, 1234.0, 3);
        let cols = glyph_columns(&frames[0], &frames[3]);
        assert_eq!(cols.len(), frames[0].chars().count());

        // Mismatched lengths pad with the last glyph instead of panicking.
        let padded = glyph_columns("12", "1");
        assert_eq!(padded.len(), 2);
        assert_eq!(padded[1].after, '1');

        // Non-finite / out-of-range progress clamps into a valid slide.
        assert_eq!(column_slide_progress("1", "2", f32::NAN), vec![1.0]);
        assert_eq!(column_slide_progress("1", "2", -1.0), vec![0.0]);
        assert_eq!(column_slide_progress("1", "2", 4.0), vec![1.0]);
        assert!(glyph_columns("", "").is_empty());
    }
}
