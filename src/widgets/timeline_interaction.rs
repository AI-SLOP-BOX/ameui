use super::*;

#[path = "timeline_drag.rs"]
mod timeline_drag;
#[path = "timeline_navigation.rs"]
mod timeline_navigation;

impl WidgetRenderer {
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
        let (local_x, local_y) = paint_local_point(target.paint_transform, x, y);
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
        let time_at_x = |lx: f64| -> f64 {
            navigation.offset
                + (lx - f64::from(target.x + target.header_indent)) / f64::from(navigation.zoom)
        };
        if local_y < f64::from(target.y + target.ruler_height) {
            if let Some((marker_index, start_time)) =
                Self::hit_test_marker_end_edge(&target.markers, local_x, time_to_x)
            {
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::ResizeMarkerEnd {
                        marker_index,
                        start_time,
                    },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            // Hit test markers first (flag box: marker_x - 4px to marker_x + 40px)
            let mut hit_marker: Option<usize> = None;
            for (index, marker) in target.markers.iter().enumerate().rev() {
                let mx = time_to_x(marker.time);
                if local_x >= mx - 4.0 && local_x <= mx + 40.0 {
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

            if let Some(mode) = Self::hit_test_region_edges(&target, local_x, &time_to_x) {
                self.active_timeline = Some((target.identity.clone(), mode));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }

            if is_double_click {
                self.last_timeline_press = None;
                let time = self.timeline_time_at(states, &target, local_x);
                return Some(TimelinePressOutcome::MarkerAdd {
                    id: target.id,
                    time,
                });
            }
            self.active_timeline = Some((target.identity.clone(), TimelineDragMode::Scrub));
            let time = self.timeline_scrub_to(states, &target, local_x)?;
            Some(TimelinePressOutcome::Drag {
                id: target.id,
                scrub_time: Some(time),
            })
        } else {
            // The painted bands own their edges and interior in the track
            // area; dragging outside any region pans the view.
            if let Some(mode) = Self::hit_test_region_edges(&target, local_x, &time_to_x) {
                self.active_timeline = Some((target.identity.clone(), mode));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            // Selection is painted above the loop band, so its interior wins
            // the hit test where the two overlap.
            if let Some((s_start, s_end)) = target.selection
                && local_x > time_to_x(s_start) + 5.0
                && local_x < time_to_x(s_end) - 5.0
            {
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::MoveSelection {
                        selection_length: s_end - s_start,
                        offset_to_start: time_at_x(local_x) - s_start,
                    },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            if let Some((l_start, l_end)) = target.loop_region
                && local_x > time_to_x(l_start) + 5.0
                && local_x < time_to_x(l_end) - 5.0
            {
                self.active_timeline = Some((
                    target.identity.clone(),
                    TimelineDragMode::MoveLoop {
                        loop_length: l_end - l_start,
                        offset_to_start: time_at_x(local_x) - l_start,
                    },
                ));
                return Some(TimelinePressOutcome::Drag {
                    id: target.id,
                    scrub_time: None,
                });
            }
            if target.loop_gesture_band {
                let anchor_time = self.timeline_time_at(states, &target, local_x);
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
                    start_x: local_x,
                    start_offset: navigation.offset,
                },
            ));
            Some(TimelinePressOutcome::Drag {
                id: target.id,
                scrub_time: None,
            })
        }
    }

    fn hit_test_region_edges(
        target: &TimelineBounds,
        x: f64,
        time_to_x: &impl Fn(f64) -> f64,
    ) -> Option<TimelineDragMode> {
        if let Some((l_start, l_end)) = target.loop_region {
            if (x - time_to_x(l_start)).abs() <= 5.0 {
                return Some(TimelineDragMode::ResizeLoopStart { current_end: l_end });
            } else if (x - time_to_x(l_end)).abs() <= 5.0 {
                return Some(TimelineDragMode::ResizeLoopEnd {
                    current_start: l_start,
                });
            }
        }
        if let Some((s_start, s_end)) = target.selection {
            if (x - time_to_x(s_start)).abs() <= 5.0 {
                return Some(TimelineDragMode::ResizeSelectionStart { current_end: s_end });
            } else if (x - time_to_x(s_end)).abs() <= 5.0 {
                return Some(TimelineDragMode::ResizeSelectionEnd {
                    current_start: s_start,
                });
            }
        }
        None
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
