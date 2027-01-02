//! Matched-geometry tab-indicator glide (REQ-445).
//!
//! A `.ame` `Tabs` row lowers to a horizontal stack of `Button`s: the selected
//! tab uses the primary tone, the others the secondary tone. There is no
//! dedicated indicator node, so the renderer derives the indicator geometry
//! from the painted buttons and eases a thin pill from the previously selected
//! tab's rectangle to the new one's.
//!
//! The motion follows the REQ-456 caret template: it is sampled from the
//! renderer's animation clock, retargets from the currently painted rect when a
//! selection changes mid-glide, and jumps straight to the target under reduced
//! motion.

use super::*;
use crate::widgets::caret_motion::CaretMotion;

/// Length of one tab-switch glide. Exposed as a constant so a future `.ame`
/// modifier can override it without touching the interpolation code.
pub(crate) const TAB_INDICATOR_DURATION_MS: u64 = 180;

/// Effective tab-indicator glide duration, collapsing to `0` under reduced motion.
pub(crate) const fn tab_indicator_duration_ms(reduced_motion: bool) -> u64 {
    if reduced_motion {
        0
    } else {
        TAB_INDICATOR_DURATION_MS
    }
}
/// Height of the painted underline pill.
const TAB_INDICATOR_HEIGHT: f32 = 3.0;
/// Gap between the tab row's bottom edge and the pill.
const TAB_INDICATOR_GAP: f32 = 2.0;

/// The eased `(x, width)` of one tab row's indicator, plus the stable selected
/// key used to detect the next selection change.
#[derive(Clone)]
#[allow(dead_code)]
pub(crate) struct TabIndicatorMotion {
    x: CaretMotion,
    width: CaretMotion,
    spring: crate::widgets::control_motion::TabIndicatorMotion,
    /// Instant at which the active segment started.
    started: Instant,
    /// Effective segment length; zero under reduced motion.
    duration_ms: u64,
    /// `action_value` of the button currently owning the indicator.
    target_key: String,
    /// Vertical placement of the pill (from the row's bottom edge).
    y: f32,
    height: f32,
    /// Interactive spring swell applied during tab-switch glides.
    swell_spring: crate::liquid_glass::GlassLensSpring,
    /// Timestamp of the last spring integration step.
    last_step: Instant,
    /// Whether the last paint landed on `target_key`. Keeps native repaints
    /// alive through the settling frame, then stops.
    painted_settled: bool,
}

#[allow(dead_code)]
impl TabIndicatorMotion {
    /// A motion parked exactly on a tab's rectangle (the first paint of a row
    /// never glides from the origin).
    fn settled(x: f32, width: f32, y: f32, target_key: String, duration_ms: u64) -> Self {
        let mut x_motion = CaretMotion::new();
        x_motion.retarget(x, x, 0, duration_ms);
        let mut width_motion = CaretMotion::new();
        width_motion.retarget(width, width, 0, duration_ms);
        let mut spring = crate::widgets::control_motion::TabIndicatorMotion::new();
        spring.set_target(x, width, true);
        Self {
            x: x_motion,
            width: width_motion,
            spring,
            started: Instant::now(),
            duration_ms,
            target_key,
            y,
            height: TAB_INDICATOR_HEIGHT,
            swell_spring: crate::liquid_glass::GlassLensSpring::default(),
            last_step: Instant::now(),
            painted_settled: true,
        }
    }

    fn elapsed_ms(&self, now: Instant) -> u64 {
        now.saturating_duration_since(self.started).as_millis() as u64
    }

    /// The rectangle the current frame paints, sampled at `now`.
    fn sample(&self, now: Instant) -> [f32; 4] {
        if self.elapsed_ms(now) >= self.duration_ms {
            return [
                self.x.position(),
                self.y,
                self.width.position(),
                self.height,
            ];
        }
        let (x, width) = self.spring.rect();
        [x, self.y, width, self.height]
    }

    fn is_settled(&self, now: Instant) -> bool {
        self.elapsed_ms(now) >= self.duration_ms || self.spring.is_settled()
    }

    /// Returns `true` while the tab indicator glide has not settled at `now`.
    #[cfg(test)]
    fn is_active(&self, now: Instant) -> bool {
        !self.is_settled(now)
    }
}

/// Stable per-row key. Sibling buttons share every identity segment but their
/// own last one, so the parent path identifies the tab row even when the
/// tab buttons themselves are rebuilt with fresh `ViewId`s.
fn tab_group_key(identity: &crate::view::NodePath) -> &[crate::view::NodePathSegment] {
    &identity.segments[..identity.segments.len().saturating_sub(1)]
}

impl WidgetRenderer {
    /// Derive tab rows from the buttons painted this frame, update each row's
    /// eased indicator rect, and paint the pill into the widget scene.
    ///
    /// A row qualifies when it has at least two horizontally aligned, enabled
    /// buttons with distinct non-empty `action_value`s and a primary-toned (or
    /// explicitly selected) member. That is the exact shape `.ame` `Tabs`
    /// lowering emits, while avoiding a false positive on an unrelated
    /// "Cancel / OK" stack of buttons.
    pub(crate) fn paint_tab_indicators(&mut self, scene: &mut Scene, theme: &Theme) {
        if self.preserve_interaction_metadata {
            return;
        }
        if self.button_bounds.len() < 2 {
            self.tab_indicator_motions.clear();
            return;
        }
        let mut candidates: HashMap<&[crate::view::NodePathSegment], Vec<&ButtonBounds>> =
            HashMap::new();
        for bounds in &self.button_bounds {
            if bounds.disabled || bounds.action_value.as_deref().is_none_or(str::is_empty) {
                continue;
            }
            candidates
                .entry(tab_group_key(&bounds.identity))
                .or_default()
                .push(bounds);
        }

        let mut live = HashSet::new();
        for (key, mut members) in candidates {
            if members.len() < 2 {
                continue;
            }
            // The lowering uses a horizontal stack: every tab shares a y.
            let row_y = members[0].y;
            if members.iter().any(|button| (button.y - row_y).abs() > 1.0) {
                continue;
            }
            let mut values = HashSet::new();
            if !members
                .iter()
                .all(|button| values.insert(button.action_value.as_deref().unwrap_or_default()))
            {
                continue;
            }
            members.sort_by(|a, b| a.x.total_cmp(&b.x));
            let Some(selected) = members
                .iter()
                .find(|button| button.tone == ButtonTone::Primary || button.selected)
            else {
                continue;
            };
            live.insert(key);

            let target_x = selected.x;
            let target_width = selected.width;
            let row_bottom = members
                .iter()
                .map(|button| button.y + button.height)
                .fold(f32::NEG_INFINITY, f32::max);
            let target_y = row_bottom + TAB_INDICATOR_GAP;
            let target_key = selected
                .action_value
                .clone()
                .expect("tab buttons carry an action value");
            let now = self.animation_now();
            let duration_ms = tab_indicator_duration_ms(self.reduced_motion);

            if !self.tab_indicator_motions.contains_key(key) {
                self.tab_indicator_motions.insert(
                    key.to_vec(),
                    TabIndicatorMotion::settled(
                        target_x,
                        target_width,
                        target_y,
                        target_key.clone(),
                        duration_ms,
                    ),
                );
            }
            let motion = self
                .tab_indicator_motions
                .get_mut(key)
                .expect("inserted above");
            let retarget = motion.target_key != target_key
                || motion.x.position().to_bits() != target_x.to_bits()
                || motion.width.position().to_bits() != target_width.to_bits()
                || (motion.y - target_y).abs() > 0.5
                || motion.duration_ms != duration_ms;
            if retarget {
                // Continue from the rect the previous frame painted so a fast
                // double switch never snaps back to a stale tab.
                let [current_x, _, current_width, _] = motion.sample(now);
                let mut x = CaretMotion::new();
                x.retarget(current_x, target_x, 0, duration_ms);
                let mut width = CaretMotion::new();
                width.retarget(current_width, target_width, 0, duration_ms);
                let mut swell_spring = crate::liquid_glass::GlassLensSpring {
                    value: if duration_ms > 0 { 0.85 } else { 0.0 },
                    velocity: if duration_ms > 0 { 1.8 } else { 0.0 },
                    target: 0.0,
                    stiffness: 900.0,
                    damping: 60.0,
                };
                if duration_ms == 0 {
                    swell_spring.value = 0.0;
                }
                let mut spring = motion.spring;
                spring.set_target(target_x, target_width, duration_ms == 0);
                *motion = TabIndicatorMotion {
                    x,
                    width,
                    spring,
                    started: now,
                    duration_ms,
                    target_key,
                    y: target_y,
                    height: TAB_INDICATOR_HEIGHT,
                    swell_spring,
                    last_step: now,
                    painted_settled: false,
                };
            }
            let raw_dt = now
                .saturating_duration_since(motion.last_step)
                .as_secs_f32();
            motion.last_step = now;
            if motion.duration_ms > 0
                && (!motion.swell_spring.is_settled() || !motion.spring.is_settled())
                && raw_dt > 0.0
            {
                const MAX_SUBSTEP: f32 = 1.0 / 120.0;
                let mut remaining = raw_dt.min(2.0);
                while remaining > 0.0 {
                    let step = remaining.min(MAX_SUBSTEP);
                    motion.swell_spring.step(step);
                    motion.spring.advance(step);
                    remaining -= step;
                }
            }
            let rect = motion.sample(now);
            let motion_done = motion.is_settled(now);
            if motion_done {
                motion.swell_spring.value = motion.swell_spring.target;
                motion.swell_spring.velocity = 0.0;
            }
            let spring_settled = motion.duration_ms == 0 || motion.swell_spring.is_settled();
            let settled =
                (motion_done || rect[0].to_bits() == target_x.to_bits()) && spring_settled;
            motion.painted_settled = settled;
            if !settled {
                self.followup_redraw_requested = true;
            }

            let pill = RoundedRect::new(
                f64::from(rect[0]),
                f64::from(rect[1]),
                f64::from(rect[0] + rect[2]),
                f64::from(rect[1] + rect[3]),
                f64::from(rect[3] * 0.5),
            );
            scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &pill);
            let glint = motion.swell_spring.value.clamp(0.0, 1.0);
            if glint > 0.02 {
                let sheen = RoundedRect::new(
                    f64::from(rect[0] + 1.0),
                    f64::from(rect[1]),
                    f64::from((rect[0] + rect[2] - 1.0).max(rect[0] + 1.0)),
                    f64::from(rect[1] + rect[3] * 0.5),
                    f64::from(rect[3] * 0.25),
                );
                let spec_color = vello::peniko::Color::new([1.0, 1.0, 1.0, 0.45 * glint]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, spec_color, None, &sheen);
            }
        }
        self.tab_indicator_motions
            .retain(|key, _| live.contains(key.as_slice()));
    }

    /// Rect of the tab indicator belonging to the row that contains `id`,
    /// sampled at the renderer's current animation clock.
    #[doc(hidden)]
    pub fn painted_tab_indicator(&self, id: ViewId) -> Option<[f32; 4]> {
        let bounds = self.button_bounds.iter().find(|bounds| bounds.id == id)?;
        let motion = self
            .tab_indicator_motions
            .get(tab_group_key(&bounds.identity))?;
        Some(motion.sample(self.animation_now()))
    }

    /// Whether any tab row still has an indicator glide to finish.
    pub(crate) fn tab_indicator_motion_is_active(&self) -> bool {
        self.tab_indicator_motions
            .values()
            .any(|motion| !motion.painted_settled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pure interpolation slice: at the midpoint the eased x and width are
    /// both strictly between the old and the new tab's geometry.
    #[test]
    fn midpoint_geometry_is_between_old_and_new_tab() {
        let mut x = CaretMotion::new();
        x.retarget(10.0, 90.0, 0, 100);
        let mut width = CaretMotion::new();
        width.retarget(40.0, 80.0, 0, 100);
        assert_eq!(x.sample(50), 50.0);
        assert_eq!(width.sample(50), 60.0);
        assert_eq!(x.sample(100), 90.0);
        assert_eq!(width.sample(100), 80.0);
        assert_eq!(tab_indicator_duration_ms(false), TAB_INDICATOR_DURATION_MS);
        assert_eq!(tab_indicator_duration_ms(true), 0);
        let settled = TabIndicatorMotion::settled(10.0, 40.0, 0.0, "tab-a".to_owned(), 180);
        assert!(!settled.is_active(settled.started));
    }
}
