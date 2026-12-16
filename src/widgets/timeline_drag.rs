use super::super::*;

impl WidgetRenderer {
    /// Continues the active timeline drag. Scrubbing reports the new playhead
    /// time, panning updates the offset, and marker/region drags report edit
    /// events, all through `TimelineDragUpdate`.
    pub fn update_timeline_drag(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        y: f64,
    ) -> Option<TimelineDragUpdate> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let (identity, mode) = match self.active_timeline.as_ref() {
            Some((identity, mode)) => (identity.clone(), mode.clone()),
            None => return None,
        };
        let index = self
            .timeline_bounds
            .iter()
            .position(|bounds| bounds.identity == identity)?;
        let target = self.timeline_bounds[index].clone();
        let (x, _) = paint_local_point(target.paint_transform, x, y);
        match mode {
            TimelineDragMode::Scrub => {
                let time = self.timeline_scrub_to(states, &target, x)?;
                Some(TimelineDragUpdate {
                    id: target.id,
                    scrub_time: Some(time),
                    navigation: None,
                    marker_move: None,
                    marker_range_change: None,
                    loop_change: None,
                    selection_change: None,
                })
            }
            TimelineDragMode::Pan {
                start_x,
                start_offset,
            } => {
                let navigation = self.timeline_navigation(
                    states,
                    &target.identity,
                    target.duration,
                    target.width - target.header_indent,
                    target.zoom,
                    target.offset,
                );
                let safe_duration = if target.duration.is_finite() {
                    target.duration.max(0.0)
                } else {
                    0.0
                };
                let visible = (f64::from(target.width - target.header_indent)
                    / f64::from(navigation.zoom))
                .max(0.0);
                let max_offset = if visible.is_finite() {
                    (safe_duration - visible).max(0.0)
                } else {
                    0.0
                };
                let raw_next = start_offset - (x - start_x) / f64::from(navigation.zoom);
                let next = if raw_next.is_finite() {
                    raw_next.clamp(0.0, max_offset)
                } else {
                    navigation.offset
                };
                let changed = (next - navigation.offset).abs() > 1e-9;
                if changed {
                    if let Ok(motion) = states
                        .state_for(&target.identity, crate::view::TimelineNavigation::default())
                        .map_err(|error| error.to_string())
                    {
                        motion.set(crate::view::TimelineNavigation {
                            zoom: navigation.zoom,
                            offset: next,
                        });
                    }
                    self.invalidate_paint_cache();
                }
                Some(TimelineDragUpdate {
                    id: target.id,
                    scrub_time: None,
                    navigation: if changed {
                        Some((navigation.zoom, next))
                    } else {
                        None
                    },
                    marker_move: None,
                    marker_range_change: None,
                    loop_change: None,
                    selection_change: None,
                })
            }
            TimelineDragMode::MoveMarker { marker_index } => {
                Some(self.drag_marker_move_or_range(states, &target, marker_index, x))
            }
            TimelineDragMode::ResizeMarkerEnd {
                marker_index,
                start_time,
            } => Some(self.drag_marker_end_resize(states, &target, marker_index, start_time, x)),
            TimelineDragMode::ResizeLoopStart { current_end } => {
                let time = self.timeline_time_at(states, &target, x);
                Some(self.timeline_region_drag(&target, true, (time.min(current_end), current_end)))
            }
            TimelineDragMode::ResizeLoopEnd { current_start } => {
                let time = self.timeline_time_at(states, &target, x);
                Some(self.timeline_region_drag(
                    &target,
                    true,
                    (current_start, time.max(current_start)),
                ))
            }
            TimelineDragMode::MoveLoop {
                loop_length,
                offset_to_start,
            } => {
                let time = self.timeline_time_at(states, &target, x);
                let safe_dur = if target.duration.is_finite() {
                    target.duration.max(0.0)
                } else {
                    0.0
                };
                let safe_len = if loop_length.is_finite() {
                    loop_length.max(0.0)
                } else {
                    0.0
                };
                let max_start = (safe_dur - safe_len).max(0.0);
                let raw = time - offset_to_start;
                let start = if raw.is_finite() {
                    raw.clamp(0.0, max_start)
                } else {
                    0.0
                };
                Some(self.timeline_region_drag(&target, true, (start, start + safe_len)))
            }
            TimelineDragMode::ResizeSelectionStart { current_end } => {
                let time = self.timeline_time_at(states, &target, x);
                Some(self.timeline_region_drag(
                    &target,
                    false,
                    (time.min(current_end), current_end),
                ))
            }
            TimelineDragMode::ResizeSelectionEnd { current_start } => {
                let time = self.timeline_time_at(states, &target, x);
                Some(self.timeline_region_drag(
                    &target,
                    false,
                    (current_start, time.max(current_start)),
                ))
            }
            TimelineDragMode::MoveSelection {
                selection_length,
                offset_to_start,
            } => {
                let time = self.timeline_time_at(states, &target, x);
                let safe_dur = if target.duration.is_finite() {
                    target.duration.max(0.0)
                } else {
                    0.0
                };
                let safe_len = if selection_length.is_finite() {
                    selection_length.max(0.0)
                } else {
                    0.0
                };
                let max_start = (safe_dur - safe_len).max(0.0);
                let raw = time - offset_to_start;
                let start = if raw.is_finite() {
                    raw.clamp(0.0, max_start)
                } else {
                    0.0
                };
                Some(self.timeline_region_drag(&target, false, (start, start + safe_len)))
            }
            TimelineDragMode::CreateLoop { anchor_time } => {
                let time = self.timeline_time_at(states, &target, x);
                let next = (anchor_time.min(time), anchor_time.max(time));
                Some(self.timeline_region_drag(&target, true, next))
            }
        }
    }

    /// Applies a loop/selection region drag edit to the live bounds for
    /// immediate paint feedback and reports the change once per moved value.
    fn timeline_region_drag(
        &mut self,
        target: &TimelineBounds,
        is_loop: bool,
        next: (f64, f64),
    ) -> TimelineDragUpdate {
        let current = if is_loop {
            target.loop_region
        } else {
            target.selection
        };
        let changed = match current {
            Some((start, end)) => (next.0 - start).abs() > 1e-9 || (next.1 - end).abs() > 1e-9,
            None => true,
        };
        if changed {
            if let Some(bounds) = self
                .timeline_bounds
                .iter_mut()
                .find(|bounds| bounds.identity == target.identity)
            {
                if is_loop {
                    bounds.loop_region = Some(next);
                } else {
                    bounds.selection = Some(next);
                }
            }
            self.invalidate_paint_cache();
        }
        TimelineDragUpdate {
            id: target.id,
            scrub_time: None,
            navigation: None,
            marker_move: None,
            marker_range_change: None,
            loop_change: if is_loop && changed { Some(next) } else { None },
            selection_change: if !is_loop && changed {
                Some(next)
            } else {
                None
            },
        }
    }

    /// Ends the active timeline drag. A scrub delivers its final playhead
    /// time; pans and marker/region edits deliver `None`.
    pub fn end_timeline_drag(
        &mut self,
        _states: &mut ViewStateStore,
    ) -> Option<(ViewId, Option<f64>)> {
        let (identity, mode) = self.active_timeline.take()?;
        match mode {
            TimelineDragMode::Scrub => {}
            _ => return Some((self.timeline_id(identity)?, None)),
        }
        let index = self
            .timeline_bounds
            .iter()
            .position(|bounds| bounds.identity == identity)?;
        let target = self.timeline_bounds[index].clone();
        Some((target.id, Some(target.playhead)))
    }

    fn timeline_id(&self, identity: crate::view::NodePath) -> Option<ViewId> {
        self.timeline_bounds
            .iter()
            .find(|bounds| bounds.identity == identity)
            .map(|bounds| bounds.id)
    }

    pub fn cancel_timeline_drag(&mut self) {
        self.active_timeline = None;
    }

    /// The focused timeline's identity path, for tests and focus checks.
    pub fn focused_timeline_identity(&self) -> Option<&crate::view::NodePath> {
        self.focused_timeline.as_ref()
    }
}
