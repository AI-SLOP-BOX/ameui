use super::super::*;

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
        let safe_duration = if duration.is_finite() {
            duration.max(0.0)
        } else {
            0.0
        };
        let visible = if width.is_finite() {
            (f64::from(width) / f64::from(zoom)).max(0.0)
        } else {
            0.0
        };
        let max_offset = (safe_duration - visible).max(0.0);
        let offset = if let Some(decl) = declared_offset {
            if decl.is_finite() {
                decl.clamp(0.0, max_offset)
            } else {
                0.0
            }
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

    /// Maps a pointer x to the timeline's time domain, clamped to `0..=duration`.
    pub(crate) fn timeline_time_at(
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
        let safe_dur = if target.duration.is_finite() {
            target.duration.max(0.0)
        } else {
            0.0
        };
        if !x.is_finite() || navigation.zoom <= 0.0 {
            return navigation.offset.clamp(0.0, safe_dur);
        }
        (navigation.offset
            + (x - f64::from(target.x + target.header_indent)).max(0.0)
                / f64::from(navigation.zoom))
        .min(safe_dur)
    }

    pub(super) fn timeline_scrub_to(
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
        let target = if to_start {
            0.0
        } else if duration.is_finite() {
            duration.max(0.0)
        } else {
            0.0
        };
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
        let safe_duration = if duration.is_finite() {
            duration.max(0.0)
        } else {
            0.0
        };
        let visible = if timeline_w.is_finite() {
            (f64::from(timeline_w) / f64::from(navigation.zoom)).max(0.0)
        } else {
            0.0
        };
        let max_offset = (safe_duration - visible).max(0.0);
        let desired = if to_start {
            0.0
        } else {
            safe_duration - visible
        };
        let clamped_offset = if desired.is_finite() {
            desired.clamp(0.0, max_offset)
        } else {
            0.0
        };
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
                !bounds.disabled
                    && contains_timeline(bounds, x, y)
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
        let safe_duration = if target.duration.is_finite() {
            target.duration.max(0.0)
        } else {
            0.0
        };
        let max_offset_for = |z: f32| {
            (safe_duration
                - if timeline_w.is_finite() {
                    (f64::from(timeline_w) / f64::from(z)).max(0.0)
                } else {
                    0.0
                })
            .max(0.0)
        };
        let (local_x, _) = paint_local_point(target.paint_transform, x, y);
        let next = if zoom_modifier {
            let anchor_local = (local_x - f64::from(target.x + target.header_indent)).max(0.0);
            let anchor_time = navigation.offset + anchor_local / f64::from(navigation.zoom);
            let factor = (1.0 - delta_y / 400.0) as f32;
            let zoom = if factor.is_finite() {
                (navigation.zoom * factor).clamp(0.1, 20_000.0)
            } else {
                navigation.zoom
            };
            let raw_offset = anchor_time - anchor_local / f64::from(zoom);
            let offset = if raw_offset.is_finite() {
                raw_offset.clamp(0.0, max_offset_for(zoom))
            } else {
                navigation.offset
            };
            crate::view::TimelineNavigation { zoom, offset }
        } else {
            let delta = if delta_x != 0.0 { delta_x } else { delta_y };
            let raw_offset = navigation.offset - delta / f64::from(navigation.zoom);
            let offset = if raw_offset.is_finite() {
                raw_offset.clamp(0.0, max_offset_for(navigation.zoom))
            } else {
                navigation.offset
            };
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
