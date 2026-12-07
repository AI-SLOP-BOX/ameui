use super::*;
use std::time::Duration;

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
        if self.pointer_blocked_by_overlay(x, y) {
            return false;
        }
        let (delta_x, delta_y) = self.lock_scroll_axis(delta_x, delta_y);
        let delta_y = delta_y * f64::from(self.scroll_physics.delta_scale);
        let delta_x = delta_x * f64::from(self.scroll_physics.delta_scale);
        let text_field_indices: Vec<usize> = if self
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
        let text_area = text_field_indices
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
            .cloned();
        if let Some(field) = text_area {
            let content_height =
                self.text_area_content_height(&field.value, (field.width - 24.0).max(1.0), field.font_size);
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
        for bounds in scroll_candidates
            .into_iter()
            .rev()
            .filter_map(|index| self.scroll_bounds.get(index))
            .filter(|bounds| {
                let (lx, ly) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                self.overlay_allows_identity(&bounds.identity)
                    && lx >= f64::from(bounds.x)
                    && ly >= f64::from(bounds.y)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
            })
        {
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
            let next_overscroll = elastic_overscroll(raw_overscroll, extent);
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
                ((if previous.velocity.is_finite() {
                    previous.velocity
                } else {
                    0.0
                }) * retained
                    + actual_delta / elapsed * blend)
                    .clamp(
                        -self.scroll_physics.max_velocity,
                        self.scroll_physics.max_velocity,
                    )
            } else {
                0.0
            };
            bounds.motion.set(ScrollMotion {
                offset: next_offset,
                velocity,
                overscroll: next_overscroll,
                spring_velocity: 0.0,
                overscroll_held: touch_drag && next_overscroll != 0.0,
                restore_from: 0.0,
                restore_elapsed_ms: 0,
                ..previous
            });
            scrolled_sources.push((
                bounds.identity.clone(),
                next_offset,
                bounds.max_offset,
            ));
        }
        for (identity, offset, extent) in scrolled_sources {
            self.sync_scroll_source(&identity, offset, extent);
        }
        if !consumed {
            return false;
        }
        self.last_scroll_event = Some(now);
        self.last_animation_tick = Some(now);
        true
    }

    pub(crate) fn lock_scroll_axis(&mut self, delta_x: f64, delta_y: f64) -> (f64, f64) {
        if delta_x == 0.0 && delta_y == 0.0 {
            return (delta_x, delta_y);
        }
        let now = Instant::now();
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
        let candidates = self.scroll_hit_index.candidates(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                [bounds.x, bounds.y, bounds.width, bounds.height]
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
        let candidates = self.scroll_hit_index.candidates(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                [bounds.x, bounds.y, bounds.width, bounds.height]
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

    /// Releases rubber-band displacement after the active finger lifts.
    pub fn end_touch_scroll(&mut self) -> bool {
        let mut released = false;
        for bounds in &self.scroll_bounds {
            let motion = bounds.motion.get();
            if motion.overscroll_held {
                bounds.motion.set(ScrollMotion {
                    overscroll_held: false,
                    restore_from: motion.overscroll,
                    restore_elapsed_ms: 0,
                    ..motion
                });
                released = true;
            }
        }
        if released {
            self.last_animation_tick =
                Some(self.animation_time_override.unwrap_or_else(Instant::now));
            self.invalidate_paint_cache();
        }
        released
    }

    /// Advances touchpad glides and rubber-band springs with frame-rate
    /// independent motion.
    pub fn advance_scroll_animations(&mut self, now: Instant) -> bool {
        let Some(last) = self.last_animation_tick.replace(now) else {
            return false;
        };
        let elapsed = now
            .saturating_duration_since(last)
            .as_secs_f32()
            .clamp(0.0, 0.05);
        if elapsed == 0.0 {
            return false;
        }
        let mut magnify_changed = self.advance_magnify(Duration::from_secs_f32(elapsed));
        let decay = if self.scroll_physics.decay_seconds.is_finite()
            && self.scroll_physics.decay_seconds > 0.0
        {
            (-elapsed / self.scroll_physics.decay_seconds).exp()
        } else {
            0.0
        };
        let mut changed = false;
        let mut scrolled_sources: Vec<(crate::view::NodePath, f32, f32)> = Vec::new();
        for bounds in &self.scroll_bounds {
            let mut motion = bounds.motion.get();
            let previous_offset = motion.offset;
            let velocity = if motion.velocity.is_finite() {
                motion.velocity
            } else {
                0.0
            };
            let mut motion_changed = false;
            if !motion.overscroll_held && velocity.abs() >= self.scroll_physics.stop_velocity {
                let proposed = motion.offset + velocity * elapsed;
                let clamped = finite_scroll_offset(proposed, bounds.max_offset);
                motion.offset = clamped;
                if clamped != proposed {
                    let extent = if bounds.horizontal {
                        bounds.width
                    } else {
                        bounds.height
                    };
                    motion.overscroll = elastic_overscroll(proposed - clamped, extent);
                    motion.spring_velocity = velocity;
                    motion.restore_from = 0.0;
                    motion.restore_elapsed_ms = 0;
                    motion.velocity = 0.0;
                } else {
                    motion.velocity = velocity * decay;
                }
                motion_changed = true;
            } else if !motion.overscroll_held && motion.velocity != 0.0 {
                motion.velocity = 0.0;
                motion_changed = true;
            }

            if !motion.overscroll_held && motion.overscroll != 0.0 {
                if motion.restore_from == 0.0 {
                    motion.restore_from = motion.overscroll;
                }
                let frame_ms = (elapsed * 1000.0).round() as u64;
                motion.restore_elapsed_ms = motion.restore_elapsed_ms.saturating_add(frame_ms);
                motion.overscroll = overscroll::restore_offset(
                    motion.restore_from,
                    motion.restore_elapsed_ms,
                    0,
                    overscroll::RESTORE_DURATION_MS,
                );
                if motion.overscroll == 0.0 {
                    motion.restore_from = 0.0;
                    motion.restore_elapsed_ms = 0;
                    motion.spring_velocity = 0.0;
                }
                motion_changed = true;
            }
            if !motion.overscroll_held
                && motion.overscroll == 0.0
                && motion.velocity == 0.0
                && let Some(target) = motion.snap_target.take()
            {
                let snapped = finite_scroll_offset(target, bounds.max_offset);
                if snapped != motion.offset {
                    motion.offset = snapped;
                    motion_changed = true;
                }
            }
            if motion_changed {
                if motion.offset != previous_offset {
                    scrolled_sources.push((bounds.identity.clone(), motion.offset, bounds.max_offset));
                }
                bounds.motion.set(motion);
                changed = true;
            }
        }
        for (identity, offset, extent) in scrolled_sources {
            self.sync_scroll_source(&identity, offset, extent);
        }
        magnify_changed |= changed;
        magnify_changed
    }

    pub fn has_active_scroll_animation(&self) -> bool {
        self.scroll_bounds.iter().any(|bounds| {
            let motion = bounds.motion.get();
            (!motion.overscroll_held
                && motion.velocity.is_finite()
                && motion.velocity.abs() >= self.scroll_physics.stop_velocity)
                || (!motion.overscroll_held && motion.overscroll.abs() >= 0.15)
        })
    }

    /// Stops an in-flight scroll glide when the user presses inside that
    /// scroll region. Returns true when the press should only stop motion and
    /// must not activate the content underneath it.
    pub fn stop_scroll_animation_at(&mut self, x: f64, y: f64) -> bool {
        let mut stopped = false;
        let candidates = self.scroll_hit_index.candidates(
            self.scroll_bounds.len(),
            |index| {
                let bounds = &self.scroll_bounds[index];
                [bounds.x, bounds.y, bounds.width, bounds.height]
            },
            x,
            y,
        );
        for bounds in candidates
            .into_iter()
            .rev()
            .filter_map(|index| self.scroll_bounds.get(index))
            .filter(|bounds| {
                x >= f64::from(bounds.x)
                    && y >= f64::from(bounds.y)
                    && x < f64::from(bounds.x + bounds.width)
                    && y < f64::from(bounds.y + bounds.height)
            })
        {
            let motion = bounds.motion.get();
            let moving = (motion.velocity.is_finite()
                && motion.velocity.abs() >= self.scroll_physics.stop_velocity)
                || motion.overscroll.abs() >= 0.15;
            if !moving {
                continue;
            }
            bounds.motion.set(ScrollMotion {
                velocity: 0.0,
                overscroll: 0.0,
                spring_velocity: 0.0,
                overscroll_held: false,
                ..motion
            });
            stopped = true;
        }
        if stopped {
            self.last_animation_tick = None;
            self.invalidate_paint_cache();
        }
        stopped
    }

    pub fn ime_cursor_location(&mut self) -> Option<(f64, f64)> {
        self.ime_cursor_geometry().map(|(x, y, _, _)| (x, y))
    }

    /// Logical-pixel IME cursor rectangle `(x, y, width, height)` for the
    /// currently focused text field, accounting for `leading_icon`, scroll
    /// offsets, `paint_transform`, and actual line height (REQ-718).
    pub fn ime_cursor_geometry(&mut self) -> Option<(f64, f64, f64, f64)> {
        let field = self.focused_field()?.clone();
        let editor_value = field.editor.get();
        let (raw_display, raw_caret) = compose_preedit(&field.value, &editor_value);
        let masked = field.password && !editor_value.password_revealed;
        let (display, caret) = if masked {
            let prefix = &raw_display[..clamp_boundary(&raw_display, raw_caret)];
            let masked_value = crate::widgets::mask_password_value(&raw_display);
            (masked_value, "•".repeat(prefix.graphemes(true).count()).len())
        } else {
            let caret = clamp_boundary(&raw_display, raw_caret);
            (raw_display, caret)
        };
        let (line, line_start) = if field.multiline {
            line_at_byte(&display, caret)
        } else {
            (0, 0)
        };
        let icon = (!field.multiline)
            .then(|| {
                self.leading_icon_by_identity
                    .get(&field.identity)
                    .map(String::as_str)
            })
            .flatten();
        let text_origin_x = if field.multiline {
            field.x + 12.0
        } else {
            crate::view::text_field_text_x(field.x, 0.0, icon)
        };
        let content_width = if field.multiline {
            (field.width - 24.0).max(1.0)
        } else {
            crate::view::text_field_content_width(field.width, icon)
        };
        let multiline_position = field
            .multiline
            .then(|| {
                self.text_area_cursor_position(
                    &display,
                    content_width,
                    caret,
                    field.font_size,
                    field.editor.get().cursor_affinity,
                )
            })
            .flatten();
        let x = text_origin_x
            + multiline_position.map_or_else(
                || {
                    self.single_line_caret_x(
                        &display,
                        field.font_size,
                        content_width,
                        caret,
                        field.editor.get().cursor_affinity,
                    )
                    .unwrap_or_else(|| {
                        self.measure_text(&display[line_start..caret], field.font_size)
                            .0
                    })
                },
                |position| position.0,
            )
            - if field.multiline {
                0.0
            } else {
                field.editor.get().horizontal_scroll
            };
        let line_height = multiline_position.map_or(field.font_size * 1.35, |position| position.2);
        let min_x = text_origin_x;
        let max_x = (field.x + field.width - 12.0).max(min_x);
        let x = if x.is_finite() && min_x.is_finite() && max_x.is_finite() {
            x.clamp(min_x, max_x)
        } else {
            min_x
        };
        let y = field.y
            + if field.multiline {
                12.0 + multiline_position
                    .map_or(line as f32 * line_height, |position| position.1)
                    - field.editor.get().vertical_scroll
            } else {
                (field.height - line_height) * 0.5
            };
        let min_y = field.y;
        let max_y = (field.y + field.height - line_height).max(min_y);
        let y = if y.is_finite() && min_y.is_finite() && max_y.is_finite() {
            y.clamp(min_y, max_y)
        } else {
            min_y
        };
        let point = if field.paint_transform != vello::kurbo::Affine::IDENTITY {
            field.paint_transform * vello::kurbo::Point::new(f64::from(x), f64::from(y))
        } else {
            vello::kurbo::Point::new(f64::from(x), f64::from(y))
        };
        Some((point.x, point.y, 1.0, f64::from(line_height)))
    }
}
