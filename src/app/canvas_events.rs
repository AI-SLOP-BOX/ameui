#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPointerPhase {
    Moved,
    Down,
    Up,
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
