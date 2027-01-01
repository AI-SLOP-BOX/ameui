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
        let elapsed_ms = (elapsed * 1000.0).round() as u64;
        let mut changed = false;
        let mut scrolled_sources: Vec<(crate::view::NodePath, f32, f32)> = Vec::new();
        for bounds in &self.scroll_bounds {
            let decay_seconds = self
                .scroll_fling_specs
                .get(&bounds.identity)
                .map_or(self.scroll_physics.decay_seconds, |spec| spec.decay_seconds);
            let mut motion = bounds.motion.get();
            let previous_offset = motion.offset;
            let velocity = if motion.velocity.is_finite() {
                motion.velocity
            } else {
                0.0
            };
            let mut motion_changed = false;
            if !motion.overscroll_held && velocity.abs() >= self.scroll_physics.stop_velocity {
                let (delta_offset, next_velocity) =
                    integrate_exponential_decay(velocity, elapsed, decay_seconds);
                let proposed = motion.offset + delta_offset;
                let clamped = finite_scroll_offset(proposed, bounds.max_offset);
                motion.offset = clamped;
                if clamped != proposed {
                    let extent = if bounds.horizontal {
                        bounds.width
                    } else {
                        bounds.height
                    };
                    let max_spring_velocity = extent.max(64.0) * 6.0;
                    motion.overscroll = elastic_overscroll(proposed - clamped, extent);
                    motion.spring_velocity =
                        next_velocity.clamp(-max_spring_velocity, max_spring_velocity);
                    motion.restore_from = motion.overscroll;
                    motion.restore_elapsed_ms = 0;
                    motion.velocity = 0.0;
                } else {
                    motion.velocity = next_velocity;
                }
                motion_changed = true;
            } else if !motion.overscroll_held && motion.velocity != 0.0 {
                motion.velocity = 0.0;
                motion_changed = true;
            }

            if !motion.overscroll_held
                && (motion.overscroll != 0.0 || motion.spring_velocity != 0.0)
            {
                let extent = if bounds.horizontal {
                    bounds.width
                } else {
                    bounds.height
                };
                let max_overscroll = extent.max(1.0) * 0.55;
                motion.restore_elapsed_ms = motion.restore_elapsed_ms.saturating_add(elapsed_ms);
                let (next_overscroll, next_spring_velocity) =
                    if motion.restore_elapsed_ms >= OVERSCROLL_RESTORE_DEADLINE_MS {
                        (0.0, 0.0)
                    } else {
                        step_critically_damped_spring(
                            motion.overscroll,
                            motion.spring_velocity,
                            elapsed,
                            OVERSCROLL_SPRING_OMEGA,
                            max_overscroll,
                        )
                    };
                if next_overscroll.abs() < OVERSCROLL_SETTLE_PX
                    && next_spring_velocity.abs() < OVERSCROLL_SETTLE_VELOCITY
                {
                    motion.overscroll = 0.0;
                    motion.spring_velocity = 0.0;
                    motion.restore_from = 0.0;
                    motion.restore_elapsed_ms = 0;
                } else {
                    motion.overscroll = next_overscroll;
                    motion.spring_velocity = next_spring_velocity;
                    motion.restore_from = next_overscroll;
                }
                motion_changed = true;
            }
            if !motion.overscroll_held && motion.overscroll == 0.0 && motion.velocity == 0.0 {
                let configured = self
                    .scroll_snap_specs
                    .get(&bounds.identity)
                    .and_then(|spec| spec.nearest(motion.offset));
                if let Some(target) = motion.snap_target.take().or(configured) {
                    let snapped = finite_scroll_offset(target, bounds.max_offset);
                    if snapped != motion.offset {
                        motion.offset = snapped;
                        motion_changed = true;
                    }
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
                || (!motion.overscroll_held
                    && (motion.overscroll.abs() >= OVERSCROLL_SETTLE_PX
                        || motion.spring_velocity.abs() >= OVERSCROLL_SETTLE_VELOCITY))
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
                restore_from: 0.0,
                restore_elapsed_ms: 0,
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

const OVERSCROLL_SPRING_OMEGA: f32 = 20.0;
const OVERSCROLL_RESTORE_DEADLINE_MS: u64 = 240;
const OVERSCROLL_SETTLE_PX: f32 = 0.15;
const OVERSCROLL_SETTLE_VELOCITY: f32 = 1.0;

/// Closed-form integration for exponential velocity decay `v(t) = v0 * exp(-t / tau)`.
///
/// Using the exact integral `-v0 * tau * expm1(-dt / tau)` guarantees that
/// equal elapsed time produces identical displacement and velocity regardless
/// of frame cadence (60Hz, 120Hz, or irregular `dt`).
fn integrate_exponential_decay(velocity: f32, elapsed: f32, decay_seconds: f32) -> (f32, f32) {
    if !velocity.is_finite()
        || !elapsed.is_finite()
        || elapsed <= 0.0
        || !decay_seconds.is_finite()
        || decay_seconds <= 0.0
    {
        return (0.0, 0.0);
    }
    let tau = f64::from(decay_seconds);
    let ratio = -f64::from(elapsed) / tau;
    let decay = ratio.exp();
    let delta = -f64::from(velocity) * tau * ratio.exp_m1();
    let next_velocity = f64::from(velocity) * decay;
    (delta as f32, next_velocity as f32)
}

/// Exact closed-form step for a critically damped spring (`zeta = 1`) toward `0.0`.
///
/// Preserves continuity across arbitrary frame cadences without per-frame
/// integer-millisecond rounding accumulation, while incorporating arrival
/// velocity on edge impact.
fn step_critically_damped_spring(
    position: f32,
    velocity: f32,
    elapsed: f32,
    omega: f32,
    max_abs: f32,
) -> (f32, f32) {
    if !position.is_finite()
        || !velocity.is_finite()
        || !elapsed.is_finite()
        || elapsed <= 0.0
        || !omega.is_finite()
        || omega <= 0.0
    {
        return (0.0, 0.0);
    }
    let x0 = f64::from(position);
    let v0 = f64::from(velocity);
    let dt = f64::from(elapsed);
    let w = f64::from(omega);
    let exp = (-w * dt).exp();
    let coeff = v0 + w * x0;
    let mut x = (x0 + coeff * dt) * exp;
    let mut v = (v0 - w * coeff * dt) * exp;
    if max_abs.is_finite() && max_abs > 0.0 {
        let limit = f64::from(max_abs);
        if x > limit {
            x = limit;
            if v > 0.0 {
                v = 0.0;
            }
        } else if x < -limit {
            x = -limit;
            if v < 0.0 {
                v = 0.0;
            }
        }
    }
    (x as f32, v as f32)
}

#[cfg(test)]
mod scroll_physics_cadence_tests {
    use super::*;

    fn run_fling(initial_v: f32, tau: f32, dt: f32, total_time: f32) -> (f32, f32) {
        let mut x = 0.0_f32;
        let mut v = initial_v;
        let steps = (total_time / dt).round() as usize;
        for _ in 0..steps {
            let (dx, nv) = integrate_exponential_decay(v, dt, tau);
            x += dx;
            v = nv;
        }
        (x, v)
    }

    fn run_spring(x0: f32, v0: f32, dt: f32, total_time: f32) -> (f32, f32) {
        let mut x = x0;
        let mut v = v0;
        let steps = (total_time / dt).round() as usize;
        for _ in 0..steps {
            let (nx, nv) = step_critically_damped_spring(x, v, dt, OVERSCROLL_SPRING_OMEGA, 200.0);
            x = nx;
            v = nv;
        }
        (x, v)
    }

    #[test]
    fn exponential_decay_matches_across_60hz_120hz_and_irregular_dt() {
        let (x60, v60) = run_fling(1200.0, 0.35, 1.0 / 60.0, 0.5);
        let (x120, v120) = run_fling(1200.0, 0.35, 1.0 / 120.0, 0.5);
        let (x_single, v_single) = integrate_exponential_decay(1200.0, 0.5, 0.35);
        assert!((x60 - x120).abs() < 0.05, "x60={x60} x120={x120}");
        assert!((v60 - v120).abs() < 0.05, "v60={v60} v120={v120}");
        assert!((x60 - x_single).abs() < 0.05, "x60={x60} single={x_single}");
        assert!((v60 - v_single).abs() < 0.05, "v60={v60} single={v_single}");

        let mut xi = 0.0_f32;
        let mut vi = 1200.0_f32;
        for dt in [
            0.004, 0.021, 0.013, 0.037, 0.025, 0.05, 0.05, 0.05, 0.05, 0.05, 0.05, 0.05, 0.05,
        ] {
            let (dx, nv) = integrate_exponential_decay(vi, dt, 0.35);
            xi += dx;
            vi = nv;
        }
        assert!(
            (xi - x_single).abs() < 0.05,
            "irregular={xi} single={x_single}"
        );
    }

    #[test]
    fn critically_damped_spring_matches_across_60hz_and_120hz() {
        let (x60, v60) = run_spring(40.0, 300.0, 1.0 / 60.0, 0.1);
        let (x120, v120) = run_spring(40.0, 300.0, 1.0 / 120.0, 0.1);
        assert!((x60 - x120).abs() < 0.02, "x60={x60} x120={x120}");
        assert!((v60 - v120).abs() < 0.5, "v60={v60} v120={v120}");

        // Arrival velocity pointing outward continues past x0 briefly, then settles to 0.
        let (peak_x, _) =
            step_critically_damped_spring(20.0, 800.0, 0.016, OVERSCROLL_SPRING_OMEGA, 200.0);
        assert!(
            peak_x > 20.0,
            "expected outward arrival velocity to carry briefly: {peak_x}"
        );
        let (settled_x, settled_v) = run_spring(40.0, 300.0, 1.0 / 60.0, 1.0);
        assert!(
            settled_x.abs() < OVERSCROLL_SETTLE_PX,
            "settled_x={settled_x}"
        );
        assert!(
            settled_v.abs() < OVERSCROLL_SETTLE_VELOCITY,
            "settled_v={settled_v}"
        );
    }

    #[test]
    fn spring_clamps_extreme_overscroll_and_fails_closed_on_non_finite() {
        let (x, v) =
            step_critically_damped_spring(50.0, 50_000.0, 0.016, OVERSCROLL_SPRING_OMEGA, 80.0);
        assert_eq!(x, 80.0);
        assert_eq!(v, 0.0);
        assert_eq!(
            integrate_exponential_decay(f32::NAN, 0.016, 0.3),
            (0.0, 0.0)
        );
        assert_eq!(integrate_exponential_decay(100.0, 0.016, 0.0), (0.0, 0.0));
        assert_eq!(
            step_critically_damped_spring(f32::INFINITY, 10.0, 0.016, 20.0, 80.0),
            (0.0, 0.0)
        );
    }
}
