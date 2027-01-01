//! REQ-543 — generic level meter: multi-channel, scale ticks, peak hold,
//! overload state, hold release, vertical/horizontal orientation, and value
//! updates that never reflow layout.
//!
//! This is a self-contained, `std`-only algorithm slice. It deliberately does
//! no painting, touches no view/layout state and knows nothing about `.ame`.
//! The host feeds raw levels plus a monotonic millisecond clock into
//! [`MeterChannel::sample`] (or [`LevelMeter::sample`]) and reads back two
//! distinct kinds of output:
//!
//! * [`LevelMeter::geometry`] — **layout only**: the outer bounds, one fixed
//!   rect per channel, and the scale-tick positions. It is a pure function of
//!   the configuration, channel count and the bounds supplied at construction;
//!   it never reads a level, a peak or the clock. This is what makes a value
//!   update a paint-only change: calling `sample` cannot perturb it.
//! * [`LevelMeter::fill_rect`] / [`LevelMeter::peak_rect`] — the **painted
//!   value**: the filled portion of a channel and the held-peak marker. These
//!   move on every sample while the layout above stays byte-for-byte equal.
//!
//! Peak-hold model (documented so host wiring is unambiguous):
//! * A new maximum latches `peak` and re-arms `hold_until = now + hold_ms`
//!   (saturating). Samples that do **not** set a new maximum never extend the
//!   hold window — only a fresh maximum does.
//! * While `now < hold_until` the peak is held at its latched value.
//! * Once `now >= hold_until` the hold is **released**: the peak falls back to
//!   the current live level on that sample. [`MeterChannel::release_hold`]
//!   performs the same release on demand.
//! * `overload` is a latched warning: it turns on when a level exceeds the
//!   configured `ceiling` and stays on until [`MeterChannel::clear_overload`].
//!
//! A smooth, time-based fall of the released marker is a paint/animation
//! concern and is intentionally not modelled here (see the report's residual
//! section). The pure slice pins the *decision* of when the peak stops holding
//! and what value it resolves to.
//!
//! Why the pins are discriminating:
//! * A value-update pin asserts `geometry()` is unchanged while `fill_rect()`
//!   moves. An implementation that stores the filled extent inside the layout
//!   (i.e. sizes the bar to its value) fails the geometry half of that pin.
//! * A hold-decay pin samples below the peak inside the window (peak must stay)
//!   and again after it (peak must drop to the live level). An implementation
//!   that decays immediately fails the first half; one that holds forever
//!   fails the second.
//! * Orientation, overload-latch and per-channel-independence pins reject the
//!   common shortcuts of ignoring direction, recomputing overload per sample
//!   and sharing one channel's state across all series.

/// Full-scale ceiling used when a caller supplies a non-positive / non-finite
/// ceiling. A raw level equal to this value is "0 dBFS".
pub const DEFAULT_CEILING: f32 = 1.0;
/// Peak-hold window (milliseconds) used by [`MeterConfig::with_defaults`].
pub const DEFAULT_HOLD_MS: u64 = 1200;
/// Number of scale ticks used by [`MeterConfig::with_defaults`].
pub const DEFAULT_TICKS: usize = 11;
/// Thickness (logical px) of the held-peak marker drawn across a channel.
pub const PEAK_MARKER_THICKNESS: f32 = 2.0;

/// Which way a meter's length axis runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// Channels sit side by side; fill grows bottom-to-top.
    Vertical,
    /// Channels stack top-to-bottom; fill grows left-to-right.
    Horizontal,
}

impl Orientation {
    /// Stable lowercase name for diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vertical => "vertical",
            Self::Horizontal => "horizontal",
        }
    }
}

/// Tunables shared by every channel of one meter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterConfig {
    pub orientation: Orientation,
    /// Number of scale ticks along the length axis (inclusive of both ends).
    /// `0` draws no ticks, `1` draws a single tick at the zero end.
    pub ticks: usize,
    /// Peak-hold window in milliseconds. `0` releases the peak immediately.
    pub hold_ms: u64,
    /// Raw level at/above full scale; levels strictly above it latch overload.
    /// Non-positive / non-finite values fall back to [`DEFAULT_CEILING`].
    pub ceiling: f32,
}

impl MeterConfig {
    pub const fn new(orientation: Orientation, ticks: usize, hold_ms: u64, ceiling: f32) -> Self {
        Self {
            orientation,
            ticks,
            hold_ms,
            ceiling,
        }
    }

    pub const fn with_defaults() -> Self {
        Self::new(
            Orientation::Vertical,
            DEFAULT_TICKS,
            DEFAULT_HOLD_MS,
            DEFAULT_CEILING,
        )
    }
}

impl Default for MeterConfig {
    fn default() -> Self {
        Self::with_defaults()
    }
}

/// Axis-aligned rectangle in logical pixels. Used both for the invariant
/// layout boxes and for the moving painted-value boxes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl MeterBounds {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// True when all four components are finite.
    pub fn is_finite(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
    }
}

/// Pure state of one meter channel.
///
/// The four documented state fields are public so hosts can inspect them;
/// `ceiling`/`hold_ms` are copied from the owning [`MeterConfig`] so the public
/// [`MeterChannel::sample`] keeps the requested two-argument signature.
#[derive(Debug, Clone, PartialEq)]
pub struct MeterChannel {
    /// Sanitized raw live level (never negative, never NaN).
    pub level: f32,
    /// Held peak in the same raw units as `level`.
    pub peak: f32,
    /// Absolute millisecond time at which the current hold window expires.
    pub hold_until: u64,
    /// Latched over-ceiling warning, cleared only by [`Self::clear_overload`].
    pub overload: bool,
    ceiling: f32,
    hold_ms: u64,
}

impl MeterChannel {
    pub fn new(ceiling: f32, hold_ms: u64) -> Self {
        Self {
            level: 0.0,
            peak: 0.0,
            hold_until: 0,
            overload: false,
            ceiling: sanitize_ceiling(ceiling),
            hold_ms,
        }
    }

    pub fn ceiling(&self) -> f32 {
        self.ceiling
    }

    pub fn hold_ms(&self) -> u64 {
        self.hold_ms
    }

    /// Feed one raw level sampled at monotonic time `now` (milliseconds).
    ///
    /// Non-finite / negative levels are sanitized. A new maximum latches the
    /// peak and re-arms the hold window; otherwise the peak is held until the
    /// window elapses, then released to the live level. A level above the
    /// ceiling latches `overload`.
    pub fn sample(&mut self, level: f32, now: u64) {
        let overloaded = level > self.ceiling || level == f32::INFINITY;
        let level = sanitize_level(level, self.ceiling);
        self.level = level;

        if level > self.peak {
            // Fresh maximum: latch it and (re)start the hold window. Only a
            // new maximum extends the hold, never a routine below-peak sample.
            self.peak = level;
            self.hold_until = now.saturating_add(self.hold_ms);
        } else if now >= self.hold_until {
            // Hold window elapsed: release the held peak to the live level.
            self.peak = level;
        }

        if overloaded {
            self.overload = true;
        }
    }

    /// Force an immediate hold release at `now`: the peak drops to the live
    /// level and the hold window is expired.
    pub fn release_hold(&mut self, now: u64) {
        self.hold_until = now;
        self.peak = self.level;
    }

    /// Clear the latched overload warning.
    pub fn clear_overload(&mut self) {
        self.overload = false;
    }

    /// Current level as a `0.0..=1.0` fraction of full scale.
    pub fn level_fraction(&self) -> f32 {
        fraction(self.level, self.ceiling)
    }

    /// Held-peak reading as a `0.0..=1.0` fraction of full scale.
    pub fn peak_fraction(&self) -> f32 {
        fraction(self.peak, self.ceiling)
    }

    /// Whether the peak is still inside its hold window at `now`.
    pub fn is_holding(&self, now: u64) -> bool {
        now < self.hold_until && self.peak >= self.level
    }
}

/// Layout-only result of [`LevelMeter::geometry`].
///
/// Every field is a function of config, channel count and construction bounds
/// only — never of a level, a peak or the clock.
#[derive(Debug, Clone, PartialEq)]
pub struct MeterGeometry {
    pub bounds: MeterBounds,
    pub orientation: Orientation,
    /// One invariant layout rect per channel.
    pub channel_rects: Vec<MeterBounds>,
    /// Normalized tick positions (`0.0..=1.0`) along the length axis.
    pub ticks: Vec<f32>,
    /// Physical tick-line rects derived from the ticks and the outer bounds.
    pub tick_rects: Vec<MeterBounds>,
}

/// A multi-channel level meter.
///
/// `bounds` is fixed at construction and never mutated by `sample`, which is
/// what guarantees a value update is a paint-only change.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelMeter {
    config: MeterConfig,
    channels: Vec<MeterChannel>,
    bounds: MeterBounds,
}

impl LevelMeter {
    /// Build a meter with `channel_count` channels (at least one) laid out
    /// inside `bounds`.
    pub fn new(config: MeterConfig, channel_count: usize, bounds: MeterBounds) -> Self {
        let count = channel_count.clamp(1, 1024);
        let channels = (0..count)
            .map(|_| MeterChannel::new(config.ceiling, config.hold_ms))
            .collect();
        Self {
            config,
            channels,
            bounds,
        }
    }

    pub fn config(&self) -> MeterConfig {
        self.config
    }

    pub fn channel_count(&self) -> usize {
        self.channels.len()
    }

    pub fn channel(&self, index: usize) -> &MeterChannel {
        &self.channels[index.min(self.channels.len().saturating_sub(1))]
    }

    pub fn channel_mut(&mut self, index: usize) -> &mut MeterChannel {
        let index = index.min(self.channels.len().saturating_sub(1));
        &mut self.channels[index]
    }

    fn clamped_channel(&self, channel: usize) -> usize {
        channel.min(self.channels.len().saturating_sub(1))
    }

    /// Update one channel and return its new painted fill fraction. Only that
    /// channel's state is touched; config and bounds are left untouched.
    /// Out-of-range indices clamp to the last channel, matching [`Self::channel`].
    pub fn sample(&mut self, channel: usize, level: f32, now: u64) -> f32 {
        let channel = self.clamped_channel(channel);
        self.channels[channel].sample(level, now);
        self.channels[channel].level_fraction()
    }

    /// Invariant layout. This is the value the completion condition pins as
    /// unchanged across a `sample` call.
    pub fn geometry(&self) -> MeterGeometry {
        let channel_rects = split_rects(self.bounds, self.channels.len(), self.config.orientation);
        let ticks = tick_positions(self.config.ticks);
        let tick_rects = tick_lines(self.bounds, &ticks, self.config.orientation);
        MeterGeometry {
            bounds: self.bounds,
            orientation: self.config.orientation,
            channel_rects,
            ticks,
            tick_rects,
        }
    }

    /// Painted fill fraction of a channel (`0.0..=1.0`).
    pub fn fill_fraction(&self, channel: usize) -> f32 {
        let channel = self.clamped_channel(channel);
        self.channels[channel].level_fraction()
    }

    /// Painted held-peak fraction of a channel (`0.0..=1.0`).
    pub fn peak_fraction(&self, channel: usize) -> f32 {
        let channel = self.clamped_channel(channel);
        self.channels[channel].peak_fraction()
    }

    /// The filled sub-rect of a channel — the painted value that moves on
    /// `sample`. Deliberately **not** part of [`Self::geometry`].
    pub fn fill_rect(&self, channel: usize) -> MeterBounds {
        let channel = self.clamped_channel(channel);
        let rect = self.geometry().channel_rects[channel];
        fill_rect_in(rect, self.fill_fraction(channel), self.config.orientation)
    }

    /// Thin marker rect for the held peak of a channel.
    pub fn peak_rect(&self, channel: usize) -> MeterBounds {
        let channel = self.clamped_channel(channel);
        let rect = self.geometry().channel_rects[channel];
        peak_rect_in(rect, self.peak_fraction(channel), self.config.orientation)
    }
}

// ---- pure helpers -------------------------------------------------------

fn sanitize_ceiling(ceiling: f32) -> f32 {
    if ceiling.is_finite() && ceiling > 0.0 {
        ceiling
    } else {
        DEFAULT_CEILING
    }
}

fn sanitize_level(level: f32, ceiling: f32) -> f32 {
    if level.is_nan() {
        0.0
    } else if level == f32::INFINITY {
        ceiling
    } else if level < 0.0 {
        0.0
    } else {
        level
    }
}

fn fraction(value: f32, ceiling: f32) -> f32 {
    let ceiling = sanitize_ceiling(ceiling);
    let value = if value.is_nan() { 0.0 } else { value };
    (value / ceiling).clamp(0.0, 1.0)
}

/// Divide the outer bounds into `count` equal channel rects along the axis
/// perpendicular to the fill direction.
fn split_rects(outer: MeterBounds, count: usize, orientation: Orientation) -> Vec<MeterBounds> {
    let count = count.max(1);
    (0..count)
        .map(|i| {
            let t0 = i as f32 / count as f32;
            let t1 = (i + 1) as f32 / count as f32;
            match orientation {
                Orientation::Vertical => MeterBounds::new(
                    outer.x + outer.width * t0,
                    outer.y,
                    outer.width * (t1 - t0),
                    outer.height,
                ),
                Orientation::Horizontal => MeterBounds::new(
                    outer.x,
                    outer.y + outer.height * t0,
                    outer.width,
                    outer.height * (t1 - t0),
                ),
            }
        })
        .collect()
}

/// `ticks` evenly spaced normalized positions from `0.0` to `1.0` inclusive.
fn tick_positions(ticks: usize) -> Vec<f32> {
    match ticks {
        0 => Vec::new(),
        1 => vec![0.0],
        n => (0..n).map(|i| i as f32 / (n - 1) as f32).collect(),
    }
}

fn tick_lines(outer: MeterBounds, ticks: &[f32], orientation: Orientation) -> Vec<MeterBounds> {
    ticks
        .iter()
        .map(|&t| {
            let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
            match orientation {
                // Vertical meters grow from the bottom, so tick 0 sits there.
                Orientation::Vertical => MeterBounds::new(
                    outer.x,
                    outer.y + outer.height * (1.0 - t),
                    outer.width,
                    0.0,
                ),
                Orientation::Horizontal => {
                    MeterBounds::new(outer.x + outer.width * t, outer.y, 0.0, outer.height)
                }
            }
        })
        .collect()
}

fn fill_rect_in(rect: MeterBounds, value: f32, orientation: Orientation) -> MeterBounds {
    let f = if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    };
    match orientation {
        Orientation::Vertical => {
            let h = rect.height * f;
            MeterBounds::new(rect.x, rect.y + rect.height - h, rect.width, h)
        }
        Orientation::Horizontal => {
            let w = rect.width * f;
            MeterBounds::new(rect.x, rect.y, w, rect.height)
        }
    }
}

fn peak_rect_in(rect: MeterBounds, value: f32, orientation: Orientation) -> MeterBounds {
    let f = if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    };
    let half = PEAK_MARKER_THICKNESS * 0.5;
    match orientation {
        Orientation::Vertical => MeterBounds::new(
            rect.x,
            rect.y + rect.height * (1.0 - f) - half,
            rect.width,
            PEAK_MARKER_THICKNESS,
        ),
        Orientation::Horizontal => MeterBounds::new(
            rect.x + rect.width * f - half,
            rect.y,
            PEAK_MARKER_THICKNESS,
            rect.height,
        ),
    }
}

#[cfg(test)]
#[path = "level_meter/tests.rs"]
mod tests;
