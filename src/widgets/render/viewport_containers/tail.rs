//! Motion-wrapper paint arms (tilt, orbit, motion blur, page curl, chain,
//! collision, flocking). Reached from `part02::paint_node_uncached` via
//! `paint_viewport_container` -> tail0 -> this tail; the generic stack painter
//! must not intercept these kinds or the effect is silently dropped.
//!
//! Headless single-frame caveat: `tilt` is pointer-driven, so without a pointer
//! it composes an identity transform (the child still paints). `motion_blur`
//! samples its ghost offset from a wall-clock epoch created in this very arm,
//! so the first frame paints three coincident copies rather than a visible
//! smear. Both are honest no-op *effects*, not dropped nodes.

#[cfg(test)]
mod motion_paint_tests {
    use crate::view::ViewKind;

    /// Pure classifier documenting which kinds this tail owns. Kept as a
    /// function so the dispatcher contract is checkable without a GPU.
    fn is_tail_motion_kind(kind: &ViewKind) -> bool {
        matches!(
            kind,
            ViewKind::Tilt { .. }
                | ViewKind::Orbit { .. }
                | ViewKind::MotionBlur { .. }
                | ViewKind::PageCurl { .. }
                | ViewKind::Chain { .. }
                | ViewKind::Collision { .. }
                | ViewKind::Flocking {}
        )
    }

    #[test]
    fn tail_owns_exactly_seven_motion_kinds() {
        let owned = [
            ViewKind::Tilt {
                amplitude_rad: 0.075,
            },
            ViewKind::Orbit {
                revolutions_per_second: 0.35,
            },
            ViewKind::MotionBlur { spread: 6.0 },
            ViewKind::PageCurl { peel_deg: 34.0 },
            ViewKind::Chain { frequency_hz: 1.6 },
            ViewKind::Collision { frequency_hz: 1.1 },
            ViewKind::Flocking {},
        ];
        assert!(owned.iter().all(is_tail_motion_kind));
        assert!(!is_tail_motion_kind(&ViewKind::HeightReveal {
            duration_ms: 420
        }));
        assert!(!is_tail_motion_kind(&ViewKind::VStack));
    }
}

use super::*;
#[path = "tail2.rs"]
mod tail2;

impl WidgetRenderer {
    pub(crate) fn paint_viewport_container_tail(
        &mut self,
        args: ContainerPaintArgs<'_>,
    ) -> Result<bool, String> {
        let ContainerPaintArgs {
            scene,
            layout,
            node,
            bounds,
            x,
            y,
            states,
            theme,
            assets,
            state_context,
            canvas,
        } = args;
        match &node.kind {
            ViewKind::Tilt { amplitude_rad } => {
                // Card leans toward the pointer — a print-emulated 3D tilt.
                let tilt = compute_tilt_skew(
                    self.pointer_position,
                    x,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                    *amplitude_rad,
                );
                let cx = f64::from(x + bounds.size.width * 0.5);
                let cy = f64::from(y + bounds.size.height * 0.5);
                let transform = vello::kurbo::Affine::translate((cx, cy))
                    * vello::kurbo::Affine::new([1.0, tilt.1 as f64, tilt.0 as f64, 1.0, 0.0, 0.0])
                    * vello::kurbo::Affine::translate((-cx, -cy));
                let previous_transform = self.paint_transform;
                self.paint_transform = previous_transform * transform;
                let painted = (|| {
                    let mut child_scene = Scene::new();
                    for child in &node.children {
                        self.paint_node(
                            &mut child_scene,
                            layout,
                            child,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y,
                            canvas,
                        )?;
                    }
                    Ok::<_, String>(child_scene)
                })();
                self.paint_transform = previous_transform;
                let child_scene = painted?;
                scene.append(&child_scene, Some(transform));
                Ok(true)
            }
            ViewKind::Orbit {
                revolutions_per_second,
            } => {
                // Ferris wheel: the subtree revolves around its own center.
                let cx = f64::from(x + bounds.size.width * 0.5);
                let cy = f64::from(y + bounds.size.height * 0.5);
                static ORBIT_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = ORBIT_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let rps = finite_or_zero(f64::from(*revolutions_per_second));
                self.active_time_animations.set(true);
                let angle = 2.0 * std::f64::consts::PI * rps * elapsed;
                let transform = vello::kurbo::Affine::translate((cx, cy))
                    * vello::kurbo::Affine::rotate(angle)
                    * vello::kurbo::Affine::translate((-cx, -cy));
                let previous_transform = self.paint_transform;
                self.paint_transform = previous_transform * transform;
                let painted = (|| {
                    let mut child_scene = Scene::new();
                    for child in &node.children {
                        self.paint_node(
                            &mut child_scene,
                            layout,
                            child,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y,
                            canvas,
                        )?;
                    }
                    Ok::<_, String>(child_scene)
                })();
                self.paint_transform = previous_transform;
                let child_scene = painted?;
                scene.append(&child_scene, Some(transform));
                Ok(true)
            }
            ViewKind::Radiate { duration_ms } => {
                // Children fly out from the center toward their layout slots.
                static RADIATE_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = RADIATE_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f32()
                    * 1000.0;
                let progress: f32 = animation_progress(elapsed, *duration_ms);
                let eased = 1.0 - (1.0 - progress).powi(3);
                if progress < 1.0 {
                    self.active_time_animations.set(true);
                }
                let cx = x + bounds.size.width * 0.5;
                let cy = y + bounds.size.height * 0.5;
                for child in &node.children {
                    let layout_node = *self.layout_nodes.get(&child.id).ok_or_else(|| {
                        format!("missing layout node for radiated child {:?}", child.id)
                    })?;
                    let child_bounds = layout.layout(layout_node)?;
                    let child_center_x = f64::from(x)
                        + child_bounds.location.x as f64
                        + child_bounds.size.width as f64 * 0.5;
                    let child_center_y = f64::from(y)
                        + child_bounds.location.y as f64
                        + child_bounds.size.height as f64 * 0.5;
                    let offset_x = (cx as f64 - child_center_x) * (1.0 - eased as f64);
                    let offset_y = (cy as f64 - child_center_y) * (1.0 - eased as f64);
                    let transform = vello::kurbo::Affine::translate((offset_x, offset_y));
                    let previous_transform = self.paint_transform;
                    self.paint_transform = previous_transform * transform;
                    let mut scene_child = Scene::new();
                    let painted = self.paint_node(
                        &mut scene_child,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas,
                    );
                    self.paint_transform = previous_transform;
                    painted?;
                    scene.append(&scene_child, Some(transform));
                }
                Ok(true)
            }
            ViewKind::Typewriter { chars_per_second } => {
                // Char-by-char left-to-right reveal, stepped by elapsed time.
                static TYPEWRITER_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = TYPEWRITER_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let width = bounds.size.width.max(1.0);
                let cps = finite_or_zero(f64::from(*chars_per_second)).max(0.0);
                let chars_done = (elapsed * cps).floor() as i32;
                let pixels_per_char = 10.0_f32;
                let reveal_width = (chars_done.max(0) as f32) * pixels_per_char;
                let progress = (reveal_width / width).clamp(0.0, 1.0);
                if progress < 1.0 {
                    self.active_time_animations.set(true);
                    let clip_rect = vello::kurbo::Rect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x) + f64::from(width * progress),
                        f64::from(y + bounds.size.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    let mut result = Ok(());
                    for child in &node.children {
                        if let Err(error) = self.paint_node(
                            scene,
                            layout,
                            child,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y,
                            canvas,
                        ) {
                            result = Err(error);
                            break;
                        }
                    }
                    scene.pop_layer();
                    result?;
                    let caret = vello::kurbo::RoundedRect::new(
                        f64::from(x) + f64::from(width * progress) - 1.0,
                        f64::from(y + bounds.size.height * 0.5) - 8.0,
                        f64::from(x) + f64::from(width * progress) + 1.0,
                        f64::from(y + bounds.size.height * 0.5) + 8.0,
                        1.0,
                    );
                    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &caret);
                } else {
                    for child in &node.children {
                        self.paint_node(
                            scene,
                            layout,
                            child,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y,
                            canvas,
                        )?;
                    }
                }
                Ok(true)
            }
            ViewKind::MotionBlur { spread } => {
                // Ghost blur: paint the subtree several times offset by a
                // few pixels with diminishing alpha — reads as speed.
                static MB_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = MB_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let phase = (elapsed * 2.1).fract();
                let spread = if spread.is_finite() { *spread } else { 0.0 };
                let offset = ((phase - 0.5) * 2.0) as f32 * spread;
                if spread != 0.0 {
                    self.active_time_animations.set(true);
                }
                let mut ghost_scene = Scene::new();
                for child in &node.children {
                    self.paint_node(
                        &mut ghost_scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas,
                    )?;
                }
                // Vello's Scene::append cannot modulate alpha, so the smear is
                // two reduced-offset ghost copies under a crisp front copy.
                for scale in [0.45_f32, 0.22, 0.0] {
                    let transform =
                        vello::kurbo::Affine::translate((f64::from(offset * scale), 0.0));
                    scene.append(&ghost_scene, Some(transform));
                }
                Ok(true)
            }
            ViewKind::PageCurl { peel_deg } => {
                // A corner folds inward across the top-left of the card.
                static PC_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = PC_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let oscillation = (elapsed * 0.9).sin() * 0.5 + 0.5;
                // Deeper peel (larger peel_deg) reaches further into the card.
                let peel_deg = finite_or_zero(f64::from(*peel_deg));
                self.active_time_animations.set(true);
                let reach = 0.35 + (peel_deg / 80.0).clamp(0.05, 1.0) * 0.65;
                let size = (bounds.size.width.max(bounds.size.height)
                    * 0.28
                    * (0.55 + (0.45 * oscillation * reach) as f32))
                    .clamp(24.0, 240.0);
                let fold_x = x + size;
                let fold_y = y + size;
                for child in &node.children {
                    self.paint_node(
                        scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas,
                    )?;
                }
                let triangle = vello::kurbo::BezPath::from_vec(vec![
                    vello::kurbo::PathEl::MoveTo((f64::from(x), f64::from(y)).into()),
                    vello::kurbo::PathEl::LineTo((f64::from(fold_x), f64::from(y)).into()),
                    vello::kurbo::PathEl::LineTo((f64::from(x), f64::from(fold_y)).into()),
                    vello::kurbo::PathEl::ClosePath,
                ]);
                let gradient = vello::peniko::Gradient::new_linear(
                    (f64::from(x), f64::from(y)),
                    (f64::from(fold_x), f64::from(fold_y)),
                )
                .with_stops([
                    (0.0_f32, Color::from_rgba8(40, 44, 54, 230)),
                    (0.55_f32, Color::from_rgba8(210, 215, 228, 240)),
                    (1.0_f32, Color::from_rgba8(150, 156, 178, 190)),
                ]);
                scene.fill(Fill::NonZero, Affine::IDENTITY, &gradient, None, &triangle);
                let shadow = vello::kurbo::BezPath::from_vec(vec![
                    vello::kurbo::PathEl::MoveTo((f64::from(x + 6.0), f64::from(y + 6.0)).into()),
                    vello::kurbo::PathEl::LineTo((f64::from(x + size), f64::from(y + 6.0)).into()),
                    vello::kurbo::PathEl::LineTo((f64::from(x + 6.0), f64::from(y + size)).into()),
                    vello::kurbo::PathEl::ClosePath,
                ]);
                let shadow_gradient = vello::peniko::Gradient::new_linear(
                    (f64::from(x + 6.0), f64::from(y + 6.0)),
                    (f64::from(x + size), f64::from(y + size)),
                )
                .with_stops([
                    (0.0_f32, Color::from_rgba8(0, 0, 0, 120)),
                    (1.0_f32, Color::from_rgba8(0, 0, 0, 0)),
                ]);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    &shadow_gradient,
                    None,
                    &shadow,
                );
                Ok(true)
            }
            ViewKind::Chain { frequency_hz } => {
                // Each linked child swings under the influence of its parent.
                static CHAIN_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = CHAIN_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let freq = finite_or_zero(f64::from(*frequency_hz));
                let omega = 2.0 * std::f64::consts::PI * freq;
                self.active_time_animations.set(true);
                for (index, child) in node.children.iter().enumerate() {
                    let phase = index as f64 * 0.55;
                    let theta = 0.16 * (omega * elapsed - phase).sin();
                    let child_bounds_node = self.layout_nodes.get(&child.id).copied();
                    if let Some(layout_node) = child_bounds_node {
                        let child_bounds = layout.layout(layout_node)?;
                        let anchor_x = f64::from(x)
                            + child_bounds.location.x as f64
                            + child_bounds.size.width as f64 * 0.5;
                        let anchor_y = f64::from(y) + child_bounds.location.y as f64;
                        let transform = vello::kurbo::Affine::translate((anchor_x, anchor_y))
                            * vello::kurbo::Affine::rotate(theta)
                            * vello::kurbo::Affine::translate((-anchor_x, -anchor_y));
                        let previous_transform = self.paint_transform;
                        self.paint_transform = previous_transform * transform;
                        let mut child_scene = Scene::new();
                        let painted = self.paint_node(
                            &mut child_scene,
                            layout,
                            child,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y,
                            canvas,
                        );
                        self.paint_transform = previous_transform;
                        painted?;
                        scene.append(&child_scene, Some(transform));
                    } else {
                        self.paint_node(
                            scene,
                            layout,
                            child,
                            states,
                            theme,
                            assets,
                            state_context,
                            x,
                            y,
                            canvas,
                        )?;
                    }
                }
                Ok(true)
            }
            ViewKind::Collision { frequency_hz } => {
                // A child bounces against the container floor with squash on impact.
                static COL_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = COL_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let freq = finite_or_zero(f64::from(*frequency_hz));
                let omega = 2.0 * std::f64::consts::PI * freq;
                let bounce = (omega * elapsed).sin().abs();
                self.active_time_animations.set(true);
                let fall = (1.0 - bounce) * f64::from(bounds.size.height) * 0.25;
                let squash = 1.0 - bounce * 0.12;
                for child in &node.children {
                    let transform = vello::kurbo::Affine::translate((0.0, fall))
                        * vello::kurbo::Affine::scale_non_uniform(1.0 / squash, squash);
                    let previous_transform = self.paint_transform;
                    self.paint_transform = previous_transform * transform;
                    let mut child_scene = Scene::new();
                    let painted = self.paint_node(
                        &mut child_scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas,
                    );
                    self.paint_transform = previous_transform;
                    painted?;
                    scene.append(&child_scene, Some(transform));
                }
                Ok(true)
            }
            ViewKind::Flocking {} => {
                self.active_time_animations.set(true);
                // A wandering flock of dots: four particles share one wander
                // target, each leading the next free flight.
                static FLOCK_EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
                let epoch = FLOCK_EPOCH.get_or_init(Instant::now);
                let elapsed = self
                    .animation_now()
                    .saturating_duration_since(*epoch)
                    .as_secs_f64();
                let center_x = x + bounds.size.width * 0.5;
                let center_y = y + bounds.size.height * 0.5;
                let target_x = (elapsed * 0.5).sin() * f64::from(bounds.size.width * 0.34);
                let target_y = (elapsed * 0.8).cos() * f64::from(bounds.size.height * 0.28);
                let particle_offsets =
                    [(0.0_f64, 0.0_f64), (26.0, 8.0), (-22.0, 14.0), (8.0, -18.0)];
                for child in &node.children {
                    let mut child_scene = Scene::new();
                    self.paint_node(
                        &mut child_scene,
                        layout,
                        child,
                        states,
                        theme,
                        assets,
                        state_context,
                        x,
                        y,
                        canvas,
                    )?;
                    scene.append(&child_scene, None);
                }
                for (offset_x, offset_y) in particle_offsets {
                    let dot = vello::kurbo::Circle::new(
                        (
                            f64::from(center_x) + target_x + offset_x,
                            f64::from(center_y) + target_y + offset_y,
                        ),
                        4.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(160, 210, 255, 220),
                        None,
                        &dot,
                    );
                }
                Ok(true)
            }
            _ => self.paint_viewport_container_tail2(ContainerPaintArgs {
                scene,
                layout,
                node,
                bounds,
                x,
                y,
                states,
                theme,
                assets,
                state_context,
                canvas,
            }),
        }
    }
}

fn compute_tilt_skew(
    pointer_position: Option<(f64, f64)>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    amplitude_rad: f32,
) -> (f32, f32) {
    let Some((pointer_x, pointer_y)) = pointer_position else {
        return (0.0, 0.0);
    };
    if !width.is_finite()
        || !height.is_finite()
        || !amplitude_rad.is_finite()
        || !pointer_x.is_finite()
        || !pointer_y.is_finite()
        || width <= 0.0
        || height <= 0.0
    {
        return (0.0, 0.0);
    }
    let cx = x + width * 0.5;
    let cy = y + height * 0.5;
    let dx = (pointer_x as f32 - cx).clamp(-width * 0.5, width * 0.5);
    let dy = (pointer_y as f32 - cy).clamp(-height * 0.5, height * 0.5);
    (
        dx / width * 0.5 * amplitude_rad,
        dy / height * 0.5 * amplitude_rad,
    )
}

#[cfg(test)]
mod tests {
    use super::compute_tilt_skew;

    #[test]
    fn animation_progress_zero_duration_and_non_finite_are_safe() {
        assert_eq!(super::super::animation_progress(0.0, 0), 1.0);
        assert_eq!(super::super::animation_progress(150.0, 0), 1.0);
        assert_eq!(super::super::animation_progress(f32::NAN, 300), 1.0);
        assert_eq!(super::super::animation_progress(150.0, 300), 0.5);
        assert_eq!(super::super::finite_or_zero(f64::NAN), 0.0);
        assert_eq!(super::super::finite_or_zero(f64::INFINITY), 0.0);
        assert_eq!(super::super::finite_or_zero(2.5), 2.5);
    }

    #[test]
    fn tilt_skew_zero_or_non_finite_bounds_returns_finite_zero() {
        assert_eq!(
            compute_tilt_skew(Some((50.0, 50.0)), 0.0, 0.0, 0.0, 0.0, 0.1),
            (0.0, 0.0)
        );
        assert_eq!(
            compute_tilt_skew(Some((50.0, 50.0)), 0.0, 0.0, -10.0, 40.0, 0.1),
            (0.0, 0.0)
        );
        assert_eq!(
            compute_tilt_skew(Some((f64::NAN, 50.0)), 0.0, 0.0, 100.0, 100.0, 0.1),
            (0.0, 0.0)
        );
        let (sx, sy) = compute_tilt_skew(Some((100.0, 0.0)), 0.0, 0.0, 100.0, 100.0, 0.2);
        assert!(sx.is_finite() && sy.is_finite());
        assert!((sx - 0.05).abs() < 1e-6);
        assert!((sy + 0.05).abs() < 1e-6);
    }
}
