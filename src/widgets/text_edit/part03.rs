use super::*;

impl WidgetRenderer {
    /// Sets the largest horizontal scroll viewport to an absolute logical offset.
    pub(crate) fn request_primary_horizontal_scroll(
        &mut self,
        offset: f32,
    ) -> Option<(f32, f32, f32)> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?
            .clone();
        let target = finite_scroll_offset(offset, bounds.max_offset);
        let previous = bounds.motion.get();
        bounds.motion.set(ScrollMotion {
            offset: target,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            last_max_offset: bounds.max_offset,
            ..previous
        });
        self.invalidate_paint_cache();
        Some((target, bounds.width, bounds.max_offset))
    }

    pub fn touch_scroll_at_with_axes(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
    ) -> bool {
        if self.select_menu_can_scroll_at(x, y) {
            return self.scroll_select_menu_by_pixels_at(x, y, delta_y);
        }
        self.scroll_at_with_axes_kind(x, y, delta_x, delta_y, true, true)
    }

    pub(crate) fn scroll_at_with_axes_kind(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
        touch_drag: bool,
    ) -> bool {
        let using_captured_chain = touch_drag && self.active_touch_scroll_chain.is_some();
        let captured_text_area = touch_drag
            .then_some(self.active_touch_scroll_text_area.as_ref())
            .flatten()
            .cloned();
        if !using_captured_chain && self.pointer_blocked_by_overlay(x, y) {
            return false;
        }
        let (delta_x, delta_y) = self.lock_scroll_axis(delta_x, delta_y);
        let delta_y = delta_y * f64::from(self.scroll_physics.delta_scale);
        let delta_x = delta_x * f64::from(self.scroll_physics.delta_scale);
        let text_field_indices: Vec<usize> = if using_captured_chain {
            Vec::new()
        } else if self
            .text_field_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.text_field_bounds.len()).collect()
        } else {
            self.text_field_hit_index
                .candidates(
                    self.text_field_bounds.len(),
                    |index| {
                        let field = &self.text_field_bounds[index];
                        [field.x, field.y, field.width, field.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let text_area = if let Some(ref captured_id) = captured_text_area {
            self.text_field_bounds
                .iter()
                .find(|field| field.multiline && &field.identity == captured_id)
                .cloned()
        } else {
            text_field_indices
                .into_iter()
                .rev()
                .filter_map(|index| self.text_field_bounds.get(index))
                .find(|field| {
                    if !field.multiline || !self.overlay_allows_identity(&field.identity) {
                        return false;
                    }
                    let (local_x, local_y) =
                        super::hit_test::paint_local_point(field.paint_transform, x, y);
                    local_x >= f64::from(field.x)
                        && local_y >= f64::from(field.y)
                        && local_x < f64::from(field.x + field.width)
                        && local_y < f64::from(field.y + field.height)
                })
                .cloned()
        };
        if let Some(field) = text_area {
            if touch_drag && self.active_touch_scroll_text_area.is_none() {
                self.active_touch_scroll_text_area = Some(field.identity.clone());
            }
            let content_height = self.text_area_content_height(
                &field.value,
                (field.width - 24.0).max(1.0),
                field.font_size,
            );
            let max_offset = (content_height - (field.height - 24.0).max(1.0)).max(0.0);
            let previous = field.editor.get().vertical_scroll;
            let next = finite_scroll_offset(previous - delta_y as f32, max_offset);
            if next != previous {
                field.editor.update(|editor| editor.vertical_scroll = next);
                self.invalidate_paint_cache();
                return true;
            }
        }
        let now = self.animation_time_override.unwrap_or_else(Instant::now);
        let mut remaining_x = delta_x;
        let mut remaining_y = delta_y;
        let mut consumed = false;
        // Every viewport actually moved by this event is remembered so its
        // SyncScroll peers can follow once the scroll-bounds borrow ends.
        let mut scrolled_sources: Vec<(crate::view::NodePath, f32, f32)> = Vec::new();
        // Try nested scroll regions from the inside out. When an inner region
        // reaches an edge, pass only the unconsumed delta to its parent.
        let matching_bounds: Vec<_> = if let Some(captured) = self
            .active_touch_scroll_chain
            .as_ref()
            .filter(|_| touch_drag)
        {
            captured
                .iter()
                .filter_map(|identity| {
                    self.scroll_bounds
                        .iter()
                        .find(|bounds| &bounds.identity == identity)
                })
                .filter(|bounds| self.overlay_allows_identity(&bounds.identity))
                .collect()
        } else {
            let any_transformed = self
                .scroll_bounds
                .iter()
                .any(|b| b.paint_transform != vello::kurbo::Affine::IDENTITY);
            let scroll_candidates: Vec<usize> = if any_transformed {
                (0..self.scroll_bounds.len()).collect()
            } else {
                self.scroll_hit_index
                    .candidates(
                        self.scroll_bounds.len(),
                        |index| {
                            let bounds = &self.scroll_bounds[index];
                            [bounds.x, bounds.y, bounds.width, bounds.height]
                        },
                        x,
                        y,
                    )
                    .into_iter()
                    .collect()
            };
            let hit: Vec<_> = scroll_candidates
                .into_iter()
                .rev()
                .filter_map(|index| self.scroll_bounds.get(index))
                .filter(|bounds| {
                    let (lx, ly) =
                        crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                    self.overlay_allows_identity(&bounds.identity)
                        && lx >= f64::from(bounds.x)
                        && ly >= f64::from(bounds.y)
                        && lx < f64::from(bounds.x + bounds.width)
                        && ly < f64::from(bounds.y + bounds.height)
                        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
                })
                .collect();
            if touch_drag && !hit.is_empty() {
                self.active_touch_scroll_chain =
                    Some(hit.iter().map(|b| b.identity.clone()).collect());
            }
            hit
        };
        for (pos, bounds) in matching_bounds.iter().enumerate() {
            let scroll_delta = if bounds.horizontal {
                &mut remaining_x
            } else {
                &mut remaining_y
            };
            if *scroll_delta == 0.0 {
                continue;
            }
            let previous = bounds.motion.get();
            let requested = previous.offset + previous.overscroll - *scroll_delta as f32;
            let next_offset = finite_scroll_offset(requested, bounds.max_offset);
            let raw_overscroll = requested - next_offset;
            let extent = if bounds.horizontal {
                bounds.width
            } else {
                bounds.height
            };
            let has_scrollable_ancestor = matching_bounds[pos + 1..].iter().any(|ancestor| {
                if ancestor.horizontal != bounds.horizontal {
                    return false;
                }
                let offset = ancestor.motion.get().offset;
                if *scroll_delta < 0.0 {
                    offset + 0.001 < ancestor.max_offset
                } else {
                    offset > 0.001
                }
            });
            let next_overscroll = if has_scrollable_ancestor && raw_overscroll != 0.0 {
                0.0
            } else {
                elastic_overscroll(raw_overscroll, extent)
            };
            let actual_delta =
                next_offset + next_overscroll - previous.offset - previous.overscroll;
            if actual_delta == 0.0 {
                continue;
            }
            *scroll_delta += f64::from(actual_delta);
            consumed = true;
            let velocity = if precise {
                let elapsed = self
                    .last_scroll_event
                    .map(|last| now.duration_since(last).as_secs_f32())
                    .filter(|seconds| *seconds > 0.0 && *seconds < 0.15)
                    .unwrap_or(1.0 / 60.0);
                let blend = self.scroll_physics.velocity_blend;
                let retained = 1.0 - blend;
                let max_velocity = self
                    .scroll_fling_specs
                    .get(&bounds.identity)
                    .map_or(self.scroll_physics.max_velocity, |spec| spec.max_velocity);
                ((if previous.velocity.is_finite() {
                    previous.velocity
                } else {
                    0.0
                }) * retained
                    + actual_delta / elapsed * blend)
                    .clamp(-max_velocity, max_velocity)
            } else {
                0.0
            };
            bounds.motion.set(ScrollMotion {
                offset: next_offset,
                velocity,
                overscroll: next_overscroll,
                spring_velocity: 0.0,
                overscroll_held: touch_drag,
                restore_from: 0.0,
                restore_elapsed_ms: 0,
                ..previous
            });
            scrolled_sources.push((bounds.identity.clone(), next_offset, bounds.max_offset));
        }
        for (identity, offset, extent) in scrolled_sources {
            self.sync_scroll_source(&identity, offset, extent);
        }
        if !consumed {
            return false;
        }
        self.last_scroll_event = Some(now);
        self.last_animation_tick = Some(now);
        self.invalidate_paint_cache();
        true
    }

    pub(crate) fn lock_scroll_axis(&mut self, delta_x: f64, delta_y: f64) -> (f64, f64) {
        if delta_x == 0.0 && delta_y == 0.0 {
            return (delta_x, delta_y);
        }
        let now = self.animation_time_override.unwrap_or_else(Instant::now);
        let prior_lock = self.scroll_axis_lock.filter(|lock| {
            now.saturating_duration_since(lock.last_event) <= std::time::Duration::from_millis(160)
        });
        let horizontal = if let Some(lock) = prior_lock {
            let current = if lock.horizontal {
                delta_x.abs()
            } else {
                delta_y.abs()
            };
            let other = if lock.horizontal {
                delta_y.abs()
            } else {
                delta_x.abs()
            };
            if other > current * 1.6 && other >= 4.0 {
                !lock.horizontal
            } else {
                lock.horizontal
            }
        } else {
            delta_x.abs() > delta_y.abs()
        };
        self.scroll_axis_lock = Some(ScrollAxisLock {
            horizontal,
            last_event: now,
        });
        if horizontal {
            (delta_x, 0.0)
        } else {
            (0.0, delta_y)
        }
    }

    /// Reports whether a held pointer drag is close enough to a scroll edge to
    /// keep the native event loop ticking while the pointer stays still.
    pub fn has_drag_autoscroll_candidate(&mut self) -> bool {
        let Some(drag) = self.machines.drag.active_ref() else {
            return false;
        };
        let candidates = self.scroll_hit_index.candidates_transformed(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                (
                    [bounds.x, bounds.y, bounds.width, bounds.height],
                    bounds.paint_transform,
                )
            },
            drag.current_x(),
            drag.current_y(),
        );
        candidates.into_iter().rev().any(|index| {
            self.scroll_bounds.get(index).is_some_and(|bounds| {
                scroll_edge_speed(bounds, drag.current_x(), drag.current_y()).is_some()
            })
        })
    }

    /// Advances edge scrolling for an active pointer drag. The rate scales
    /// with proximity to the edge and is independent of display refresh rate.
    pub fn advance_drag_autoscroll(&mut self, now: Instant) -> bool {
        let Some(drag) = self.machines.drag.active_ref() else {
            self.last_drag_autoscroll_tick = None;
            return false;
        };
        let (x, y) = (drag.current_x(), drag.current_y());
        let elapsed = self
            .last_drag_autoscroll_tick
            .replace(now)
            .map(|last| now.duration_since(last).as_secs_f32().clamp(0.0, 0.05))
            .unwrap_or(0.0);
        if elapsed <= 0.0 {
            return false;
        }
        let candidates = self.scroll_hit_index.candidates_transformed(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                (
                    [bounds.x, bounds.y, bounds.width, bounds.height],
                    bounds.paint_transform,
                )
            },
            x,
            y,
        );
        for bounds in candidates
            .into_iter()
            .rev()
            .filter_map(|index| self.scroll_bounds.get(index))
        {
            let Some(speed) = scroll_edge_speed(bounds, x, y) else {
                continue;
            };
            let motion = bounds.motion.get();
            let next = finite_scroll_offset(motion.offset + speed * elapsed, bounds.max_offset);
            if next == motion.offset {
                continue;
            }
            bounds.motion.set(ScrollMotion {
                offset: next,
                velocity: 0.0,
                ..motion
            });
            self.last_animation_tick = Some(now);
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    /// Inject a raw out-of-bounds drag displacement into the primary vertical
    /// scroll view. Headless harnesses use this to exercise the same edge
    /// resistance path that live touch scrolling takes.
    pub(crate) fn request_primary_vertical_overscroll(&mut self, raw: f32) -> Option<f32> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| !bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?
            .clone();
        let displacement =
            overscroll::rubber_band_offset(raw, bounds.height, overscroll::RUBBER_BAND_RESISTANCE);
        let previous = bounds.motion.get();
        bounds.motion.set(ScrollMotion {
            offset: previous.offset,
            velocity: 0.0,
            overscroll: displacement,
            spring_velocity: 0.0,
            overscroll_held: displacement != 0.0,
            restore_from: 0.0,
            restore_elapsed_ms: 0,
            ..previous
        });
        self.last_animation_tick = Some(self.animation_time_override.unwrap_or_else(Instant::now));
        self.invalidate_paint_cache();
        Some(displacement)
    }

    /// Configure snapping on the primary vertical scroll view. Returns the
    /// snap point nearest the current offset when one is within `threshold`.
    pub(crate) fn configure_primary_scroll_snap(
        &mut self,
        points: &[f32],
        threshold: f32,
    ) -> Option<f32> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| !bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?;
        let previous = bounds.motion.get();
        let target = overscroll::nearest_snap_point(previous.offset, points, threshold);
        bounds.motion.set(ScrollMotion {
            snap_target: target,
            ..previous
        });
        self.invalidate_paint_cache();
        target
    }

    /// Current motion of the primary vertical scroll view, for headless pins.
    pub(crate) fn primary_vertical_scroll_motion(&self) -> Option<ScrollMotion> {
        self.scroll_bounds
            .iter()
            .filter(|bounds| !bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))
            .map(|bounds| bounds.motion.get())
    }

    /// Configure snapping on the primary horizontal scroll view (e.g. a card
    /// carousel). Returns the snap point nearest the current offset when one is
    /// within `threshold`.
    pub(crate) fn configure_primary_horizontal_scroll_snap(
        &mut self,
        points: &[f32],
        threshold: f32,
    ) -> Option<f32> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?;
        let previous = bounds.motion.get();
        let target = overscroll::nearest_snap_point(previous.offset, points, threshold);
        bounds.motion.set(ScrollMotion {
            snap_target: target,
            ..previous
        });
        self.invalidate_paint_cache();
        target
    }

    /// Current motion of the primary horizontal scroll view, for headless pins.
    pub(crate) fn primary_horizontal_scroll_motion(&self) -> Option<ScrollMotion> {
        self.scroll_bounds
            .iter()
            .filter(|bounds| bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))
            .map(|bounds| bounds.motion.get())
    }

    /// Maximum idle gap between the last drag sample and release before fling
    /// velocity is discarded (stationary hold before lifting).
    const TOUCH_FLING_STALE_AFTER: std::time::Duration = std::time::Duration::from_millis(120);

    /// Releases rubber-band displacement after the active finger lifts.
    /// Discards stale velocity if the finger paused stationary before release.
    pub fn end_touch_scroll(&mut self) -> bool {
        self.finish_touch_scroll(false)
    }

    /// Cancels an active touch scroll (cancellation, second-finger takeover, or
    /// focus loss), discarding fling velocity while still restoring overscroll.
    pub fn cancel_touch_scroll(&mut self) -> bool {
        self.finish_touch_scroll(true)
    }

    fn finish_touch_scroll(&mut self, cancelled: bool) -> bool {
        self.active_touch_scroll_text_area = None;
        self.active_touch_scroll_chain = None;
        let now = self.animation_time_override.unwrap_or_else(Instant::now);
        let stale_velocity = self
            .last_scroll_event
            .is_none_or(|last| now.saturating_duration_since(last) > Self::TOUCH_FLING_STALE_AFTER);
        let clear_velocity = cancelled || stale_velocity;
        let mut released = false;
        for bounds in &self.scroll_bounds {
            let motion = bounds.motion.get();
            if motion.overscroll_held {
                bounds.motion.set(ScrollMotion {
                    overscroll_held: false,
                    velocity: if clear_velocity { 0.0 } else { motion.velocity },
                    restore_from: motion.overscroll,
                    restore_elapsed_ms: 0,
                    ..motion
                });
                released = true;
            }
        }
        if released {
            self.last_animation_tick = Some(now);
            self.invalidate_paint_cache();
        }
        released
    }
}

#[path = "part03_animations_ime.rs"]
mod part03_animations_ime;

#[cfg(test)]
mod touch_drag_inertia_tests {
    use super::*;
    use crate::view::{NodePath, ScrollbarVisibility};
    use std::time::{Duration, Instant};

    #[test]
    fn touch_drag_holds_inertia_until_end_touch_scroll() {
        let mut renderer = WidgetRenderer::default();
        let state_ctx = crate::state::StateContext::default();
        let motion = state_ctx.state(ScrollMotion::default());
        renderer.scroll_bounds.push(ScrollBounds {
            identity: NodePath::default(),
            motion: motion.clone(),
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 200.0,
            max_offset: 800.0,
            horizontal: false,
            scrollbar: ScrollbarVisibility::Auto,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        let base = Instant::now();
        renderer.set_animation_time_override(Some(base));

        // First move establishes scroll timing and moves 20px upward (offset += 20px).
        assert!(renderer.touch_scroll_at_with_axes(100.0, 100.0, 0.0, -20.0));
        // Second move 16ms later computes a nonzero fling velocity while still dragging.
        let t1 = base + Duration::from_millis(16);
        renderer.set_animation_time_override(Some(t1));
        assert!(renderer.touch_scroll_at_with_axes(100.0, 100.0, 0.0, -20.0));
        let held = motion.get();
        assert!(held.overscroll_held, "active touch drag must hold inertia");
        assert!(held.offset > 0.0, "expected positive scroll offset");
        assert!(
            held.velocity.abs() > 0.0,
            "expected retained velocity for release"
        );

        // While finger is still held down, advancing several frames must NOT glide.
        for step in 2..=6 {
            let t = base + Duration::from_millis(step * 16);
            renderer.set_animation_time_override(Some(t));
            let changed = renderer.advance_scroll_animations(t);
            assert!(!changed, "fling must not advance while finger is dragging");
            assert_eq!(motion.get().offset, held.offset);
        }

        // Releasing the finger launches fling inertia from the retained velocity.
        assert!(renderer.end_touch_scroll());
        let t_release = base + Duration::from_millis(112);
        renderer.set_animation_time_override(Some(t_release));
        assert!(
            renderer.advance_scroll_animations(t_release),
            "expected fling to advance after release"
        );
        assert!(
            motion.get().offset > held.offset,
            "expected scroll offset to increase during fling after release"
        );
    }

    #[test]
    fn stationary_hold_discards_stale_fling_velocity_on_release() {
        let mut renderer = WidgetRenderer::default();
        let state_ctx = crate::state::StateContext::default();
        let motion = state_ctx.state(ScrollMotion::default());
        renderer.scroll_bounds.push(ScrollBounds {
            identity: NodePath::default(),
            motion: motion.clone(),
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 200.0,
            max_offset: 800.0,
            horizontal: false,
            scrollbar: ScrollbarVisibility::Auto,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        let base = Instant::now();
        renderer.set_animation_time_override(Some(base));
        assert!(renderer.touch_scroll_at_with_axes(100.0, 100.0, 0.0, -20.0));
        let t1 = base + Duration::from_millis(16);
        renderer.set_animation_time_override(Some(t1));
        assert!(renderer.touch_scroll_at_with_axes(100.0, 100.0, 0.0, -20.0));
        let held = motion.get();
        assert!(held.velocity.abs() > 0.0);

        // Hold stationary for 500ms before lifting.
        let t_release = t1 + Duration::from_millis(500);
        renderer.set_animation_time_override(Some(t_release));
        assert!(renderer.end_touch_scroll());
        assert_eq!(motion.get().velocity, 0.0);
        let t_next = t_release + Duration::from_millis(16);
        renderer.set_animation_time_override(Some(t_next));
        assert!(!renderer.advance_scroll_animations(t_next));
        assert_eq!(motion.get().offset, held.offset);
    }

    #[test]
    fn cancel_touch_scroll_clears_velocity_without_fling() {
        let mut renderer = WidgetRenderer::default();
        let state_ctx = crate::state::StateContext::default();
        let motion = state_ctx.state(ScrollMotion::default());
        renderer.scroll_bounds.push(ScrollBounds {
            identity: NodePath::default(),
            motion: motion.clone(),
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 200.0,
            max_offset: 800.0,
            horizontal: false,
            scrollbar: ScrollbarVisibility::Auto,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        let base = Instant::now();
        renderer.set_animation_time_override(Some(base));
        assert!(renderer.touch_scroll_at_with_axes(100.0, 100.0, 0.0, -20.0));
        let t1 = base + Duration::from_millis(16);
        renderer.set_animation_time_override(Some(t1));
        assert!(renderer.touch_scroll_at_with_axes(100.0, 100.0, 0.0, -20.0));
        let held = motion.get();
        assert!(held.velocity.abs() > 0.0);

        // Explicit cancel immediately after drag must NOT fling.
        let t_cancel = t1 + Duration::from_millis(8);
        renderer.set_animation_time_override(Some(t_cancel));
        assert!(renderer.cancel_touch_scroll());
        assert_eq!(motion.get().velocity, 0.0);
        let t_next = t_cancel + Duration::from_millis(16);
        renderer.set_animation_time_override(Some(t_next));
        assert!(!renderer.advance_scroll_animations(t_next));
        assert_eq!(motion.get().offset, held.offset);
    }
}

#[cfg(test)]
mod touch_scroll_capture_tests {
    use super::*;
    use crate::view::{NodePath, ScrollbarVisibility};

    fn test_path(slot: u32) -> NodePath {
        NodePath::default().child_slot(slot)
    }

    fn test_scroll_bounds(
        identity: NodePath,
        motion: State<ScrollMotion>,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        max_offset: f32,
    ) -> ScrollBounds {
        ScrollBounds {
            identity,
            motion,
            x,
            y,
            width,
            height,
            max_offset,
            horizontal: false,
            scrollbar: ScrollbarVisibility::Auto,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        }
    }

    #[test]
    fn touch_drag_stays_captured_when_crossing_into_adjacent_scroll_view() {
        let mut renderer = WidgetRenderer::default();
        let state_ctx = crate::state::StateContext::default();
        let left_motion = state_ctx.state(ScrollMotion::default());
        let right_motion = state_ctx.state(ScrollMotion::default());
        renderer.scroll_bounds.push(test_scroll_bounds(
            test_path(1),
            left_motion.clone(),
            0.0,
            0.0,
            150.0,
            200.0,
            600.0,
        ));
        renderer.scroll_bounds.push(test_scroll_bounds(
            test_path(2),
            right_motion.clone(),
            160.0,
            0.0,
            150.0,
            200.0,
            600.0,
        ));

        assert!(renderer.touch_scroll_at_with_axes(50.0, 50.0, 0.0, -20.0));
        assert!(left_motion.get().offset > 0.0);
        assert_eq!(right_motion.get().offset, 0.0);

        let after_first = left_motion.get().offset;
        // Drag crosses into the right scroll view without lifting.
        assert!(renderer.touch_scroll_at_with_axes(220.0, 50.0, 0.0, -25.0));
        assert!(left_motion.get().offset > after_first);
        assert_eq!(right_motion.get().offset, 0.0);

        // Lifting releases capture so a new touch hits the right view.
        renderer.end_touch_scroll();
        assert!(renderer.touch_scroll_at_with_axes(220.0, 50.0, 0.0, -15.0));
        assert!(right_motion.get().offset > 0.0);
    }

    #[test]
    fn captured_nested_chain_hands_off_unconsumed_delta_and_cancels_when_removed() {
        let mut renderer = WidgetRenderer::default();
        let state_ctx = crate::state::StateContext::default();
        let outer_motion = state_ctx.state(ScrollMotion::default());
        let inner_motion = state_ctx.state(ScrollMotion::default());
        renderer.scroll_bounds.push(test_scroll_bounds(
            test_path(3),
            outer_motion.clone(),
            0.0,
            0.0,
            300.0,
            300.0,
            500.0,
        ));
        renderer.scroll_bounds.push(test_scroll_bounds(
            test_path(4),
            inner_motion.clone(),
            20.0,
            20.0,
            200.0,
            150.0,
            10.0,
        ));

        // 25px drag consumes 10px in inner and hands 15px to outer.
        assert!(renderer.touch_scroll_at_with_axes(60.0, 60.0, 0.0, -25.0));
        assert_eq!(inner_motion.get().offset, 10.0);
        assert!(outer_motion.get().offset > 0.0);

        // Even outside bounds, unconsumed delta still routes to outer.
        let prev_outer = outer_motion.get().offset;
        assert!(renderer.touch_scroll_at_with_axes(500.0, 500.0, 0.0, -20.0));
        assert!(outer_motion.get().offset > prev_outer);

        // Removing the captured views must cancel safely instead of hitting a neighbor.
        let neighbor_motion = state_ctx.state(ScrollMotion::default());
        renderer.scroll_bounds = vec![test_scroll_bounds(
            test_path(5),
            neighbor_motion.clone(),
            400.0,
            400.0,
            200.0,
            200.0,
            400.0,
        )];
        assert!(!renderer.touch_scroll_at_with_axes(500.0, 500.0, 0.0, -20.0));
        assert_eq!(neighbor_motion.get().offset, 0.0);
        renderer.end_touch_scroll();
    }
}

#[cfg(test)]
#[path = "part03_scroll_fling_tests.rs"]
mod scroll_fling_regression_tests;
