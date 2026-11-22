//! REQ-438: pure timing/interpolation slices for `AnimatedNumber` and
//! `TextStagger`.
//!
//! This module is deliberately data-only: no `View` variants, no theme, no
//! wall clock, no renderer, no `.ame` DSL. Everything is a deterministic
//! function of its arguments so the same call yields the same schedule on
//! native, wasm and in headless tests.
//!
//! * [`NumberRoll`] samples a numeric change into a progression of frames. A
//!   frame carries the interpolated binding value *and* the recipe a paint pass
//!   needs for a drum roll: the fixed-width old/new strings plus one
//!   [`WheelFrame`] per digit column, whose `offset` is the vertical slide of
//!   the new glyph into a clipped cell. At an intermediate frame both glyphs
//!   have positive visibility inside that cell (old sliding out, new sliding
//!   in), which is the property the pins below check.
//! * [`TextStagger`] turns a character count into a per-character alpha /
//!   vertical-offset schedule. Character `i` begins at
//!   `start_ms + i * interval_ms`, so at any instant a strictly growing prefix
//!   is revealed and the remaining characters are still fully transparent.
//!
//! Two roll modes are supported: [`RollMode::Clamped`] interpolates across
//! `duration_ms` and holds the endpoints outside that window, while
//! [`RollMode::Instant`] resolves to the target immediately (a single frame,
//! no intermediate values).
//!
//! Painting the clipped slide, binding the `tabular-nums` font feature,
//! exposing `AnimatedNumber` / `TextStagger` DSL nodes and driving the frames
//! from a real animation clock are all still pending; only the pure slices and
//! their pins exist today.

#![forbid(unsafe_code)]

/// How a [`NumberRoll`] resolves over time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollMode {
    /// Interpolate from `from` to `to` over `duration_ms`, holding `from`
    /// before the roll and `to` after it. Never overshoots.
    Clamped,
    /// Resolve straight to `to`. No intermediate frames are ever produced.
    Instant,
}

/// One digit column of a clipped vertical slide.
///
/// `offset` is the normalized position of the wheel: `0.0` means the outgoing
/// glyph fully fills the clip cell, `1.0` means the incoming glyph does, and
/// any value in between shows both of them partially (the drum-roll frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelFrame {
    /// Zero-based digit column, left to right (separators are not columns).
    pub column: usize,
    /// Glyph leaving the clip cell.
    pub from_digit: u8,
    /// Glyph entering the clip cell.
    pub to_digit: u8,
    /// Normalized slide, always clamped to `0.0..=1.0`.
    pub offset: f32,
    /// Continuous digit-strip coordinate, useful for a rotating strip paint.
    pub wheel_position: f32,
}

impl WheelFrame {
    /// Fraction of the outgoing glyph still inside the clip cell.
    pub fn old_visibility(&self) -> f32 {
        (1.0 - self.offset).clamp(0.0, 1.0)
    }

    /// Fraction of the incoming glyph inside the clip cell.
    pub fn new_visibility(&self) -> f32 {
        self.offset.clamp(0.0, 1.0)
    }

    /// `true` when this column actually rolls (the two glyphs differ).
    pub fn changes(&self) -> bool {
        self.from_digit != self.to_digit
    }
}

/// A single sampled frame of a numeric roll.
///
/// `from_text` and `to_text` are the fixed-width strings a clipped paint pass
/// slides against each other; `wheels` says how far each digit column has
/// slid. `value_text` is the fixed-width rendering of the continuous binding
/// `value`, for hosts that prefer to display the interpolated number directly.
#[derive(Clone, Debug, PartialEq)]
pub struct RollFrame {
    pub elapsed_ms: i64,
    /// Clamped interpolation parameter in `0.0..=1.0` (always `1.0` in
    /// `Instant` mode).
    pub progress: f32,
    /// Continuous value between the (sanitized) endpoints.
    pub value: f64,
    pub value_text: String,
    pub from_text: String,
    pub to_text: String,
    pub wheels: Vec<WheelFrame>,
}

/// Pure numeric roll between two values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NumberRoll {
    pub from: f64,
    pub to: f64,
    pub duration_ms: u64,
    pub mode: RollMode,
}

impl NumberRoll {
    /// A clamped roll taking `duration_ms` to travel from `from` to `to`.
    pub fn new(from: f64, to: f64, duration_ms: u64) -> Self {
        Self {
            from,
            to,
            duration_ms,
            mode: RollMode::Clamped,
        }
    }

    /// An instant roll: the target is already resolved at any sampled time.
    pub fn instant(from: f64, to: f64) -> Self {
        Self {
            from,
            to,
            duration_ms: 0,
            mode: RollMode::Instant,
        }
    }

    /// Override the mode (e.g. `NumberRoll::new(...).with_mode(Instant)`).
    pub fn with_mode(mut self, mode: RollMode) -> Self {
        self.mode = mode;
        self
    }

    /// Clamped interpolation parameter for a sample time.
    ///
    /// Negative `elapsed_ms` samples the time *before* the roll starts and
    /// therefore clamp to `0.0`. A zero duration resolves immediately.
    pub fn progress(&self, elapsed_ms: i64) -> f32 {
        match self.mode {
            RollMode::Instant => 1.0,
            RollMode::Clamped => {
                if self.duration_ms == 0 {
                    return 1.0;
                }
                let t = elapsed_ms as f64 / self.duration_ms as f64;
                t.clamp(0.0, 1.0) as f32
            }
        }
    }

    /// Continuous value at a sample time. Outside the roll window this is
    /// exactly one of the input endpoints, never a reconstructed value.
    pub fn value_at(&self, elapsed_ms: i64) -> f64 {
        self.value_from_progress(self.progress(elapsed_ms))
    }

    /// Full frame recipe at a sample time: value, fixed-width text and the
    /// per-column vertical slide for a clipped drum-roll paint.
    pub fn frame_at(&self, elapsed_ms: i64) -> RollFrame {
        let progress = self.progress(elapsed_ms);
        let value = self.value_from_progress(progress);

        let from_text = format_value(finite_or_zero(self.from));
        let to_text = format_value(finite_or_zero(self.to));
        let value_text = format_value(value);
        // Constant width is the data-side analogue of `tabular-nums`: the
        // digit columns never shift sideways while they slide vertically.
        let width = from_text.len().max(to_text.len()).max(value_text.len());
        let from_text = pad_numeric(&from_text, width);
        let to_text = pad_numeric(&to_text, width);
        let value_text = pad_numeric(&value_text, width);

        let wheels = digit_wheels(&from_text, &to_text, progress);
        RollFrame {
            elapsed_ms,
            progress,
            value,
            value_text,
            from_text,
            to_text,
            wheels,
        }
    }

    fn value_from_progress(&self, progress: f32) -> f64 {
        let from = finite_or_zero(self.from);
        let to = finite_or_zero(self.to);
        let p = progress as f64;
        if p <= 0.0 {
            from
        } else if p >= 1.0 {
            to
        } else {
            // A convex combination cannot overflow, even for extreme
            // opposite-sign endpoints where `to - from` would.
            (1.0 - p) * from + p * to
        }
    }
}

/// Map a non-finite endpoint to `0.0` before any math touches it.
fn finite_or_zero(x: f64) -> f64 {
    if x.is_finite() { x } else { 0.0 }
}

/// One decimal place keeps the decimal point in a stable column.
fn format_value(value: f64) -> String {
    format!("{value:.1}")
}

/// Left-pad a numeric string with zeros, keeping a leading minus sign in front.
fn pad_numeric(text: &str, width: usize) -> String {
    let missing = width.saturating_sub(text.len());
    if missing == 0 {
        return text.to_owned();
    }
    let zeros = "0".repeat(missing);
    match text.strip_prefix('-') {
        Some(rest) => format!("-{zeros}{rest}"),
        None => format!("{zeros}{text}"),
    }
}

/// Pair up the digit columns of two equal-width fixed-width strings.
fn digit_wheels(from: &str, to: &str, offset: f32) -> Vec<WheelFrame> {
    let mut wheels = Vec::new();
    for (a, b) in from.bytes().zip(to.bytes()) {
        if !a.is_ascii_digit() || !b.is_ascii_digit() {
            continue;
        }
        let from_digit = a - b'0';
        let to_digit = b - b'0';
        wheels.push(WheelFrame {
            column: wheels.len(),
            from_digit,
            to_digit,
            offset,
            wheel_position: from_digit as f32 + (to_digit as f32 - from_digit as f32) * offset,
        });
    }
    wheels
}

/// Per-character visibility/offset state at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharState {
    pub index: usize,
    /// Absolute reveal start time for this character.
    pub start_ms: u64,
    /// Fade-in progress in `0.0..=1.0`.
    pub alpha: f32,
    /// Vertical offset in logical pixels; reaches `0.0` when fully revealed.
    pub offset_y: f32,
}

impl CharState {
    /// `true` once this character is completely visible.
    pub fn is_revealed(&self) -> bool {
        self.alpha >= 1.0
    }
}

/// Deterministic per-character reveal schedule.
///
/// Character `i` starts at `start_ms + i * interval_ms` and fades/slides in
/// over `reveal_ms`. All timestamp arithmetic is saturating, so no hostile
/// input can wrap a start time back to a small value and break ordering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStagger {
    pub char_count: usize,
    pub interval_ms: u64,
    pub reveal_ms: u64,
    pub start_ms: u64,
    pub slide_px: f32,
}

impl TextStagger {
    /// A stagger beginning at time zero with a default 8px slide-in.
    pub fn new(char_count: usize, interval_ms: u64, reveal_ms: u64) -> Self {
        Self {
            char_count,
            interval_ms,
            reveal_ms,
            start_ms: 0,
            slide_px: 8.0,
        }
    }

    pub fn with_start_ms(mut self, start_ms: u64) -> Self {
        self.start_ms = start_ms;
        self
    }

    pub fn with_slide_px(mut self, slide_px: f32) -> Self {
        self.slide_px = slide_px;
        self
    }

    /// Reveal start time of character `index`, or `None` if out of range.
    pub fn start_of(&self, index: usize) -> Option<u64> {
        if index >= self.char_count {
            return None;
        }
        let index = u64::try_from(index).unwrap_or(u64::MAX);
        Some(
            self.start_ms
                .saturating_add(index.saturating_mul(self.interval_ms)),
        )
    }

    /// State of one character at `now_ms`, or `None` if out of range.
    pub fn state_at(&self, index: usize, now_ms: u64) -> Option<CharState> {
        let start_ms = self.start_of(index)?;
        let alpha = if now_ms < start_ms {
            0.0
        } else if self.reveal_ms == 0 {
            1.0
        } else {
            let elapsed = now_ms - start_ms; // safe: now_ms >= start_ms
            (elapsed as f64 / self.reveal_ms as f64).clamp(0.0, 1.0) as f32
        };
        let slide = if self.slide_px.is_finite() {
            self.slide_px.max(0.0)
        } else {
            0.0
        };
        Some(CharState {
            index,
            start_ms,
            alpha,
            offset_y: slide * (1.0 - alpha),
        })
    }

    /// States for every character, in index order.
    pub fn states_at(&self, now_ms: u64) -> Vec<CharState> {
        (0..self.char_count)
            .filter_map(|i| self.state_at(i, now_ms))
            .collect()
    }

    /// Number of characters whose reveal start time has passed.
    pub fn started_count_at(&self, now_ms: u64) -> usize {
        (0..self.char_count)
            .filter(|&i| self.start_of(i).is_some_and(|start| now_ms >= start))
            .count()
    }

    /// Number of characters fully revealed (alpha == 1.0).
    pub fn revealed_count_at(&self, now_ms: u64) -> usize {
        (0..self.char_count)
            .filter(|&i| {
                self.state_at(i, now_ms)
                    .is_some_and(|state| state.is_revealed())
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f64, expected: f64, what: &str) {
        assert!(
            (actual - expected).abs() <= 1e-9,
            "{what}: expected {expected}, got {actual}"
        );
    }

    /// PIN (REQ-438): a changing numeric value really rolls through the
    /// interval — interior samples are distinct, strictly between the two
    /// endpoints, and monotonic. A stub that only emits endpoints fails.
    #[test]
    fn roll_produces_intermediate_values_between_old_and_new() {
        let roll = NumberRoll::new(12.0, 87.0, 200);
        let samples: Vec<(i64, f64)> = [0, 50, 100, 150, 200]
            .into_iter()
            .map(|t| (t, roll.value_at(t)))
            .collect();

        close(samples[0].1, 12.0, "start value");
        close(samples[4].1, 87.0, "end value");
        for &(_, value) in &samples[1..4] {
            assert!(
                12.0 < value && value < 87.0,
                "interior sample must be strictly between endpoints: {value}"
            );
        }
        // Distinct, strictly increasing interior frames (not a two-value stub).
        let interior: Vec<f64> = samples[1..4].iter().map(|&(_, v)| v).collect();
        close(interior[0], 30.75, "quarter value");
        close(interior[1], 49.5, "mid value");
        close(interior[2], 68.25, "three-quarter value");
        assert!(interior.windows(2).all(|w| w[0] < w[1]), "{interior:?}");

        // Descending rolls interpolate the other way, still strictly inside.
        let down = NumberRoll::new(87.0, 12.0, 200);
        let mid = down.value_at(100);
        assert!(12.0 < mid && mid < 87.0, "descending interior: {mid}");
        close(mid, 49.5, "descending mid");
    }

    /// PIN (REQ-438): at an intermediate frame the clip-cell recipe carries
    /// *both* the old and new value, and the changed digit column has both
    /// glyphs partially visible (old sliding out, new sliding in). A frame
    /// that only swaps text at the boundary fails this.
    #[test]
    fn roll_frame_shows_old_and_new_vertical_slide_in_clip_cell() {
        let roll = NumberRoll::new(12.0, 87.0, 200);
        let mid = roll.frame_at(100);
        assert_eq!(mid.from_text, "12.0");
        assert_eq!(mid.to_text, "87.0");
        assert_eq!(mid.value_text, "49.5");
        close(mid.progress as f64, 0.5, "mid progress");

        let rolling: Vec<WheelFrame> = mid.wheels.iter().copied().filter(|w| w.changes()).collect();
        let pairs: Vec<(u8, u8)> = rolling.iter().map(|w| (w.from_digit, w.to_digit)).collect();
        assert!(
            pairs.contains(&(2, 7)),
            "the ones digit 2 -> 7 must roll: {pairs:?}"
        );
        assert!(
            pairs.contains(&(1, 8)),
            "the tens digit 1 -> 8 must roll: {pairs:?}"
        );
        for wheel in &rolling {
            assert!(
                wheel.offset > 0.0 && wheel.offset < 1.0,
                "mid-wheel must be mid-slide: {:?}",
                wheel
            );
            assert!(wheel.old_visibility() > 0.0, "old glyph still in clip");
            assert!(wheel.new_visibility() > 0.0, "new glyph already in clip");
            close(
                wheel.old_visibility() as f64,
                0.5,
                "half of old glyph visible",
            );
            close(
                wheel.new_visibility() as f64,
                0.5,
                "half of new glyph visible",
            );
        }

        // Endpoint frames pin the slide fully to one glyph each.
        let start = roll.frame_at(0);
        let end = roll.frame_at(200);
        assert!(start.wheels.iter().all(|w| w.offset == 0.0));
        assert!(end.wheels.iter().all(|w| w.offset == 1.0));
        assert!(
            start
                .wheels
                .iter()
                .all(|w| w.old_visibility() == 1.0 && w.new_visibility() == 0.0)
        );
        assert!(
            end.wheels
                .iter()
                .all(|w| w.old_visibility() == 0.0 && w.new_visibility() == 1.0)
        );
    }

    /// PIN (REQ-438): clamped mode holds the exact endpoints outside the roll
    /// window (including samples taken before it) and never overshoots.
    #[test]
    fn roll_clamped_mode_holds_endpoints_and_never_overshoots() {
        let roll = NumberRoll::new(12.0, 87.0, 200);
        close(roll.progress(-50).into(), 0.0, "pre-start progress");
        close(roll.progress(1_000).into(), 1.0, "post-end progress");
        close(roll.value_at(-50), 12.0, "pre-start value");
        close(roll.value_at(1_000), 87.0, "post-end value");
        assert_eq!(roll.frame_at(-50).value_text, "12.0");
        assert_eq!(roll.frame_at(1_000).value_text, "87.0");

        // Zero duration in clamped mode is an immediate, single-frame roll.
        let immediate = NumberRoll::new(3.0, 9.0, 0);
        close(immediate.value_at(0), 9.0, "zero duration resolves at once");
        assert_eq!(immediate.frame_at(0).from_text, "3.0");
        assert_eq!(immediate.frame_at(0).to_text, "9.0");
    }

    /// PIN (REQ-438): instant mode emits the target at every sample, with no
    /// intermediate rolled values and all wheels fully slid in.
    #[test]
    fn roll_instant_mode_has_no_intermediate_frames() {
        let roll = NumberRoll::instant(12.0, 87.0);
        for t in [-1, 0, 25, 100, 999] {
            close(roll.value_at(t), 87.0, "instant value");
            close(roll.progress(t).into(), 1.0, "instant progress");
            let frame = roll.frame_at(t);
            assert_eq!(frame.value_text, "87.0");
            assert!(frame.wheels.iter().all(|w| w.offset == 1.0));
        }
        let values: Vec<f64> = [-1, 0, 25, 100, 999]
            .into_iter()
            .map(|t| roll.value_at(t))
            .collect();
        assert!(
            values.windows(2).all(|w| w[0] == w[1]),
            "instant roll must not vary: {values:?}"
        );
    }

    /// PIN (REQ-438): every frame keeps one fixed width (the tabular-nums
    /// data analogue) so digit columns do not jitter sideways mid-roll.
    #[test]
    fn roll_keeps_fixed_width_digit_columns() {
        let roll = NumberRoll::new(8.0, 1234.0, 90);
        let frames: Vec<RollFrame> = [0, 30, 60, 90]
            .into_iter()
            .map(|t| roll.frame_at(t))
            .collect();
        let widths: Vec<usize> = frames
            .iter()
            .flat_map(|f| [f.value_text.len(), f.from_text.len(), f.to_text.len()])
            .collect();
        assert!(
            widths.iter().all(|&w| w == widths[0]),
            "all widths must agree: {widths:?}"
        );
        assert_eq!(widths[0], 6, "1234.0 is six bytes");
        assert_eq!(frames[0].value_text, "0008.0");
        assert!(
            frames
                .iter()
                .all(|f| f.wheels.len() == frames[0].wheels.len())
        );
    }

    /// Non-finite endpoints, equal endpoints and extreme magnitudes all stay
    /// finite, parseable and deterministic.
    #[test]
    fn roll_sanitizes_non_finite_and_degenerate_inputs() {
        let nan = NumberRoll::new(f64::NAN, 10.0, 10);
        close(nan.value_at(0), 0.0, "NaN start -> 0");
        close(nan.value_at(10), 10.0, "finite end kept");

        let inf = NumberRoll::new(2.0, f64::INFINITY, 10);
        close(inf.value_at(10), 0.0, "inf end -> 0");

        let still = NumberRoll::new(7.0, 7.0, 10);
        assert_eq!(still.frame_at(5).value_text, "7.0");
        assert!(still.frame_at(5).wheels.iter().all(|w| !w.changes()));

        let extreme = NumberRoll::new(f64::MAX, -f64::MAX, 4);
        for t in 0..=4 {
            let frame = extreme.frame_at(t);
            assert!(
                frame.value.is_finite() && frame.value_text.parse::<f64>().is_ok(),
                "no NaN/inf: {frame:?}"
            );
        }
    }

    /// PIN (REQ-438): staggered characters reveal in index order over time —
    /// at every sample a growing prefix is visible and the rest are still
    /// fully transparent; a simultaneous reveal fails this.
    #[test]
    fn stagger_reveals_characters_in_order_over_time() {
        let stagger = TextStagger::new(4, 100, 50);
        assert_eq!(
            (0..4)
                .map(|i| stagger.start_of(i).unwrap())
                .collect::<Vec<_>>(),
            vec![0, 100, 200, 300]
        );

        let samples: Vec<(u64, Vec<f32>)> = [25, 125, 225, 350]
            .into_iter()
            .map(|t| {
                (
                    t,
                    stagger.states_at(t).into_iter().map(|s| s.alpha).collect(),
                )
            })
            .collect();
        assert_eq!(samples[0].1, vec![0.5, 0.0, 0.0, 0.0]);
        assert_eq!(samples[1].1, vec![1.0, 0.5, 0.0, 0.0]);
        assert_eq!(samples[2].1, vec![1.0, 1.0, 0.5, 0.0]);
        assert_eq!(samples[3].1, vec![1.0, 1.0, 1.0, 1.0]);

        let mut previous_prefix = 0;
        for (t, alphas) in &samples {
            let first_hidden = alphas
                .iter()
                .position(|&a| a == 0.0)
                .unwrap_or(alphas.len());
            assert!(
                alphas[..first_hidden].iter().all(|&a| a > 0.0),
                "visible prefix must be contiguous at {t}ms: {alphas:?}"
            );
            assert!(
                alphas[first_hidden..].iter().all(|&a| a == 0.0),
                "everything after the prefix must be hidden at {t}ms: {alphas:?}"
            );
            assert!(
                first_hidden >= previous_prefix,
                "reveal prefix must not shrink: {first_hidden} < {previous_prefix}"
            );
            previous_prefix = first_hidden;
        }
        assert!(
            samples
                .iter()
                .map(|(_, a)| a.iter().filter(|&&v| v > 0.0).count())
                .collect::<Vec<_>>()
                == vec![1, 2, 3, 4],
            "the visible prefix must grow one character at a time"
        );

        // Per-character alpha never decreases as time advances.
        for index in 0..4 {
            let series: Vec<f32> = [0, 25, 100, 125, 200, 225, 300, 350]
                .into_iter()
                .map(|t| stagger.state_at(index, t).unwrap().alpha)
                .collect();
            assert!(
                series.windows(2).all(|w| w[0] <= w[1]),
                "char {index} alpha must be monotone: {series:?}"
            );
        }
    }

    /// PIN (REQ-438): the offset schedule accompanies alpha — untouched
    /// characters sit at the full slide distance and fully revealed ones at 0.
    #[test]
    fn stagger_offsets_track_alpha_and_finish_at_zero() {
        let stagger = TextStagger::new(2, 40, 20).with_slide_px(12.0);
        let early = stagger.state_at(1, 0).unwrap();
        close(early.alpha.into(), 0.0, "not started alpha");
        close(early.offset_y.into(), 12.0, "not started offset");

        let mid = stagger.state_at(0, 10).unwrap();
        close(mid.alpha.into(), 0.5, "half revealed alpha");
        close(mid.offset_y.into(), 6.0, "half revealed offset");

        let done = stagger.state_at(0, 20).unwrap();
        assert!(done.is_revealed());
        close(done.offset_y.into(), 0.0, "revealed offset is zero");

        assert_eq!(stagger.started_count_at(0), 1);
        assert_eq!(stagger.revealed_count_at(0), 0);
        assert_eq!(stagger.started_count_at(40), 2);
        assert_eq!(stagger.revealed_count_at(60), 2);
        assert_eq!(stagger.states_at(10).len(), 2);
    }

    /// Degenerate staggers stay ordered and finite: empty/zero-interval/zero
    /// reveal cases, hostile start times and non-finite slide distances.
    #[test]
    fn stagger_degenerate_inputs_and_saturating_starts() {
        let empty = TextStagger::new(0, 10, 10);
        assert!(empty.states_at(0).is_empty());
        assert!(empty.start_of(0).is_none());
        assert!(empty.state_at(0, 0).is_none());

        let simultaneous = TextStagger::new(3, 0, 0);
        assert_eq!(
            (0..3)
                .map(|i| simultaneous.start_of(i).unwrap())
                .collect::<Vec<_>>(),
            vec![0, 0, 0]
        );
        assert!(simultaneous.states_at(0).iter().all(CharState::is_revealed));

        let late = TextStagger::new(3, u64::MAX, 10).with_start_ms(u64::MAX - 1);
        let starts: Vec<u64> = (0..3).map(|i| late.start_of(i).unwrap()).collect();
        assert_eq!(starts, vec![u64::MAX - 1, u64::MAX, u64::MAX]);
        assert!(starts.windows(2).all(|w| w[0] <= w[1]), "no wrap");

        let nan_slide = TextStagger::new(1, 0, 0).with_slide_px(f32::NAN);
        assert_eq!(nan_slide.state_at(0, 0).unwrap().offset_y, 0.0);
        let neg_slide = TextStagger::new(1, 0, 0).with_slide_px(-4.0);
        assert_eq!(neg_slide.state_at(0, 0).unwrap().offset_y, 0.0);
    }
}
