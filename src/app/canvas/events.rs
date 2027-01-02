#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPointerPhase {
    Enter,
    Moved,
    Down,
    Up,
    Leave,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPointerKind {
    Mouse,
    Touch,
    Stylus,
}

use serde::{Deserialize, Serialize};

/// One time-ordered sample supplied by a native stylus event queue.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CanvasPointerSample {
    pub x: f64,
    pub y: f64,
    /// Normalized pressure in `[0, 1]`; `None` means the device did not report it.
    pub pressure: Option<f32>,
    /// Platform-normalized stylus tilt per axis in `[-1, 1]`; zero is perpendicular.
    pub tilt: Option<[f32; 2]>,
}

/// Extrapolate one predicted stylus sample from the last two coalesced samples.
///
/// The delta between the last two samples is treated as one sample interval,
/// so the prediction is `last + (last - previous)`. Pressure and tilt are
/// carried over from the last real sample: prediction never invents new sensor
/// values. Returns `None` when fewer than two samples exist or when either
/// source coordinate is not finite. A non-finite extrapolation is clamped to
/// the last finite coordinate, so the overlay can never draw at infinity.
// Wet-ink prediction/handoff contract (REQ-365). Consumed by unit tests until
// the low-latency overlay paints predicted points and commits them to the scene.
#[allow(dead_code)]
pub fn predict_next_stylus_point(samples: &[CanvasPointerSample]) -> Option<CanvasPointerSample> {
    if samples.len() < 2 {
        return None;
    }
    let previous = samples[samples.len() - 2];
    let last = samples[samples.len() - 1];
    if !previous.x.is_finite()
        || !previous.y.is_finite()
        || !last.x.is_finite()
        || !last.y.is_finite()
    {
        return None;
    }
    let mut predicted = last;
    let x = last.x + (last.x - previous.x);
    let y = last.y + (last.y - previous.y);
    if x.is_finite() {
        predicted.x = x;
    }
    if y.is_finite() {
        predicted.y = y;
    }
    Some(predicted)
}

/// Tracks how many coalesced samples have already been committed to the
/// canonical Canvas scene, so a wet-ink overlay can suppress points that the
/// committed scene now draws. The cursor only moves forward; callers start a
/// new stroke with `reset` so a fresh sample sequence is not mistaken for a
/// prefix of the previous one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(dead_code)]
pub struct StylusHandoffCursor {
    committed_samples: usize,
}

#[allow(dead_code)]
impl StylusHandoffCursor {
    /// Number of coalesced samples already handed off to the committed scene.
    pub fn committed_samples(&self) -> usize {
        self.committed_samples
    }

    /// Return the suffix of `samples` not yet committed, advancing the cursor.
    /// A repeated or shortened prefix yields an empty slice, so a point is
    /// never committed twice during handoff.
    pub fn take_uncommitted<'a>(
        &mut self,
        samples: &'a [CanvasPointerSample],
    ) -> &'a [CanvasPointerSample] {
        if samples.len() <= self.committed_samples {
            return &[];
        }
        let start = self.committed_samples;
        self.committed_samples = samples.len();
        &samples[start..]
    }

    /// Begin a new stroke, clearing the committed count.
    pub fn reset(&mut self) {
        self.committed_samples = 0;
    }
}

/// Pointer input delivered in logical coordinates relative to a Canvas slot.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasPointerEvent {
    pub phase: CanvasPointerPhase,
    pub kind: CanvasPointerKind,
    /// Present for native touch pointers; mouse input uses `None`.
    pub pointer_id: Option<u64>,
    pub x: f64,
    pub y: f64,
    pub button: Option<crate::event::PointerButton>,
    /// Normalized pressure in `[0, 1]`; `None` means the device did not report it.
    pub pressure: Option<f32>,
    /// Platform-normalized stylus tilt per axis in `[-1, 1]`; zero is perpendicular.
    pub tilt: Option<[f32; 2]>,
    /// Native samples coalesced into this event, in chronological order.
    pub coalesced_samples: Vec<CanvasPointerSample>,
    pub modifiers: crate::event::KeyModifiers,
    /// Consecutive-click count for `Down`/`Up` phases: 1 for a single click,
    /// 2 for a double click, 3 for a triple click. Clicks count as consecutive
    /// while they stay within 500ms and 2 logical px of the previous press on
    /// the same canvas. Other phases report `1`.
    pub click_count: u32,
    /// True while Space is held with the pointer over a canvas and no text
    /// editor owning keyboard input. Apps can use this for temporary pan tools.
    pub space_pressed: bool,
    /// Raw relative motion for this locked-drag event, in the pointing
    /// device's unspecified native units. Non-zero only on locked-drag delta
    /// events (REQ-543); ordinary hover/press events report `0.0`. Unlike
    /// `x`/`y` it is never clamped, so it can drive an infinite orbit.
    pub delta_x: f64,
    /// See [`Self::delta_x`] for the y component.
    pub delta_y: f64,
    /// True for delta events delivered while the canvas holds a
    /// `CursorGrabMode::Locked` grab. Hosts can use it to distinguish raw
    /// relative motion from a synthetic absolute hover event.
    pub locked: bool,
}

/// The accessibility role of one host-declared canvas content element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasItemRole {
    /// A playable or activatable region (clip, note, marker).
    Button,
    /// A value region with a textual value (fader, gain, temperature).
    Slider,
    /// An on/off region (mute, solo, visibility).
    CheckBox,
    /// A purely visual region (waveform thumbnail, map tile).
    Image,
    /// Descriptive text drawn inside the canvas (track label, ruler number).
    Label,
}

/// One screen-reader-visible element inside a host canvas. Bounds are
/// canvas-local logical pixels, matching `CanvasPointerEvent` coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasAccessibilityItem {
    pub label: String,
    pub role: CanvasItemRole,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Optional textual value (for example a fader's current gain).
    pub value: Option<String>,
    /// Optional tri-state selection for check-box-like regions.
    pub selected: Option<bool>,
    /// Optional hover tooltip text displayed when the pointer rests over this item.
    pub tooltip: Option<String>,
    /// Optional declarative action ID dispatched as `AmeEvent::ActionInvoked`
    /// when a primary click lands inside this `CanvasItemRole::Button` (REQ-673).
    pub action: Option<String>,
}

impl CanvasAccessibilityItem {
    /// Constructs a declarative clickable button region inside a canvas.
    pub fn button(
        label: impl Into<String>,
        action: impl Into<String>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> Self {
        Self {
            label: label.into(),
            role: CanvasItemRole::Button,
            x,
            y,
            width,
            height,
            value: None,
            selected: None,
            tooltip: None,
            action: Some(action.into()),
        }
    }
}

pub(crate) fn canvas_button_action_at(
    items: &[CanvasAccessibilityItem],
    x: f64,
    y: f64,
) -> Option<String> {
    items.iter().rev().find_map(|item| {
        if item.role != CanvasItemRole::Button {
            return None;
        }
        let action = item.action.as_ref()?;
        let ix = f64::from(item.x);
        let iy = f64::from(item.y);
        let iw = f64::from(item.width);
        let ih = f64::from(item.height);
        if x >= ix && x <= ix + iw && y >= iy && y <= iy + ih {
            Some(action.clone())
        } else {
            None
        }
    })
}

/// Accessibility or keyboard-focus action dispatched to a canvas item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanvasAccessibilityAction {
    Focus,
    Click,
    Increment,
    Decrement,
    SetValue(String),
}

/// Scroll-wheel input delivered in logical coordinates relative to a Canvas slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasScrollEvent {
    pub x: f64,
    pub y: f64,
    /// Logical-pixel scroll delta; positive values follow the platform event.
    pub delta_x: f64,
    pub delta_y: f64,
    pub modifiers: crate::event::KeyModifiers,
}

/// A native or multi-touch gesture recognized over a Canvas slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CanvasGestureKind {
    /// Relative magnification; positive values zoom in.
    Pinch {
        delta: f64,
        phase: crate::event::TouchPhase,
    },
    /// Logical-pixel movement of a multi-touch or trackpad pan gesture.
    Pan {
        delta_x: f64,
        delta_y: f64,
        phase: crate::event::TouchPhase,
    },
    /// Relative rotation in degrees.
    Rotate {
        delta_degrees: f32,
        phase: crate::event::TouchPhase,
    },
}

/// Gesture input delivered at the last known pointer position in Canvas-local
/// logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasGestureEvent {
    pub x: f64,
    pub y: f64,
    pub gesture: CanvasGestureKind,
    pub modifiers: crate::event::KeyModifiers,
}

/// Keyboard input delivered to a Canvas after it acquires pointer focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasKeyEvent {
    pub key: String,
    pub pressed: bool,
    pub repeat: bool,
    pub modifiers: crate::event::KeyModifiers,
}

/// An IME composition or commit event routed to a focused canvas slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanvasImeEvent {
    /// In-progress composition update (preedit text and character range).
    Preedit {
        text: String,
        cursor_range: Option<(usize, usize)>,
    },
    /// Text committed by the IME (or cleared on commit of empty text).
    Commit(String),
}

/// Caret geometry and styling helper for in-canvas text editors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasCaret {
    pub x: f64,
    pub y: f64,
    pub height: f64,
    pub width: f64,
}

impl Default for CanvasCaret {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            height: 16.0,
            width: 1.5,
        }
    }
}

/// Timing and complexity data for a successfully presented frame.
///
/// The runtime reports this on every presented frame, so applications and
/// development tools can track throughput and identify whether tree building,
/// UI recording, or GPU submission is responsible for a slow frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameMetrics {
    pub frame_index: u64,
    pub frames_per_second: f64,
    pub frame_interval_ms: f64,
    pub tree_build_ms: f64,
    pub ui_record_ms: f64,
    /// CPU time spent in the host's `draw_canvas` callbacks.
    pub canvas_record_ms: f64,
    /// Number of frames reusing the previously built view tree.
    pub reused_view_tree: bool,
    /// Calls to `CanvasContext::draw_texture` in this frame.
    pub canvas_texture_draws: usize,
    /// Source texture bytes referenced by `draw_texture`; this is an estimate,
    /// not a measurement of Vello atlas traffic or GPU execution.
    pub canvas_texture_bytes_referenced: usize,
    /// Canvas slots whose cached scene was replayed instead of re-recorded.
    pub canvas_scenes_reused: usize,
    /// CPU wall time for Vello rendering, queue submission, and presentation.
    /// This is not GPU execution time; timestamp-query profiling is not enabled.
    pub gpu_submit_ms: f64,
    /// Sum of synchronous handling time for primary pointer releases grouped
    /// before the next presented frame. `None` when no release was grouped.
    pub input_dispatch_ms: Option<f64>,
    /// Sum of the native callback work before dispatch for the grouped releases
    /// (native event-conversion and Ame's dispatch prelude; it excludes the
    /// synchronous dispatch itself). `None` when nothing was grouped.
    pub input_pre_dispatch_ms: Option<f64>,
    /// Number of primary pointer releases grouped into this frame's latency.
    pub input_release_count: Option<u32>,
    /// Sum of time delivering native `PointerUp` events to `App::on_event`.
    /// Not yet instrumented; `None` until a per-segment timer exists.
    pub input_app_event_ms: Option<f64>,
    /// Sum of time routing releases through retained widgets and callbacks.
    /// Not yet instrumented; `None` until a per-segment timer exists.
    pub input_widget_dispatch_ms: Option<f64>,
    /// Elapsed time from the first grouped primary release until the next
    /// successful render/present call. This excludes physical display scanout
    /// and GPU execution completion.
    pub input_to_present_ms: Option<f64>,
    /// Time from the native primary-release callback starting until Ame's
    /// redraw callback begins. This spans event conversion, dispatch, and
    /// event-loop scheduling before frame work.
    pub input_to_redraw_start_ms: Option<f64>,
    /// CPU wall time from the redraw callback beginning until the render and
    /// present calls return. GPU execution and physical scanout are not timed.
    pub redraw_to_present_return_ms: Option<f64>,
    /// Number of transient native-surface acquire failures retried between a
    /// primary release and its next successfully presented frame. The current
    /// window runtime does not retry surface acquisitions, so this is `None`.
    pub surface_retry_count: Option<u32>,
    pub node_count: usize,
    /// Cache occupancy tracked by Ame; excludes allocator and GPU driver memory.
    pub cache: CacheMetrics,
    pub slow_frame: bool,
}

impl FrameMetrics {
    /// Time after synchronous release dispatch finishes and before redraw work
    /// starts. This includes the native callback tail and event-loop scheduling.
    pub fn input_to_redraw_wait_ms(&self) -> Option<f64> {
        let redraw_start = self.input_to_redraw_start_ms?;
        let dispatch = self.input_dispatch_ms?;
        let pre_dispatch = self.input_pre_dispatch_ms.unwrap_or_default();
        if !redraw_start.is_finite() || !dispatch.is_finite() || !pre_dispatch.is_finite() {
            return None;
        }
        Some((redraw_start - pre_dispatch - dispatch).max(0.0))
    }

    /// Portion of redraw-to-present wall time beyond measured tree, scene, and
    /// render work. This includes presentation overhead, not physical scanout.
    pub fn redraw_present_overhead_ms(&self) -> Option<f64> {
        let redraw_to_present = self.redraw_to_present_return_ms?;
        let frame_work =
            self.tree_build_ms + self.ui_record_ms + self.canvas_record_ms + self.gpu_submit_ms;
        if !redraw_to_present.is_finite() || !frame_work.is_finite() {
            return None;
        }
        Some((redraw_to_present - frame_work).max(0.0))
    }

    /// Time from a primary pointer release to presentation that is not
    /// accounted for by synchronous input dispatch or measured frame work.
    /// This residual includes event-loop scheduling and presentation overhead;
    /// it is useful for separating those delays from expensive UI recording.
    pub fn input_unaccounted_ms(&self) -> Option<f64> {
        if let (Some(queue), Some(present)) = (
            self.input_to_redraw_wait_ms(),
            self.redraw_present_overhead_ms(),
        ) {
            return Some(queue + present);
        }
        let dispatch = self.input_dispatch_ms?;
        let pre_dispatch = self.input_pre_dispatch_ms.unwrap_or_default();
        let total = self.input_to_present_ms?;
        let frame_work =
            self.tree_build_ms + self.ui_record_ms + self.canvas_record_ms + self.gpu_submit_ms;
        if !dispatch.is_finite()
            || !pre_dispatch.is_finite()
            || !total.is_finite()
            || !frame_work.is_finite()
        {
            return None;
        }
        Some((total - pre_dispatch - dispatch - frame_work).max(0.0))
    }
}

#[cfg(test)]
mod frame_metrics_tests {
    use super::FrameMetrics;

    #[test]
    fn input_timing_residual_separates_wait_from_dispatch_and_frame_work() {
        let metrics = FrameMetrics {
            tree_build_ms: 20.0,
            ui_record_ms: 30.0,
            canvas_record_ms: 10.0,
            gpu_submit_ms: 10.0,
            input_dispatch_ms: Some(100.0),
            input_pre_dispatch_ms: Some(10.0),
            input_to_present_ms: Some(1120.0),
            ..Default::default()
        };
        assert_eq!(metrics.input_unaccounted_ms(), Some(940.0));
        assert_eq!(FrameMetrics::default().input_unaccounted_ms(), None);
    }

    #[test]
    fn input_metrics_split_event_queue_delay_from_present_overhead() {
        let metrics = FrameMetrics {
            tree_build_ms: 20.0,
            ui_record_ms: 30.0,
            canvas_record_ms: 10.0,
            gpu_submit_ms: 10.0,
            input_dispatch_ms: Some(100.0),
            input_pre_dispatch_ms: Some(10.0),
            input_to_present_ms: Some(1120.0),
            input_to_redraw_start_ms: Some(1010.0),
            redraw_to_present_return_ms: Some(110.0),
            ..Default::default()
        };
        assert_eq!(metrics.input_to_redraw_wait_ms(), Some(900.0));
        assert_eq!(metrics.redraw_present_overhead_ms(), Some(40.0));
        assert_eq!(metrics.input_unaccounted_ms(), Some(940.0));

        let immediate = FrameMetrics {
            input_dispatch_ms: Some(4.0),
            input_pre_dispatch_ms: Some(2.0),
            input_to_redraw_start_ms: Some(6.0),
            redraw_to_present_return_ms: Some(3.0),
            ..Default::default()
        };
        assert_eq!(immediate.input_to_redraw_wait_ms(), Some(0.0));
        assert_eq!(immediate.redraw_present_overhead_ms(), Some(3.0));
    }
}

/// Accounted CPU-side cache usage for one presented frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheMetrics {
    /// Text measurement and rasterized text-image cache bytes.
    pub text_bytes: usize,
    /// Decoded raster and rasterized SVG cache bytes.
    pub image_bytes: usize,
    /// Decoded app asset cache bytes.
    pub asset_bytes: usize,
    /// Number of entries across the accounted measurement, text, image, and asset caches.
    pub entries: usize,
    /// Retained Vello scene fragments.
    pub scene_entries: usize,
    /// Reusable cosmic-text buffers. Their contents are not byte-accounted.
    pub text_buffers: usize,
}

impl CacheMetrics {
    /// Sum of accounted cache payload bytes, excluding allocator and GPU memory.
    pub fn tracked_bytes(self) -> usize {
        self.text_bytes
            .saturating_add(self.image_bytes)
            .saturating_add(self.asset_bytes)
    }
}

#[cfg(test)]
mod stylus_wet_ink_tests {
    use super::{CanvasPointerSample, StylusHandoffCursor, predict_next_stylus_point};

    fn sample(x: f64, y: f64) -> CanvasPointerSample {
        CanvasPointerSample {
            x,
            y,
            pressure: Some(0.5),
            tilt: None,
        }
    }

    #[test]
    fn predicted_stylus_samples_extend_past_last_coalesced_sample() {
        let samples = [sample(10.0, 20.0), sample(14.0, 26.0), sample(18.0, 32.0)];
        let predicted = predict_next_stylus_point(&samples).expect("three samples predict a point");

        // Movement direction is (+4, +6) per sample; the prediction advances
        // one more interval past the last real sample along that direction.
        assert!(predicted.x > 18.0, "x must extend past the last sample");
        assert!(predicted.y > 32.0, "y must extend past the last sample");
        assert_eq!(predicted.x, 22.0);
        assert_eq!(predicted.y, 38.0);
        assert!(predicted.x.is_finite() && predicted.y.is_finite());
        assert_eq!(predicted.pressure, samples[2].pressure);

        // A non-finite extrapolation is clamped back to the last real point.
        let huge = [sample(0.0, 0.0), sample(f64::MAX, f64::MAX)];
        let clamped = predict_next_stylus_point(&huge).expect("finite sources predict");
        assert_eq!(clamped.x, f64::MAX);
        assert_eq!(clamped.y, f64::MAX);

        // Fewer than two samples cannot establish an interval.
        assert_eq!(predict_next_stylus_point(&samples[..1]), None);
    }

    #[test]
    fn stylus_handoff_cursor_suppresses_duplicate_commits() {
        let mut cursor = StylusHandoffCursor::default();
        let first = [sample(0.0, 0.0), sample(1.0, 1.0)];

        let uncommitted = cursor.take_uncommitted(&first);
        assert_eq!(uncommitted.len(), 2);
        assert_eq!(cursor.committed_samples(), 2);

        // Replaying the same prefix commits nothing a second time.
        assert!(cursor.take_uncommitted(&first).is_empty());

        // Only the genuinely new sample is handed off on the next batch.
        let second = [sample(0.0, 0.0), sample(1.0, 1.0), sample(2.0, 2.0)];
        let uncommitted = cursor.take_uncommitted(&second);
        assert_eq!(uncommitted.len(), 1);
        assert_eq!(uncommitted[0].x, 2.0);
        assert_eq!(cursor.committed_samples(), 3);

        // A shortened replay also yields nothing; a new stroke resets.
        assert!(cursor.take_uncommitted(&first).is_empty());
        cursor.reset();
        assert_eq!(cursor.committed_samples(), 0);
        assert_eq!(cursor.take_uncommitted(&first).len(), 2);
    }
}

/// Coalesces high-frequency `Moved` samples into one delivery per frame.
///
/// The first sample starts a window; samples inside the window are retained and
/// the most recent one becomes the delivered coordinate. The returned vector
/// contains the earlier samples, so hosts never lose intermediate motion.
#[derive(Debug, Clone, Default)]
pub struct CanvasMoveCoalescer {
    pending: Vec<CanvasPointerSample>,
    latest: Option<CanvasPointerSample>,
    window_started: bool,
}

impl CanvasMoveCoalescer {
    /// Add one sample. Returns the earlier samples when the window is ready to
    /// be delivered, `None` while the caller should wait for more motion.
    pub fn push(
        &mut self,
        sample: CanvasPointerSample,
        elapsed_ms: f64,
        budget_ms: f64,
    ) -> Option<Vec<CanvasPointerSample>> {
        if !self.window_started {
            self.window_started = true;
            self.latest = Some(sample);
            return None;
        }
        if elapsed_ms < budget_ms.max(0.0) {
            if let Some(previous) = self.latest.take() {
                self.pending.push(previous);
            }
            self.latest = Some(sample);
            return None;
        }
        let mut samples = std::mem::take(&mut self.pending);
        if let Some(previous) = self.latest.take() {
            samples.push(previous);
        }
        self.latest = Some(sample);
        Some(samples)
    }

    /// Drop any retained motion (pointer release, cancel, or capture loss).
    pub fn clear(&mut self) {
        self.pending.clear();
        self.latest = None;
        self.window_started = false;
    }
}

#[cfg(test)]
mod coalescer_tests {
    use super::*;

    fn sample(x: f64) -> CanvasPointerSample {
        CanvasPointerSample {
            x,
            y: 0.0,
            pressure: None,
            tilt: None,
        }
    }

    #[test]
    fn samples_inside_one_frame_are_merged() {
        let mut c = CanvasMoveCoalescer::default();
        assert_eq!(c.push(sample(1.0), 0.0, 8.0), None);
        assert_eq!(c.push(sample(2.0), 1.0, 8.0), None);
        assert_eq!(c.push(sample(3.0), 2.0, 8.0), None);
        let out = c.push(sample(4.0), 9.0, 8.0).expect("window ready");
        assert_eq!(
            out.iter().map(|s| s.x).collect::<Vec<_>>(),
            vec![1.0, 2.0, 3.0]
        );
    }

    #[test]
    fn clear_discards_retained_motion() {
        let mut c = CanvasMoveCoalescer::default();
        c.push(sample(1.0), 0.0, 8.0);
        c.push(sample(2.0), 1.0, 8.0);
        c.clear();
        assert_eq!(c.push(sample(5.0), 0.0, 8.0), None);
        assert_eq!(c.push(sample(6.0), 9.0, 8.0).map(|v| v.len()), Some(1));
    }
}
