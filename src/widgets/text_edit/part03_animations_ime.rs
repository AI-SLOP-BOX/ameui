use super::super::*;
use std::time::Duration;

impl WidgetRenderer {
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
                    scrolled_sources.push((
                        bounds.identity.clone(),
                        motion.offset,
                        bounds.max_offset,
                    ));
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
            .filter(|bounds| {
                let (lx, ly) =
                    crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
                lx >= f64::from(bounds.x)
                    && ly >= f64::from(bounds.y)
                    && lx < f64::from(bounds.x + bounds.width)
                    && ly < f64::from(bounds.y + bounds.height)
                    && bounds
                        .clips
                        .iter()
                        .all(|clip| super::contains_clip(clip, x, y))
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
            (
                masked_value,
                "•".repeat(prefix.graphemes(true).count()).len(),
            )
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
        let preedit_affinity = if !editor_value.preedit.is_empty()
            && raw_caret > selection_range(&editor_value, &field.value).0
        {
            Affinity::After
        } else {
            editor_value.cursor_affinity
        };
        let caret_position = if field.multiline {
            self.text_area_cursor_position(
                &display,
                content_width,
                caret,
                field.font_size,
                preedit_affinity,
            )
        } else {
            self.single_line_caret_geometry(
                &display,
                field.font_size,
                content_width,
                caret,
                preedit_affinity,
            )
        };
        let x = text_origin_x
            + caret_position.map_or_else(
                || {
                    self.measure_text(&display[line_start..caret], field.font_size)
                        .0
                },
                |position| position.0,
            )
            - if field.multiline {
                0.0
            } else {
                field.editor.get().horizontal_scroll
            };
        let line_height = caret_position.map_or(field.font_size * 1.35, |position| position.2);
        let min_x = text_origin_x;
        let max_x = (field.x + field.width - 12.0).max(min_x);
        let x = if x.is_finite() && min_x.is_finite() && max_x.is_finite() {
            x.clamp(min_x, max_x)
        } else {
            min_x
        };
        let y = field.y
            + if field.multiline {
                12.0 + caret_position.map_or(line as f32 * line_height, |position| position.1)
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
        if field.paint_transform != vello::kurbo::Affine::IDENTITY {
            let p0 = field.paint_transform * vello::kurbo::Point::new(f64::from(x), f64::from(y));
            let p1 = field.paint_transform
                * vello::kurbo::Point::new(f64::from(x) + 1.0, f64::from(y + line_height));
            Some((
                p0.x.min(p1.x),
                p0.y.min(p1.y),
                (p1.x - p0.x).abs().max(1.0),
                (p1.y - p0.y).abs().max(1.0),
            ))
        } else {
            Some((f64::from(x), f64::from(y), 1.0, f64::from(line_height)))
        }
    }
}
