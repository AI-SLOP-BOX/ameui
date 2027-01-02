//! Opt-in interpolation of layout moves.
//!
//! When the renderer paints the tree, any node whose retained layout box
//! shifted between frames participates in a short `LayoutMotionTween` that
//! eases the rectangle from its previous position toward the current one.
//! Layout itself is recomputed to the final configuration immediately; the
//! tween only offsets the paint traversal (`x`/`y`), never the layout tree,
//! clip bounds, or hit-testing geometry. Nodes appearing in this frame are
//! unaffected, and nodes that disappeared stop participating entirely.

use super::*;

/// One entry per node whose drawn position trails its laid-out position.
pub(crate) struct LayoutMotionTween {
    /// Distance this frame's painted position should start from, in
    /// logical pixels. Decays to zero at `duration`.
    pub(crate) start_offset: [f32; 2],
    pub(crate) started: Instant,
    pub(crate) duration: std::time::Duration,
    pub(crate) easing: crate::view::Easing,
}

impl LayoutMotionTween {
    /// Returns the interpolated residual offset, decaying `start_offset` toward
    /// zero as the tween's progress approaches 1. The second return value is
    /// `true` when the tween is finished and should be dropped.
    fn sample(&self, now: Instant) -> ([f32; 2], bool) {
        let elapsed = now.saturating_duration_since(self.started);
        let progress = if self.duration.is_zero() {
            1.0
        } else {
            (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0)
        };
        let eased = self.easing.sample_progress(progress);
        let residual = [
            self.start_offset[0] * (1.0 - eased),
            self.start_offset[1] * (1.0 - eased),
        ];
        (residual, progress >= 1.0)
    }
}

/// Local copy of the layout bounds tuple so we can take either the frame-previous
/// bounds or the vanished stash (both are different sources with the same shape).
#[derive(Clone, Copy)]
struct CopyBounds([f32; 4]);
impl CopyBounds {
    fn new(v: [f32; 4]) -> Self {
        Self(v)
    }
    fn into_inner(self) -> [f32; 4] {
        self.0
    }
}
impl From<[f32; 4]> for CopyBounds {
    fn from(v: [f32; 4]) -> Self {
        Self(v)
    }
}

impl WidgetRenderer {
    pub(super) fn collect_layout_bounds(
        &mut self,
        layout: &LayoutTree,
        node: &crate::view::ViewNode,
        parent_x: f32,
        parent_y: f32,
        into: &mut std::collections::HashMap<crate::view::NodePath, [f32; 4]>,
    ) -> Result<(), String> {
        // Like paint_node, locations are accumulated top-down. Using the same
        // coordinate chain keeps equality checks stable across frames even
        // when ancestors translate.
        let Some(layout_node) = self.layout_nodes.get(&node.id).copied() else {
            // Virtual rows materialize their layout only when mounted into the
            // window; the app can legitimately hand us detached subtrees between
            // builds. Skipping here keeps the bounds map partial.
            return Ok(());
        };
        let bounds = layout.layout(layout_node)?;
        let x = parent_x + bounds.location.x;
        let y = parent_y + bounds.location.y;
        into.insert(
            node.identity.clone(),
            [x, y, bounds.size.width, bounds.size.height],
        );
        for child in &node.children {
            self.collect_layout_bounds(layout, child, x, y, into)?;
        }
        Ok(())
    }

    /// Call after the taffy layout pass when the layout tree is known intact.
    /// Computes the absolute bounds map for this frame and creates tweens for
    /// nodes that moved since the previous draw. Clears tweens whose node is
    /// gone from the tree and stamps the current map for the next frame.
    pub(crate) fn update_layout_motion(
        &mut self,
        layout: &LayoutTree,
        tree: &crate::view::ViewTree,
        shell_box: crate::layout::LayoutBox,
        top_offset: f32,
        compute_dirty: bool,
    ) -> Result<(), String> {
        // Bounds are always collected: exit-presence ghost detection needs
        // them to fade a vanishing AnimatedVisibility subtree even when the
        // whole-app presence gate stays off (REQ-357 phase 3).

        let origin_x = shell_box.location.x;
        let origin_y = shell_box.location.y + top_offset;
        let mut current = std::collections::HashMap::with_capacity(self.layout_nodes.len());
        self.collect_layout_bounds(layout, &tree.root, origin_x, origin_y, &mut current)?;
        static LAYOUT_MOTION_DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *LAYOUT_MOTION_DEBUG
            .get_or_init(|| std::env::var_os("AME_LAYOUT_MOTION_DEBUG").is_some())
        {
            for (identity, rect) in &current {
                eprintln!("motion-current {identity:?} -> {rect:?}");
            }
            for (identity, rect) in &self.previous_layout_bounds {
                eprintln!("motion-previous {identity:?} -> {rect:?}");
            }
        }
        const MIN_DELTA_PX: f32 = 1.0;
        let now = self.animation_now();
        if self.reduced_motion {
            self.layout_motion_tweens.clear();
            self.vanished_motion_tweens.clear();
        } else if self.layout_motion_enabled {
            // Walk top-down so each node only animates its delta *relative* to
            // its ancestors. Because `paint_node` adds `layout_motion_offset`
            // directly into `parent_x`/`parent_y` and passes them to children,
            // storing raw absolute deltas on both ancestor and descendants
            // compounds offsets by tree depth (making whole screens drop in).
            self.record_relative_layout_motion(&tree.root, &current, 0.0, 0.0, now, MIN_DELTA_PX);
        }
        // Stash transient tweens instead of dropping them so virtual-list
        // row that exit and re-enter the window keep their velocity. Entries
        // older than the grace horizon are evicted; re-insertion re-arms a
        // resumed tween from the vanished position with residual decay.
        if !self.layout_motion_tweens.is_empty() {
            let mut kept = Vec::with_capacity(self.layout_motion_tweens.len());
            let mut vanished = Vec::new();
            for (identity, tween) in std::mem::take(&mut self.layout_motion_tweens) {
                if current.contains_key(&identity) {
                    kept.push((identity, tween));
                } else {
                    vanished.push((identity, tween));
                }
            }
            self.layout_motion_tweens.extend(kept);
            for (identity, tween) in vanished {
                // Skip entries without recorded previous bounds instead of
                // falling back to `[0.0; 4]`, which would launch remounted
                // nodes from the top-left corner `(0, 0)`.
                let Some(vanished_bounds) = self.previous_layout_bounds.get(&identity).copied()
                else {
                    continue;
                };
                let recency_key = crate::wasm_time::Instant::now();
                self.vanished_motion_tweens
                    .insert(identity.clone(), (vanished_bounds, tween, recency_key));
            }
            self.vanished_motion_tweens
                .retain(|_, (_, _, vanished_at)| {
                    vanished_at.elapsed() < std::time::Duration::from_millis(1_600)
                });
        }
        if !self.reduced_motion
            && self.layout_motion_enabled
            && !self.layout_motion_tweens.is_empty()
        {
            self.followup_redraw_requested = true;
        }
        if compute_dirty {
            self.last_dirty_region =
                Self::compute_dirty_region_from_maps(&self.previous_layout_bounds, &current);
        }
        self.previous_layout_bounds = current;
        Ok(())
    }

    fn record_relative_layout_motion(
        &mut self,
        node: &crate::view::ViewNode,
        current: &std::collections::HashMap<crate::view::NodePath, [f32; 4]>,
        ancestor_dx: f32,
        ancestor_dy: f32,
        now: Instant,
        min_delta_px: f32,
    ) {
        let mut next_dx = ancestor_dx;
        let mut next_dy = ancestor_dy;
        if let Some(rect) = current.get(&node.identity) {
            let previous = if let Some(bounds) = self.previous_layout_bounds.get(&node.identity) {
                Some(CopyBounds::new(*bounds))
            } else {
                self.vanished_motion_tweens
                    .get(&node.identity)
                    .map(|(vanished_bounds, _, _)| CopyBounds::new(*vanished_bounds))
            };
            if let Some(previous) = previous {
                // Consume the vanished stash entry so it doesn't double-count
                // on subsequent reinserts.
                self.vanished_motion_tweens.remove(&node.identity);
                let previous = previous.into_inner();
                if previous[2] <= 0.0 && previous[3] <= 0.0 && rect[2] > 0.0 && rect[3] > 0.0 {
                    next_dx = ancestor_dx;
                    next_dy = ancestor_dy;
                } else {
                    let abs_dx = previous[0] - rect[0];
                    let abs_dy = previous[1] - rect[1];
                    let local_dx = abs_dx - ancestor_dx;
                    let local_dy = abs_dy - ancestor_dy;
                    if local_dx.abs() > min_delta_px || local_dy.abs() > min_delta_px {
                        let shared = self
                            .frame_tweens
                            .get(&node.identity)
                            .filter(|tween| !tween.is_finished(now))
                            .map(|tween| (tween.started, tween.duration, tween.animation.easing));
                        let (started, duration, easing) = shared.unwrap_or((
                            now,
                            std::time::Duration::from_millis(200),
                            crate::view::Easing::EaseOutCubic,
                        ));
                        self.layout_motion_tweens.insert(
                            node.identity.clone(),
                            LayoutMotionTween {
                                start_offset: [local_dx, local_dy],
                                started,
                                duration,
                                easing,
                            },
                        );
                        next_dx = abs_dx;
                        next_dy = abs_dy;
                    }
                }
            }
        }
        for child in &node.children {
            self.record_relative_layout_motion(child, current, next_dx, next_dy, now, min_delta_px);
        }
    }

    pub(crate) fn prune_vanished_motion_tweens(&mut self) {
        if !self.vanished_motion_tweens.is_empty() {
            self.vanished_motion_tweens
                .retain(|_, (_, _, vanished_at)| {
                    vanished_at.elapsed() < std::time::Duration::from_millis(1_600)
                });
        }
    }

    /// Position offset for the current frame's interpolated paint rect, or
    /// (0, 0) when nothing is animating for this node. Finished tweens are
    /// removed as they finish.
    pub(crate) fn layout_motion_offset(&mut self, identity: &crate::view::NodePath) -> (f32, f32) {
        if self.reduced_motion {
            self.layout_motion_tweens.clear();
            self.vanished_motion_tweens.clear();
            return (0.0, 0.0);
        }
        if !self.layout_motion_enabled || self.layout_motion_tweens.is_empty() {
            return (0.0, 0.0);
        }
        let Some(tween) = self.layout_motion_tweens.get(identity) else {
            return (0.0, 0.0);
        };
        let (offset, done) = tween.sample(self.animation_now());
        if done {
            self.layout_motion_tweens.remove(identity);
            return (0.0, 0.0);
        }
        (offset[0], offset[1])
    }
}
