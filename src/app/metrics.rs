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
    /// CPU wall time for Vello rendering, queue submission, and presentation.
    /// This is not GPU execution time; timestamp-query profiling is not enabled.
    pub gpu_submit_ms: f64,
    /// Sum of synchronous handling time for primary pointer releases grouped
    /// before the next presented frame. `None` when no click triggered it.
    pub input_dispatch_ms: Option<f64>,
    /// Sum of native callback work before dispatch for the grouped releases.
    pub input_pre_dispatch_ms: Option<f64>,
    /// Number of primary pointer releases grouped into this frame's latency.
    pub input_release_count: Option<u32>,
    /// Sum of time delivering the native `PointerUp` events to `App::on_event`.
    pub input_app_event_ms: Option<f64>,
    /// Sum of time routing releases through retained widgets and callbacks.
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
    /// primary release and its next successfully presented frame.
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
