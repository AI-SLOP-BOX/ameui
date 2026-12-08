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
mod tests;
