use super::*;

impl WidgetRenderer {
    /// Reads (initializing if needed) a timeline's node-scoped navigation
    /// state, keeping the zoom inside its bounds and the pan offset inside
    /// the scrollable extent.
    pub(crate) fn timeline_navigation(
        &mut self,
        states: &mut ViewStateStore,
        identity: &crate::view::NodePath,
        duration: f64,
        width: f32,
        declared_zoom: Option<f32>,
        declared_offset: Option<f64>,
    ) -> crate::view::TimelineNavigation {
        let motion = states
            .state_for(identity, crate::view::TimelineNavigation::default())
            .map_err(|_| ())
            .unwrap_or_else(|_| unreachable!("state_for only fails on poisoned state"));
        let current = motion.get();
        // If declared_zoom is Some, it is controlled: use it directly.
        // Otherwise use the stored zoom, falling back to DEFAULT_TIMELINE_ZOOM.
        let zoom = if let Some(decl) = declared_zoom {
            if decl.is_finite() && decl >= 0.1 {
                decl.clamp(0.1, 20_000.0)
            } else {
                crate::view::DEFAULT_TIMELINE_ZOOM
            }
        } else if current.zoom.is_finite() && current.zoom >= 0.1 {
            current.zoom
        } else {
            crate::view::DEFAULT_TIMELINE_ZOOM
        };
        let safe_duration = if duration.is_finite() { duration.max(0.0) } else { 0.0 };
        let visible = if width.is_finite() { (f64::from(width) / f64::from(zoom)).max(0.0) } else { 0.0 };
        let max_offset = (safe_duration - visible).max(0.0);
        let offset = if let Some(decl) = declared_offset {
            if decl.is_finite() { decl.clamp(0.0, max_offset) } else { 0.0 }
        } else if current.offset.is_finite() {
            current.offset.clamp(0.0, max_offset)
        } else {
            0.0
        };
        let next = crate::view::TimelineNavigation { zoom, offset };
        if next != current {
            motion.set(next);
        }
        next
    }

    /// Starts a timeline drag at the pointer: the ruler scrubs the playhead
    /// (returning the initial time), marker flags and region boundary handles
    /// start edit drags, painted region bands in the track area start move
    /// drags, and the remaining track area starts a pan. Double-clicking the
    /// ruler's empty tick area requests a marker add; double-clicking an
    /// existing marker flag requests its deletion (neither starts a drag).
    pub fn begin_timeline_drag(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        y: f64,
    ) -> Option<TimelinePressOutcome> {
        let target = self
            .timeline_bounds
            .iter()
            .rev()
            .find(|bounds| {
                !bounds.disabled
                    && contains_timeline(bounds, x, y)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })?
            .clone();
        let now = Instant::now();
        let is_double_click =
            self.last_timeline_press
                .as_ref()
                .is_some_and(|(at, px, py, identity)| {
                    *identity == target.identity
                        && now.saturating_duration_since(*at)
                            <= std::time::Duration::from_millis(500)
                        && (x - px) * (x - px) + (y - py) * (y - py) <= 16.0
                });
        self.last_timeline_press = Some((now, x, y, target.identity.clone()));
        if y < f64::from(target.y + target.ruler_height) {
            let navigation = self.timeline_navigation(
                states,
                &target.identity,
                target.duration,
                target.width - target.header_indent,
                target.zoom,
                target.offset,
            );
            let time_to_x = |t: f64| -> f64 {
                f64::from(target.x + target.header_indent)
                    + (t - navigation.offset) * f64::from(navigation.zoom)
            };

            // Hit test markers first (flag box: marker_x - 4px to marker_x + 40px)
            let mut hit_marker: Option<usize> = None;
            for (index, marker) in target.markers.iter().enumerate().rev() {
                let mx = time_to_x(marker.time);
                if x >= mx - 4.0 && x <= mx + 40.0 {
                    hit_marker = Some(index);
                    break;
                }
            }
            if let Some(marker_index) = hit_marker {
                if is_double_click {
                    self.last_timeline_press = None;
                    return Some(TimelinePressOutcome::MarkerDelete {
                        id: target.id,
                        index: marker_index,
                    });
                }
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::MoveMarker { marker_index },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }

            // Hit test loop region boundary handles (start / end edges +- 5px).
            // The band interior stays scrubbable in the ruler; dragging the
            // painted band in the track area moves the whole region instead.
            if let Some((l_start, l_end)) = target.loop_region {
                let lx1 = time_to_x(l_start);
                let lx2 = time_to_x(l_end);
                if (x - lx1).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeLoopStart { current_end: l_end },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                } else if (x - lx2).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeLoopEnd {
                            current_start: l_start,
                        },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                }
            }

            // Hit test selection range handles (start / end edges +- 5px)
            if let Some((s_start, s_end)) = target.selection {
                let sx1 = time_to_x(s_start);
                let sx2 = time_to_x(s_end);
                if (x - sx1).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeSelectionStart { current_end: s_end },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                } else if (x - sx2).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeSelectionEnd {
                            current_start: s_start,
                        },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                }
            }

            if is_double_click {
                self.last_timeline_press = None;
                let time = self.timeline_time_at(states, &target, x);
                return Some(TimelinePressOutcome::MarkerAdd {
                    id: target.id,
                    time,
                });
            }
            self.active_timeline = Some((target.identity.clone(), TimelineDragMode::Scrub));
            let time = self.timeline_scrub_to(states, &target, x)?;
            Some(TimelinePressOutcome::Drag {
                id: target.id,
                scrub_time: Some(time),
            })
        } else {
            let navigation = self.timeline_navigation(
                states,
                &target.identity,
                target.duration,
                target.width - target.header_indent,
                target.zoom,
                target.offset,
            );
            let time_to_x = |t: f64| -> f64 {
                f64::from(target.x + target.header_indent)
                    + (t - navigation.offset) * f64::from(navigation.zoom)
            };
            let time_at_x = |x: f64| -> f64 {
                navigation.offset
                    + (x - f64::from(target.x + target.header_indent)) / f64::from(navigation.zoom)
            };
            // The painted bands own their edges and interior in the track
            // area; dragging outside any region pans the view.
            if let Some((l_start, l_end)) = target.loop_region {
                let lx1 = time_to_x(l_start);
                let lx2 = time_to_x(l_end);
                if (x - lx1).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeLoopStart { current_end: l_end },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                } else if (x - lx2).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeLoopEnd {
                            current_start: l_start,
                        },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                }
            }
            if let Some((s_start, s_end)) = target.selection {
                let sx1 = time_to_x(s_start);
                let sx2 = time_to_x(s_end);
                if (x - sx1).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeSelectionStart { current_end: s_end },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                } else if (x - sx2).abs() <= 5.0 {
                    self.active_timeline = Some((
                        target.identity.clone(),
                        TimelineDragMode::ResizeSelectionEnd {
                            current_start: s_start,
                        },
                    ));
                    return Some(TimelinePressOutcome::Drag {
                        id: target.id,
                        scrub_time: None,
                    });
                }
            }
            // Selection is painted above the loop band, so its interior wins
            // the hit test where the two overlap.
            if let Some((s_start, s_end)) = target.selection
                && x > time_to_x(s_start) + 5.0
                && x < time_to_x(s_end) - 5.0
            {
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::MoveSelection {
                        selection_length: s_end - s_start,
                        offset_to_start: time_at_x(x) - s_start,
                    },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            if let Some((l_start, l_end)) = target.loop_region
                && x > time_to_x(l_start) + 5.0
                && x < time_to_x(l_end) - 5.0
            {
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::MoveLoop {
                        loop_length: l_end - l_start,
                        offset_to_start: time_at_x(x) - l_start,
                    },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            if target.loop_gesture_band {
                let anchor_time = self.timeline_time_at(states, &target, x);
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::CreateLoop { anchor_time },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            self.active_timeline = Some((
                target.identity.clone(),
                TimelineDragMode::Pan {
                    start_x: x,
                    start_offset: navigation.offset,
                },
            ));
            Some(TimelinePressOutcome::Drag {
                id: target.id,
                scrub_time: None,
            })
        }
    }

    /// Continues the active timeline drag. Scrubbing reports the new playhead
    /// time, panning updates the offset, and marker/region drags report edit
    /// events, all through `TimelineDragUpdate`.
    pub fn update_timeline_drag(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        _y: f64,
    ) -> Option<TimelineDragUpdate> {
        if !x.is_finite() {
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
        match mode {
            TimelineDragMode::Scrub => {
                let time = self.timeline_scrub_to(states, &target, x)?;
                Some(TimelineDragUpdate {
                    id: target.id,
                    scrub_time: Some(time),
                    navigation: None,
                    marker_move: None,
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
                let safe_duration = if target.duration.is_finite() { target.duration.max(0.0) } else { 0.0 };
                let visible = (f64::from(target.width - target.header_indent) / f64::from(navigation.zoom)).max(0.0);
                let max_offset = if visible.is_finite() { (safe_duration - visible).max(0.0) } else { 0.0 };
                let raw_next = start_offset - (x - start_x) / f64::from(navigation.zoom);
                let next = if raw_next.is_finite() { raw_next.clamp(0.0, max_offset) } else { navigation.offset };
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
                    loop_change: None,
                    selection_change: None,
                })
            }
            TimelineDragMode::MoveMarker { marker_index } => {
                let time = self.timeline_time_at(states, &target, x);
                let changed = target
                    .markers
                    .get(marker_index)
                    .is_some_and(|marker| (marker.time - time).abs() > 1e-9);
                if changed {
                    if let Some(bounds) = self
                        .timeline_bounds
                        .iter_mut()
                        .find(|bounds| bounds.identity == target.identity)
                        && let Some(marker) = bounds.markers.get_mut(marker_index)
                    {
                        marker.time = time;
                    }
                    self.invalidate_paint_cache();
                }
                Some(TimelineDragUpdate {
                    id: target.id,
                    scrub_time: None,
                    navigation: None,
                    marker_move: if changed {
                        Some((marker_index, time))
                    } else {
                        None
                    },
                    loop_change: None,
                    selection_change: None,
                })
            }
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
                let safe_dur = if target.duration.is_finite() { target.duration.max(0.0) } else { 0.0 };
                let safe_len = if loop_length.is_finite() { loop_length.max(0.0) } else { 0.0 };
                let max_start = (safe_dur - safe_len).max(0.0);
                let raw = time - offset_to_start;
                let start = if raw.is_finite() { raw.clamp(0.0, max_start) } else { 0.0 };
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
                let safe_dur = if target.duration.is_finite() { target.duration.max(0.0) } else { 0.0 };
                let safe_len = if selection_length.is_finite() { selection_length.max(0.0) } else { 0.0 };
                let max_start = (safe_dur - safe_len).max(0.0);
                let raw = time - offset_to_start;
                let start = if raw.is_finite() { raw.clamp(0.0, max_start) } else { 0.0 };
                Some(self.timeline_region_drag(&target, false, (start, start + safe_len)))
            }
            TimelineDragMode::CreateLoop { anchor_time } => {
                let time = self.timeline_time_at(states, &target, x);
                let next = (anchor_time.min(time), anchor_time.max(time));
                Some(self.timeline_region_drag(&target, true, next))
            }
        }
    }

    /// Maps a pointer x to the timeline's time domain, clamped to `0..=duration`.
    fn timeline_time_at(
        &mut self,
        states: &mut ViewStateStore,
        target: &TimelineBounds,
        x: f64,
    ) -> f64 {
        let navigation = self.timeline_navigation(
            states,
            &target.identity,
            target.duration,
            target.width - target.header_indent,
            target.zoom,
            target.offset,
        );
        let safe_dur = if target.duration.is_finite() { target.duration.max(0.0) } else { 0.0 };
        if !x.is_finite() || navigation.zoom <= 0.0 { return navigation.offset.clamp(0.0, safe_dur); }
        ((navigation.offset + (x - f64::from(target.x + target.header_indent)).max(0.0) / f64::from(navigation.zoom))).min(safe_dur)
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

    /// Jumps the focused timeline's playhead to `0` (Home) or `duration` (End).
    pub fn seek_focused_timeline(
        &mut self,
        states: &mut ViewStateStore,
        to_start: bool,
    ) -> Option<(ViewId, f64)> {
        let identity = self.focused_timeline.as_ref()?.clone();
        let index = self
            .timeline_bounds
            .iter()
            .position(|bounds| bounds.identity == identity)?;
        let (id, duration, width, playhead, bounds_zoom, bounds_offset, header_indent) = {
            let bounds = self.timeline_bounds.get(index)?;
            if bounds.disabled {
                return None;
            }
            (
                bounds.id,
                bounds.duration,
                bounds.width,
                bounds.playhead,
                bounds.zoom,
                bounds.offset,
                bounds.header_indent,
            )
        };
        let target = if to_start { 0.0 } else { duration };
        if target == playhead {
            return None;
        }
        // Keep the playhead inside the visible window after the jump.
        let timeline_w = (width - header_indent).max(0.0);
        let navigation = self.timeline_navigation(
            states,
            &identity,
            duration,
            timeline_w,
            bounds_zoom,
            bounds_offset,
        );
        let safe_duration = if duration.is_finite() { duration.max(0.0) } else { 0.0 };
        let visible = if timeline_w.is_finite() { (f64::from(timeline_w) / f64::from(navigation.zoom)).max(0.0) } else { 0.0 };
        let max_offset = (safe_duration - visible).max(0.0);
        let desired = if to_start { 0.0 } else { safe_duration - visible };
        let clamped_offset = if desired.is_finite() { desired.clamp(0.0, max_offset) } else { 0.0 };
        if let Ok(motion) = states
            .state_for(&identity, crate::view::TimelineNavigation::default())
            .map_err(|error| error.to_string())
        {
            motion.set(crate::view::TimelineNavigation {
                zoom: navigation.zoom,
                offset: clamped_offset,
            });
        }
        if let Some(bounds) = self.timeline_bounds.get_mut(index) {
            bounds.playhead = target;
        }
        self.invalidate_paint_cache();
        Some((id, target))
    }

    fn timeline_scrub_to(
        &mut self,
        states: &mut ViewStateStore,
        target: &TimelineBounds,
        x: f64,
    ) -> Option<f64> {
        let navigation = self.timeline_navigation(
            states,
            &target.identity,
            target.duration,
            target.width - target.header_indent,
            target.zoom,
            target.offset,
        );
        let local = (x - f64::from(target.x + target.header_indent)).max(0.0);
        let time = (navigation.offset + local / f64::from(navigation.zoom)).min(target.duration);
        if let Some(bounds) = self
            .timeline_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == target.identity)
        {
            bounds.playhead = time;
        }
        self.invalidate_paint_cache();
        Some(time)
    }

    /// Handles a wheel event over a timeline: plain scrolling pans by the
    /// delta, and a zoom modifier (Ctrl/⌘ wheel) zooms around the time under
    /// the cursor. Returns whether the timeline consumed the wheel and optional
    /// `(ViewId, zoom, offset)` navigation outcome.
    pub fn scroll_timeline_at(
        &mut self,
        states: &mut ViewStateStore,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        zoom_modifier: bool,
    ) -> (bool, Option<(ViewId, f32, f64)>) {
        let Some(target) = self
            .timeline_bounds
            .iter()
            .rev()
            .find(|bounds| {
                contains_timeline(bounds, x, y)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
            .cloned()
        else {
            return (false, None);
        };
        let timeline_w = (target.width - target.header_indent).max(0.0);
        let navigation = self.timeline_navigation(
            states,
            &target.identity,
            target.duration,
            timeline_w,
            target.zoom,
            target.offset,
        );
        if !delta_x.is_finite() || !delta_y.is_finite() {
            return (false, None);
        }
        let safe_duration = if target.duration.is_finite() { target.duration.max(0.0) } else { 0.0 };
        let visible = if timeline_w.is_finite() { (f64::from(timeline_w) / f64::from(navigation.zoom)).max(0.0) } else { 0.0 };
        let max_offset = (safe_duration - visible).max(0.0);
        let next = if zoom_modifier {
            let anchor_local = (x - f64::from(target.x + target.header_indent)).max(0.0);
            let anchor_time = navigation.offset + anchor_local / f64::from(navigation.zoom);
            let factor = (1.0 - delta_y / 400.0) as f32;
            let zoom = if factor.is_finite() { (navigation.zoom * factor).clamp(0.1, 20_000.0) } else { navigation.zoom };
            let raw_offset = anchor_time - anchor_local / f64::from(zoom);
            let offset = if raw_offset.is_finite() { raw_offset.clamp(0.0, max_offset) } else { navigation.offset };
            crate::view::TimelineNavigation { zoom, offset }
        } else {
            let delta = if delta_x != 0.0 { delta_x } else { delta_y };
            let raw_offset = navigation.offset - delta / f64::from(navigation.zoom);
            let offset = if raw_offset.is_finite() { raw_offset.clamp(0.0, max_offset) } else { navigation.offset };
            crate::view::TimelineNavigation {
                zoom: navigation.zoom,
                offset,
            }
        };
        if next == navigation {
            return (false, None);
        }
        if let Ok(motion) = states
            .state_for(&target.identity, crate::view::TimelineNavigation::default())
            .map_err(|error| error.to_string())
        {
            motion.set(next);
        }
        self.invalidate_paint_cache();
        (true, Some((target.id, next.zoom, next.offset)))
    }
}

#[cfg(test)]
mod loop_gesture_band_tests {
    use super::*;
    use crate::view::View;

    #[test]
    fn loop_gesture_band_creates_loop_region_from_none() {
        let tree = View::Timeline(
            crate::view::TimelineView::new(0.0, 16.0, 48)
                .ruler_height(28)
                .loop_gesture_band(true),
        )
        .build()
        .expect("timeline builds")
        .tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut vello::Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 480,
                    height: 80,
                },
                &mut states,
                &Theme::dark(),
                1.0,
            )
            .expect("timeline paints");
        let tb = renderer.timeline_bounds[0].clone();
        let band_y = f64::from(tb.y + tb.ruler_height + 4.0);
        let start_x = f64::from(tb.x) + 60.0;
        let end_x = f64::from(tb.x) + 180.0;
        let press = renderer
            .begin_timeline_drag(&mut states, start_x, band_y)
            .expect("drag starts in loop gesture band");
        assert!(matches!(
            press,
            TimelinePressOutcome::Drag {
                scrub_time: None,
                ..
            }
        ));
        let update = renderer
            .update_timeline_drag(&mut states, end_x, band_y)
            .expect("drag emits loop change");
        let (s, e) = update.loop_change.expect("loop_change populated");
        assert!(e > s, "created loop region has positive span: ({s}, {e})");
    }
}
