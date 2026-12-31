use super::*;
use crate::widgets::caret_motion::CaretMotion;

/// Paint-time glide for the caret bar (REQ-456).
///
/// The logical caret (`cursor`) jumps immediately; this only remembers which x
/// the painted bar is easing toward so a caret move can be sampled at any frame
/// timestamp. Kept in editor state so it survives across frames and is shared
/// through the existing `State` handle.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct CaretPaintMotion {
    pub(crate) motion: CaretMotion,
    /// Clock instant at which the active segment began.
    pub(crate) started: Instant,
    /// Logical local target x of the segment (for change detection).
    pub(crate) target_x: f32,
    /// Segment length in ms; zero means "already at target".
    pub(crate) duration_ms: u64,
    /// Constant screen-space offset (`field x + inset - horizontal_scroll`)
    /// captured when the segment began, for the test accessor.
    pub(crate) origin_x: f32,
    /// Whether the last paint already landed on `target_x`. Used to keep
    /// requesting frames through the settling frame, then stop.
    pub(crate) painted_settled: bool,
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct TextEditorState {
    pub(crate) observed_value: String,
    pub(crate) cursor: usize,
    pub(crate) anchor: usize,
    pub(crate) cursor_affinity: Affinity,
    pub(crate) anchor_affinity: Affinity,
    pub(crate) preedit: String,
    pub(crate) preedit_cursor: Option<(usize, usize)>,
    pub(crate) horizontal_scroll: f32,
    pub(crate) vertical_scroll: f32,
    pub(crate) preferred_x: Option<f32>,
    pub(crate) undo: Vec<TextEditSnapshot>,
    pub(crate) redo: Vec<TextEditSnapshot>,
    pub(crate) last_insert: Option<Instant>,
    pub(crate) last_insert_cursor: Option<usize>,
    pub(crate) password_revealed: bool,
    pub(crate) block_selection: Option<Vec<std::ops::Range<usize>>>,
    pub(crate) block_selection_anchor: Option<(f64, f64)>,
    /// REQ-456: paint-only caret easing; `None` until the field is first painted.
    pub(crate) caret_paint_motion: Option<CaretPaintMotion>,
    /// REQ-525: initial selection (stem rename) has been applied once.
    pub(crate) initial_selection_applied: bool,
    pub(crate) pending_local_edit: bool,
}

#[derive(Clone, PartialEq)]
pub(crate) struct TextEditSnapshot {
    pub(crate) value: String,
    pub(crate) cursor: usize,
    pub(crate) anchor: usize,
    pub(crate) cursor_affinity: Affinity,
    pub(crate) anchor_affinity: Affinity,
}

pub(crate) const TEXT_EDIT_HISTORY_LIMIT: usize = 100;
pub(crate) const TEXT_EDIT_HISTORY_BYTE_LIMIT: usize = 1024 * 1024;
pub(crate) const TEXT_EDIT_GROUP_INTERVAL: std::time::Duration =
    std::time::Duration::from_millis(750);

impl TextEditorState {
    /// REQ-525: one-shot initial selection of a filename stem on first focus.
    pub(crate) fn apply_initial_stem_selection(&mut self, value: &str) {
        if self.initial_selection_applied {
            return;
        }
        let end = value.rfind('.').unwrap_or(value.len());
        if value.is_char_boundary(end) {
            self.anchor = 0;
            self.cursor = end;
            self.preferred_x = None;
            self.last_insert = None;
            self.last_insert_cursor = None;
        }
        self.initial_selection_applied = true;
    }

    /// One-shot initial selection of the entire value on first focus.
    pub(crate) fn apply_initial_select_all(&mut self, value: &str) {
        if self.initial_selection_applied {
            return;
        }
        self.anchor = 0;
        self.cursor = value.len();
        self.preferred_x = None;
        self.last_insert = None;
        self.last_insert_cursor = None;
        self.initial_selection_applied = true;
    }

    pub(crate) fn synchronize_controlled_value(&mut self, value: &str) {
        if self.observed_value == value {
            self.pending_local_edit = false;
            return;
        }
        if self.pending_local_edit {
            return;
        }

        // A controlled value changed outside this editor (for example, when a
        // document is selected or a form is reset). Old undo entries and IME
        // composition belong to the previous value and must not leak across.
        self.observed_value = value.to_owned();
        self.cursor = value.len();
        self.anchor = self.cursor;
        self.cursor_affinity = Affinity::Before;
        self.anchor_affinity = Affinity::Before;
        self.preedit.clear();
        self.preedit_cursor = None;
        self.horizontal_scroll = 0.0;
        self.vertical_scroll = 0.0;
        self.preferred_x = None;
        self.undo.clear();
        self.redo.clear();
        self.last_insert = None;
        self.last_insert_cursor = None;
        self.password_revealed = false;
        self.block_selection = None;
        self.block_selection_anchor = None;
        self.pending_local_edit = false;
    }

    pub(crate) fn effective_value<'a>(&'a self, host_value: &'a str) -> &'a str {
        if self.pending_local_edit {
            &self.observed_value
        } else {
            host_value
        }
    }
}

pub(crate) fn push_text_history(history: &mut Vec<TextEditSnapshot>, snapshot: TextEditSnapshot) {
    if snapshot.value.len() > TEXT_EDIT_HISTORY_BYTE_LIMIT {
        return;
    }
    history.push(snapshot);
    let mut total_bytes: usize = history.iter().map(|entry| entry.value.len()).sum();
    let mut drop_count = 0usize;
    while history.len().saturating_sub(drop_count) > TEXT_EDIT_HISTORY_LIMIT
        || total_bytes > TEXT_EDIT_HISTORY_BYTE_LIMIT
    {
        total_bytes = total_bytes.saturating_sub(history[drop_count].value.len());
        drop_count += 1;
    }
    if drop_count > 0 {
        history.drain(0..drop_count);
    }
}

#[derive(Clone)]
pub(crate) struct TextFieldBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) value: String,
    pub(crate) multiline: bool,
    pub(crate) editable: bool,
    pub(crate) autofocus: bool,
    pub(crate) password: bool,
    pub(crate) allow_reveal: bool,
    pub(crate) font_size: f32,
    pub(crate) editor: State<TextEditorState>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct ScrollBounds {
    pub(crate) identity: crate::view::NodePath,
    pub(crate) motion: State<ScrollMotion>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) max_offset: f32,
    pub(crate) horizontal: bool,
    pub(crate) scrollbar: crate::view::ScrollbarVisibility,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
pub(crate) struct ActiveScrollbarDrag {
    pub(crate) identity: crate::view::NodePath,
    pub(crate) horizontal: bool,
    pub(crate) grab_offset: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct ScrollAxisLock {
    pub(crate) horizontal: bool,
    pub(crate) last_event: Instant,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct ScrollMotion {
    pub(crate) offset: f32,
    pub(crate) velocity: f32,
    /// Elastic visual displacement beyond the logical scroll range.
    pub(crate) overscroll: f32,
    pub(crate) spring_velocity: f32,
    pub(crate) overscroll_held: bool,
    /// Displacement captured when the current release began, sampled by
    /// `restore_offset` until the visual displacement lands on zero.
    pub(crate) restore_from: f32,
    /// Milliseconds already elapsed in the current release restore.
    pub(crate) restore_elapsed_ms: u64,
    /// Settled offset target when child snapping is configured.
    pub(crate) snap_target: Option<f32>,
    pub(crate) last_max_offset: f32,
    pub(crate) last_command: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct AssetRenderKey {
    pub(crate) asset: AssetKey,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) fit: crate::view::ImageFit,
}

pub(crate) type AssetDecodeJob = Box<dyn FnOnce() + Send + 'static>;

/// Cooperative cancellation handle for one queued decode job (REQ-526).
/// The worker checks it before doing work; cancelling after it started simply
/// suppresses delivery of the result.
#[derive(Clone, Default)]
pub(crate) struct DecodeCancellation(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl DecodeCancellation {
    #[cfg(test)]
    pub(crate) fn cancel(&self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }
}

pub(crate) struct AssetDecodePool {
    pub(crate) sender: Sender<AssetDecodeJob>,
}

impl AssetDecodePool {
    pub(crate) fn new(worker_count: usize) -> Self {
        let (sender, receiver) = mpsc::channel::<AssetDecodeJob>();
        // wasm32-unknown-unknown has no OS threads: spawning here panics and
        // would abort the browser host before any WebGPU work begins (REQ-385).
        // Asset decode stays native-only; submit() simply returns Err on wasm,
        // which the image paint path already treats as "decode unavailable".
        #[cfg(not(target_arch = "wasm32"))]
        {
            let receiver = Arc::new(Mutex::new(receiver));
            for _ in 0..worker_count.max(1) {
                let receiver = Arc::clone(&receiver);
                std::thread::spawn(move || {
                    loop {
                        let job = match receiver.lock() {
                            Ok(receiver) => receiver.recv(),
                            Err(_) => return,
                        };
                        match job {
                            Ok(job) => job(),
                            Err(_) => return,
                        }
                    }
                });
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (worker_count, receiver);
        Self { sender }
    }

    pub(crate) fn submit(&self, job: AssetDecodeJob) -> Result<(), ()> {
        self.sender.send(job).map_err(|_| ())
    }

    /// Submit a job guarded by `token`. The wrapper skips the job entirely
    /// when the token was cancelled before the worker picked it up.
    pub(crate) fn submit_with_token(
        &self,
        token: &DecodeCancellation,
        job: AssetDecodeJob,
    ) -> Result<(), ()> {
        let guard = token.clone();
        let wrapped: AssetDecodeJob = Box::new(move || {
            if !guard.is_cancelled() {
                job();
            }
        });
        self.submit(wrapped)
    }
}

pub(crate) struct NodeSceneCacheEntry {
    pub(crate) last_used: u64,
    pub(crate) tree_generation: u64,
    pub(crate) node: ViewNode,
    pub(crate) parent_origin: (u32, u32),
    pub(crate) layout_location: (u32, u32),
    pub(crate) size: (u32, u32),
    pub(crate) theme: Theme,
    pub(crate) scale_bits: u32,
    pub(crate) estimated_bytes: usize,
    pub(crate) pinned_epoch: u64,
    pub(crate) scene: Scene,
}

pub(crate) struct SplitPaneTween {
    pub(crate) target: f32,
    pub(crate) from: f32,
    pub(crate) started: Instant,
    pub(crate) duration: std::time::Duration,
    pub(crate) animation: crate::view::AnimationSpec,
    /// REQ-356 velocity-carrying spring state. Present when the easing is
    /// `Easing::SpringPhysics`; the driver owns continuous `x`/`v` and is
    /// integrated per frame instead of a time-normalized curve.
    pub(crate) spring: Option<crate::motion::spring::SpringDriver>,
    pub(crate) spring_clock: Instant,
    pub(crate) spring_settled: bool,
}

pub(crate) type OpacityTween = SplitPaneTween;

impl SplitPaneTween {
    pub(crate) fn new_scalar(
        target: f32,
        from: f32,
        started: Instant,
        duration: std::time::Duration,
        animation: crate::view::AnimationSpec,
    ) -> Self {
        let spring = spring_driver_from_spec(&animation, from, target);
        let spring_clock =
            started + std::time::Duration::from_millis(u64::from(animation.delay_ms));
        Self {
            target,
            from,
            started,
            duration,
            animation,
            spring_clock,
            spring_settled: spring.is_none(),
            spring,
        }
    }

    /// Advances the driver if present; returns the position. Non-spring
    /// tweens fall back to the time-normalized easing curve.
    pub(crate) fn sample(&mut self, now: Instant) -> f32 {
        // Delay: hold the starting value until the delay elapses, matching
        // the time-based path.
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        let raw_elapsed = now.saturating_duration_since(self.started);
        if raw_elapsed < delay {
            return self.from;
        }
        if let Some(driver) = self.spring.as_mut() {
            let dt = now.saturating_duration_since(self.spring_clock);
            self.spring_clock = now;
            // SpringDriver integrates exactly for large dt too, so no substepping needed.
            driver.advance(dt);
            if driver.config.is_settled(driver.state, self.target) {
                self.spring_settled = true;
            }
            if self.spring_settled {
                return self.target;
            }
            return driver.state.position;
        }
        let progress = if self.duration.is_zero() {
            1.0
        } else {
            (raw_elapsed.saturating_sub(delay).as_secs_f32() / self.duration.as_secs_f32())
                .clamp(0.0, 1.0)
        };
        let eased = self
            .animation
            .sample_keyframes(progress)
            .unwrap_or_else(|| crate::view::apply_easing(self.animation.easing, progress));
        self.from + (self.target - self.from) * eased
    }

    /// Read-only position for sampler seams. Same math as `sample(now)` but
    /// never mutates and never advances the driver.
    pub(crate) fn position_at(&self, now: Instant) -> f32 {
        if let Some(driver) = &self.spring {
            if self.spring_settled {
                return self.target;
            }
            return driver.state.position;
        }
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        let elapsed = now
            .saturating_duration_since(self.started)
            .saturating_sub(delay);
        let progress = if self.duration.is_zero() {
            1.0
        } else {
            (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0)
        };
        let eased = self
            .animation
            .sample_keyframes(progress)
            .unwrap_or_else(|| crate::view::apply_easing(self.animation.easing, progress));
        self.from + (self.target - self.from) * eased
    }

    /// Whether this tween still has a value to finish moving.
    pub(crate) fn is_animating(&self) -> bool {
        self.from != self.target || (self.spring.is_some() && !self.spring_settled)
    }

    /// Pin the spring at rest on `target` so a later retarget cannot inherit
    /// stale momentum from a deadline-forced settle.
    pub(crate) fn pin_spring_to_target(&mut self, target: f32) {
        if let Some(driver) = self.spring.as_mut() {
            driver.target = target;
            driver.state = crate::motion::spring::SpringState::new(target, 0.0);
        }
        self.spring_settled = true;
    }

    /// Velocity of the spring driver; zero for time-based tweens.
    pub(crate) fn spring_velocity(&self) -> f32 {
        self.spring
            .as_ref()
            .map_or(0.0, |driver| driver.state.velocity)
    }

    /// Read-only position suitable for inspector/progress reporting. Uses the
    /// last integrated spring position; time-based tweens compute it from
    /// elapsed time instead of mutating sampler state.
    pub(crate) fn inspect_position(&self, now: Instant) -> f32 {
        self.position_at(now)
    }

    /// Force-settle deadline: springs never animate longer than `duration_ms`.
    pub(crate) fn is_finished(&self, now: Instant) -> bool {
        // Springs settle when all axes reach rest; time-based easings finish
        // when their deadline passes. `spring_settled` is only meaningful for
        // spring tweens — non-spring tweens always need the deadline check.
        if self.spring.is_some() && self.spring_settled {
            return true;
        }
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        now.saturating_duration_since(self.started)
            .saturating_sub(delay)
            >= self.duration
    }
}

/// Builds a spring driver for `easing == SpringPhysics`, else None.
pub(crate) fn spring_driver_from_spec(
    animation: &crate::view::AnimationSpec,
    from: f32,
    target: f32,
) -> Option<crate::motion::spring::SpringDriver> {
    if !animation.keyframes.is_empty() {
        return None;
    }
    let crate::view::Easing::SpringPhysics {
        stiffness,
        damping,
        mass_milli,
    } = animation.easing
    else {
        return None;
    };
    let config = crate::motion::spring::Spring {
        stiffness: stiffness.max(1) as f32,
        damping: damping as f32,
        mass: (mass_milli as f32 / 1000.0).max(1e-3),
        rest_position: 0.01,
        rest_speed: 0.01,
    };
    Some(crate::motion::spring::SpringDriver::new(
        config, from, target,
    ))
}

/// Wall-clock cost of the last frame's pipeline stages.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStages {
    pub nodes_ms: f64,
    pub layout_ms: f64,
    pub paint_ms: f64,
}

/// Animated width/height targets for `Frame` views; `None` keeps that axis
/// content-sized.
pub(crate) struct FrameTween {
    pub(crate) target: [Option<f32>; 2],
    pub(crate) from: [Option<f32>; 2],
    pub(crate) started: Instant,
    pub(crate) duration: std::time::Duration,
    pub(crate) animation: crate::view::AnimationSpec,
    /// REQ-356 spring physics per axis; both axes carry their own driver.
    pub(crate) spring: Option<[Option<crate::motion::spring::SpringDriver>; 2]>,
    pub(crate) spring_clock: Instant,
    pub(crate) spring_settled: [bool; 2],
}

impl FrameTween {
    /// Whether either axis still has to finish moving.
    pub(crate) fn is_animating(&self) -> bool {
        self.from != self.target
            || self.spring.as_ref().is_some_and(|drivers| {
                drivers
                    .iter()
                    .zip(self.spring_settled)
                    .any(|(driver, settled)| driver.is_some() && !settled)
            })
    }

    pub(crate) fn pin_springs_to_target(&mut self) {
        if let Some(drivers) = self.spring.as_mut() {
            for (axis, driver) in drivers.iter_mut().enumerate() {
                if let Some(driver) = driver.as_mut() {
                    let target = self.target[axis].unwrap_or(driver.target);
                    driver.target = target;
                    driver.state = crate::motion::spring::SpringState::new(target, 0.0);
                }
            }
        }
        self.spring_settled = [true, true];
    }

    pub(crate) fn new_frame(
        target: [Option<f32>; 2],
        from: [Option<f32>; 2],
        started: Instant,
        duration: std::time::Duration,
        animation: crate::view::AnimationSpec,
    ) -> Self {
        let spring = match animation.easing {
            crate::view::Easing::SpringPhysics {
                stiffness,
                damping,
                mass_milli,
            } => Some(std::array::from_fn(|axis| {
                match (from[axis], target[axis]) {
                    (Some(from), Some(target)) => Some(crate::motion::spring::SpringDriver::new(
                        crate::motion::spring::Spring {
                            stiffness: stiffness.max(1) as f32,
                            damping: damping as f32,
                            mass: (mass_milli as f32 / 1000.0).max(1e-3),
                            rest_position: 0.01,
                            rest_speed: 0.01,
                        },
                        from,
                        target,
                    )),
                    _ => None,
                }
            })),
            _ => None,
        };
        Self {
            target,
            from,
            started,
            duration,
            spring_settled: spring
                .as_ref()
                .map(|drivers| [drivers[0].is_none(), drivers[1].is_none()])
                .unwrap_or([true, true]),
            spring_clock: started + std::time::Duration::from_millis(u64::from(animation.delay_ms)),
            spring,
            animation,
        }
    }

    pub(crate) fn spring_velocity_at(&self, axis: usize) -> f32 {
        self.spring.as_ref().map_or(0.0, |drivers| {
            drivers[axis]
                .as_ref()
                .map_or(0.0, |driver| driver.state.velocity)
        })
    }

    pub(crate) fn is_finished(&self, now: Instant) -> bool {
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        if now
            .saturating_duration_since(self.started)
            .saturating_sub(delay)
            >= self.duration
        {
            return true;
        }
        self.spring.as_ref().is_some_and(|drivers| {
            drivers
                .iter()
                .zip(self.spring_settled)
                .all(|(driver, settled)| settled || driver.is_none())
        })
    }

    pub(crate) fn sample(&mut self, now: Instant) -> [Option<f32>; 2] {
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        let raw_elapsed = now.saturating_duration_since(self.started);
        if raw_elapsed < delay {
            return self.from;
        }
        if let Some(drivers) = self.spring.as_mut() {
            let dt = now.saturating_duration_since(self.spring_clock);
            self.spring_clock = now;
            for (axis, driver) in drivers.iter_mut().enumerate() {
                if let Some(driver) = driver.as_mut() {
                    driver.advance(dt);
                    if driver
                        .config
                        .is_settled(driver.state, self.target[axis].unwrap_or(0.0))
                    {
                        self.spring_settled[axis] = true;
                    }
                }
            }
            return std::array::from_fn(|axis| match (self.from[axis], self.target[axis]) {
                (Some(_), Some(target)) => Some(if self.spring_settled[axis] {
                    target
                } else {
                    drivers[axis]
                        .as_ref()
                        .map_or(target, |driver| driver.state.position)
                }),
                (_, target) => target,
            });
        }
        let progress = if self.duration.is_zero() {
            1.0
        } else {
            (raw_elapsed.saturating_sub(delay).as_secs_f32() / self.duration.as_secs_f32())
                .clamp(0.0, 1.0)
        };
        let eased = self
            .animation
            .sample_keyframes(progress)
            .unwrap_or_else(|| crate::view::apply_easing(self.animation.easing, progress));
        std::array::from_fn(|index| match (self.from[index], self.target[index]) {
            (Some(from), Some(target)) => Some(from + (target - from) * eased),
            (_, target) => target,
        })
    }
}

#[cfg(test)]
mod spring_fix_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn delayed_spring_does_not_jump_on_activation() {
        let start = Instant::now();
        let spec = crate::view::AnimationSpec {
            duration_ms: 1000,
            delay_ms: 200,
            easing: crate::view::Easing::SpringPhysics {
                stiffness: 180,
                damping: 22,
                mass_milli: 1000,
            },
            keyframes: Vec::new(),
        };
        let mut scalar =
            SplitPaneTween::new_scalar(100.0, 0.0, start, Duration::from_millis(1000), spec);
        assert_eq!(scalar.sample(start + Duration::from_millis(199)), 0.0);
        assert_eq!(scalar.sample(start + Duration::from_millis(200)), 0.0);
        let at_201 = scalar.sample(start + Duration::from_millis(201));
        assert!(
            at_201 >= 0.0 && at_201 < 5.0,
            "expected smooth start, got {at_201}"
        );
    }

    #[test]
    fn keyframes_override_spring_physics_in_scalar_sample() {
        let start = Instant::now();
        let spec = crate::view::AnimationSpec {
            duration_ms: 1000,
            delay_ms: 0,
            easing: crate::view::Easing::SpringPhysics {
                stiffness: 180,
                damping: 22,
                mass_milli: 1000,
            },
            keyframes: vec![
                crate::view::Keyframe {
                    at_ms: 0,
                    value: 0.0,
                    easing: None,
                },
                crate::view::Keyframe {
                    at_ms: 200,
                    value: 0.0,
                    easing: None,
                },
                crate::view::Keyframe {
                    at_ms: 1000,
                    value: 1.0,
                    easing: None,
                },
            ],
        };
        let mut scalar =
            SplitPaneTween::new_scalar(1.0, 0.0, start, Duration::from_millis(1000), spec);
        assert!(scalar.spring.is_none());
        let at_200 = scalar.sample(start + Duration::from_millis(200));
        assert!(
            at_200.abs() < 1e-4,
            "expected keyframe hold 0.0, got {at_200}"
        );
    }
}

#[cfg(test)]
mod zero_duration_tween_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn zero_duration_tween_samples_are_finite() {
        let start = Instant::now();
        let spec = crate::view::AnimationSpec {
            duration_ms: 0,
            delay_ms: 0,
            easing: crate::view::Easing::Linear,
            keyframes: Vec::new(),
        };
        let mut scalar = SplitPaneTween::new_scalar(1.0, 0.0, start, Duration::ZERO, spec.clone());
        let v = scalar.sample(start);
        assert!(v.is_finite(), "scalar sample={v}");
        let p = scalar.position_at(start);
        assert!(p.is_finite(), "scalar position_at={p}");
        let mut frame = FrameTween::new_frame(
            [Some(1.0), Some(1.0)],
            [Some(0.0), Some(0.0)],
            start,
            Duration::ZERO,
            spec,
        );
        let f = frame.sample(start);
        assert!(f[0].is_some_and(f32::is_finite), "frame sample={f:?}");
    }
}
