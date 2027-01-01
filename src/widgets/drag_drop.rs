use super::*;

#[path = "drag_drop_keyboard.rs"]
mod drag_drop_keyboard;

fn drop_position_for_target(
    target: &DropTargetBounds,
    x: f64,
    y: f64,
) -> crate::event::DropPosition {
    let (local_x, local_y) = paint_local_point(target.paint_transform, x, y);
    drop_position_for_rect(
        target.preview,
        [target.x, target.y, target.width, target.height],
        local_x,
        local_y,
    )
}

impl WidgetRenderer {
    /// Indices of drop targets to consider for a hit test: all of them when any
    /// target carries a non-identity paint transform (the grid prunes on raw
    /// laid-out geometry and would drop the transformed hit).
    fn drop_target_indices_for(&mut self, x: f64, y: f64) -> Vec<usize> {
        if self
            .drop_target_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            return (0..self.drop_target_bounds.len()).collect();
        }
        self.drop_target_hit_index
            .candidates(
                self.drop_target_bounds.len(),
                |index| {
                    let bounds = &self.drop_target_bounds[index];
                    [bounds.x, bounds.y, bounds.width, bounds.height]
                },
                x,
                y,
            )
            .into_iter()
            .collect()
    }
}

impl WidgetRenderer {
    /// Topmost `GestureSurface` under `(x, y)`, inclusive of invisible
    /// (`pointer-events: none`) surfaces — an OS gesture has no hit-opacity
    /// semantics, and layout bounds still claim it.
    pub(crate) fn gesture_surface_at(
        &self,
        x: f64,
        y: f64,
    ) -> Option<crate::widgets::GestureSurfaceBounds> {
        self.gesture_surface_bounds
            .iter()
            .rev()
            .find(|bounds| super::hit_test::contains_gesture_surface(bounds, x, y))
            .cloned()
    }

    /// Sets the drag activation threshold in pixels (#3176). Non-finite or
    /// negative values fall back to the historical 5.0px mouse default.
    pub fn set_drag_activation_threshold(&mut self, threshold: f64) {
        self.drag_activation_threshold = if threshold.is_finite() && threshold >= 0.0 {
            threshold
        } else {
            crate::drag_machine::DragMachine::ACTIVATION_THRESHOLD
        };
    }

    /// Sets the activation threshold from a pointer kind's default table
    /// (#3176): mouse 5px, touch 10px, stylus 3px.
    pub fn set_drag_pointer_kind(&mut self, kind: crate::app::CanvasPointerKind) {
        self.drag_activation_threshold =
            crate::drag_machine::DragMachine::default_threshold_for(kind);
    }

    pub fn begin_pointer_drag(&mut self, x: f64, y: f64) -> bool {
        self.keyboard_drag = None;
        // A fresh press supersedes any stretch still decaying from the last
        // release, and starts a new trailing-window of pointer samples.
        self.drag_release_stretch = None;
        self.drag_release_source = None;
        self.drag_release_samples.clear();
        let source_indices = if self
            .drag_source_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.drag_source_bounds.len()).collect::<Vec<_>>()
        } else {
            self.drag_source_hit_index
                .candidates(
                    self.drag_source_bounds.len(),
                    |index| {
                        let bounds = &self.drag_source_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let source_index = source_indices.into_iter().rev().find(|index| {
            self.drag_source_bounds
                .get(*index)
                .is_some_and(|bounds| contains_drag_source(bounds, x, y))
        });
        let source = source_index.and_then(|index| self.drag_source_bounds.get(index));
        if let Some(source) = source {
            self.drag_release_source = Some(source.identity.clone());
            self.drag_release_samples.push((Instant::now(), (x, y)));
            self.machines.drag.begin_with_threshold(
                crate::drag_machine::DragStartSpec {
                    source_id: source.id,
                    action_id: source.action_id.clone(),
                    payload: source.payload.clone(),
                    source_width: source.width,
                    source_height: source.height,
                    x,
                    y,
                },
                self.drag_activation_threshold,
            );
        }
        self.last_drag_autoscroll_tick = None;
        self.machines.drag.has_pending()
    }

    pub fn update_external_file_drag(&mut self, path: String, x: f64, y: f64) {
        self.external_file_drag = Some(ExternalFileDrag { path, x, y });
        self.invalidate_paint_cache();
    }

    pub fn move_external_file_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(drag) = self.external_file_drag.as_mut() else {
            return false;
        };
        if drag.x == x && drag.y == y {
            return false;
        }
        drag.x = x;
        drag.y = y;
        self.invalidate_paint_cache();
        true
    }

    pub fn clear_external_file_drag(&mut self) -> bool {
        if self.external_file_drag.take().is_none() {
            return false;
        }
        self.invalidate_paint_cache();
        true
    }

    pub fn external_drop_target_at(
        &mut self,
        x: f64,
        y: f64,
        path: &str,
    ) -> Option<(ViewId, String, crate::event::DropPosition)> {
        let target_index = self
            .drop_target_indices_for(x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.drop_target_bounds.get(*index).is_some_and(|target| {
                    drop_target_accepts_file(&target.accepts, path)
                        && contains_drop_target(target, x, y)
                })
            })?;
        let target = self.drop_target_bounds.get(target_index)?;
        Some((
            target.id,
            target.action_id.clone(),
            drop_position_for_target(target, x, y),
        ))
    }

    /// Returns the source action once the pointer crosses a small drag threshold.
    pub fn update_pointer_drag(&mut self, x: f64, y: f64) -> Option<(ViewId, String, String)> {
        self.push_drag_release_sample(x, y);
        let activated = self.machines.drag.update(x, y);
        if activated.is_some() {
            self.last_drag_autoscroll_tick = Some(Instant::now());
        }
        activated
    }

    /// Append a trailing pointer sample for release-speed estimation. Samples
    /// older than the window are dropped so a slow final drift cannot dilute
    /// a quick flick at release (REQ-259).
    fn push_drag_release_sample(&mut self, x: f64, y: f64) {
        if self.drag_release_samples.is_empty() {
            return;
        }
        let now = Instant::now();
        self.drag_release_samples.push((now, (x, y)));
        let cutoff = now.checked_sub(DRAG_RELEASE_SAMPLE_WINDOW);
        let keep = self
            .drag_release_samples
            .iter()
            .position(|(stamp, _)| cutoff.is_none_or(|cutoff| *stamp >= cutoff));
        match keep {
            Some(index) => {
                self.drag_release_samples.drain(..index);
            }
            None => self.drag_release_samples.clear(),
        }
    }

    /// Pointer speed (logical px/s) over the trailing drag samples, or 0 when
    /// there are fewer than two usable samples in the window (REQ-259).
    fn drag_release_speed(&self) -> f32 {
        let samples = &self.drag_release_samples;
        if samples.len() < 2 {
            return 0.0;
        }
        let last = samples.last().expect("samples are non-empty");
        let first_index = samples
            .iter()
            .position(|(stamp, _)| {
                last.0.saturating_duration_since(*stamp) <= DRAG_RELEASE_SAMPLE_WINDOW
            })
            .unwrap_or(samples.len() - 1);
        if samples.len() - first_index < 2 {
            return 0.0;
        }
        let first = &samples[first_index];
        let dt = last.0.saturating_duration_since(first.0).as_secs_f32();
        if dt <= 1e-3 {
            return 0.0;
        }
        let dx = last.1.0 - first.1.0;
        let dy = last.1.1 - first.1.1;
        ((dx * dx + dy * dy).sqrt() / f64::from(dt)) as f32
    }

    /// Current stretch factor for `identity`: the recorded peak spring-decayed
    /// toward 1.0, or `None` once it has settled. Expired entries are cleared.
    pub(crate) fn sample_drag_release_stretch(
        &mut self,
        identity: &crate::view::NodePath,
    ) -> Option<f32> {
        let now = Instant::now();
        let expired = self
            .drag_release_stretch
            .as_ref()
            .is_some_and(|(_, stamp, _)| {
                now.saturating_duration_since(*stamp) >= DRAG_RELEASE_STRETCH_HORIZON
            });
        if expired {
            self.drag_release_stretch = None;
            return None;
        }
        let (source, stamp, factor) = self.drag_release_stretch.as_ref()?;
        if source != identity {
            return None;
        }
        let elapsed = now.saturating_duration_since(*stamp).as_secs_f32();
        let sampled = 1.0 + (factor - 1.0) * (-elapsed / DRAG_RELEASE_STRETCH_TAU_SECS).exp();
        (sampled > 1.0 + 1e-4).then_some(sampled)
    }

    /// Whether a drag release left a stretch still waiting to be painted.
    /// Hosts use this to request one redraw so the effect is actually shown.
    pub(crate) fn has_pending_drag_release_stretch(&self) -> bool {
        self.drag_release_stretch.is_some()
    }

    #[cfg(test)]
    pub(crate) fn recorded_drag_release_stretch(&self) -> Option<(crate::view::NodePath, f32)> {
        self.drag_release_stretch
            .as_ref()
            .map(|(identity, _, factor)| (identity.clone(), *factor))
    }

    #[cfg(test)]
    pub(crate) fn set_drag_release_stretch_stamp(&mut self, stamp: Instant) {
        if let Some((_, current, _)) = self.drag_release_stretch.as_mut() {
            *current = stamp;
        }
    }

    /// Ends a drag and returns the hovered target's action and source payload.
    pub fn end_pointer_drag(&mut self, x: f64, y: f64) -> DragRelease {
        let (was_drag, drop_action, released_payload) = self.end_pointer_drag_inner(x, y);
        if was_drag {
            let stretch = drag_release_stretch(self.drag_release_speed());
            if stretch > 1.0 + 1e-4
                && let Some(identity) = self.drag_release_source.take()
            {
                self.drag_release_stretch = Some((identity, Instant::now(), stretch));
            }
            self.drag_release_samples.clear();
        }
        (was_drag, drop_action, released_payload)
    }

    fn end_pointer_drag_inner(&mut self, x: f64, y: f64) -> DragRelease {
        let (was_active, drag_data) = self.machines.drag.end();
        self.last_drag_autoscroll_tick = None;
        let Some((_source_id, _action_id, payload)) = drag_data else {
            return (false, None, None);
        };
        if !was_active {
            return (false, None, Some(payload));
        }
        let target_index = self
            .drop_target_indices_for(x, y)
            .into_iter()
            .rev()
            .find(|index| {
                self.drop_target_bounds.get(*index).is_some_and(|bounds| {
                    contains_drop_target(bounds, x, y)
                        && drop_target_accepts_internal(&bounds.accepts, &payload)
                })
            });
        let target = target_index.and_then(|index| self.drop_target_bounds.get(index));
        (
            true,
            target.map(|target| {
                (
                    target.id,
                    target.action_id.clone(),
                    payload.clone(),
                    drop_position_for_target(target, x, y),
                )
            }),
            Some(payload),
        )
    }

    pub fn cancel_pointer_drag(&mut self) -> bool {
        let cancelled = self.machines.drag.cancel();
        self.last_drag_autoscroll_tick = None;
        self.drag_release_samples.clear();
        self.drag_release_source = None;
        cancelled
    }

    pub fn pointer_drag_active(&self) -> bool {
        self.machines.drag.is_active()
    }

    /// Resolve the focused drag source through the lazy frame identity index.
    /// Test accessor for the first registered drag source's screen rect.
    #[cfg(test)]
    pub(crate) fn first_drag_source_bounds(&self) -> Option<[f32; 4]> {
        self.drag_source_bounds
            .first()
            .map(|b| [b.x, b.y, b.width, b.height])
    }

    pub fn focused_drag_source_id(&mut self) -> Option<ViewId> {
        let identity = self.focused_drag_source.as_ref()?;
        let index = self.drag_source_identity_index.index_of(
            self.drag_source_bounds.len(),
            |index| self.drag_source_bounds[index].identity.clone(),
            identity,
        )?;
        self.drag_source_bounds.get(index).map(|source| source.id)
    }
}
