//! Ranged marker hit-testing and end-edge / band drag helpers (#112).

use super::*;

impl WidgetRenderer {
    pub(crate) fn hit_test_marker_end_edge(
        markers: &[crate::view::TimelineMarkerSpec],
        x: f64,
        time_to_x: impl Fn(f64) -> f64,
    ) -> Option<(usize, f64)> {
        for (index, marker) in markers.iter().enumerate().rev() {
            let Some(end) = marker.end else {
                continue;
            };
            if end <= marker.time {
                continue;
            }
            let ex = time_to_x(end);
            if (x - ex).abs() <= 5.0 {
                return Some((index, marker.time));
            }
        }
        None
    }

    pub(crate) fn drag_marker_move_or_range(
        &mut self,
        states: &mut ViewStateStore,
        target: &TimelineBounds,
        marker_index: usize,
        x: f64,
    ) -> TimelineDragUpdate {
        let time = self.timeline_time_at(states, target, x);
        let Some(prev) = target.markers.get(marker_index) else {
            return TimelineDragUpdate {
                id: target.id,
                scrub_time: None,
                navigation: None,
                marker_move: None,
                marker_range_change: None,
                loop_change: None,
                selection_change: None,
            };
        };
        let delta = time - prev.time;
        let changed = delta.abs() > 1e-9;
        let new_end = prev.end.map(|e| (e + delta).max(time));
        if changed {
            if let Some(bounds) = self
                .timeline_bounds
                .iter_mut()
                .find(|bounds| bounds.identity == target.identity)
                && let Some(marker) = bounds.markers.get_mut(marker_index)
            {
                marker.time = time;
                marker.end = new_end;
            }
            self.invalidate_paint_cache();
        }
        TimelineDragUpdate {
            id: target.id,
            scrub_time: None,
            navigation: None,
            marker_move: changed.then_some((marker_index, time)),
            marker_range_change: if changed && let Some(end) = new_end {
                Some((marker_index, time, end))
            } else {
                None
            },
            loop_change: None,
            selection_change: None,
        }
    }

    pub(crate) fn drag_marker_end_resize(
        &mut self,
        states: &mut ViewStateStore,
        target: &TimelineBounds,
        marker_index: usize,
        start_time: f64,
        x: f64,
    ) -> TimelineDragUpdate {
        let new_end = self.timeline_time_at(states, target, x).max(start_time);
        let changed = target
            .markers
            .get(marker_index)
            .and_then(|m| m.end)
            .is_none_or(|prev| (prev - new_end).abs() > 1e-9);
        if changed {
            if let Some(bounds) = self
                .timeline_bounds
                .iter_mut()
                .find(|bounds| bounds.identity == target.identity)
                && let Some(marker) = bounds.markers.get_mut(marker_index)
            {
                marker.end = Some(new_end);
            }
            self.invalidate_paint_cache();
        }
        TimelineDragUpdate {
            id: target.id,
            scrub_time: None,
            navigation: None,
            marker_move: None,
            marker_range_change: changed.then_some((marker_index, start_time, new_end)),
            loop_change: None,
            selection_change: None,
        }
    }
}
