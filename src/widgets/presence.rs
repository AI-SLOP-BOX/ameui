//! Exit/presence retention (REQ-357 phase 1).
//!
//! Opt-in retention of subtrees that vanished between consecutive frames,
//! allowing an exit transition to complete before unmounting them. The
//! persisted layout remains final; only the paint traversal receives a
//! fading overlay layer carrying the ghost, clipped to its last bounds.
//! Hit-testing and accessibility do not see the ghost. Re-appearing keys
//! before completion simply mount fresh on the next frame.

use std::collections::HashSet;

use super::*;

/// One retained subtree from the previous frame, keyed by its root path.
#[derive(Clone)]
pub(crate) struct PresenceRecord {
    pub(crate) subtree: ViewNode,
    pub(crate) bounds: [f32; 4],
    pub(crate) started: Instant,
    pub(crate) duration: std::time::Duration,
    pub(crate) easing: crate::view::Easing,
}

/// One re-entering subtree kept fading in from its ghost's appearance.
#[derive(Clone)]
pub(crate) struct ReentryRecord {
    pub(crate) start_alpha: f32,
    pub(crate) started: Instant,
    pub(crate) duration: std::time::Duration,
    pub(crate) easing: crate::view::Easing,
}

impl WidgetRenderer {
    /// Opt in to exit retention. Defaults to off; hosts call this to enable
    /// the exit/presence behavior.
    pub fn set_presence_enabled(&mut self, enabled: bool) {
        self.presence_enabled = enabled;
        if !enabled {
            self.presence_records.clear();
        }
    }

    pub fn presence_enabled(&self) -> bool {
        self.presence_enabled
    }

    /// Number of exit-presence ghosts currently retained by the renderer.
    /// Used by the headless harness and tests to assert retention without
    /// relying on paint-side effects.
    pub(crate) fn presence_record_count(&self) -> usize {
        self.presence_records.len()
    }

    fn collect_tree_paths(node: &ViewNode, into: &mut HashSet<crate::view::NodePath>) {
        into.insert(node.identity.clone());
        for child in &node.children {
            Self::collect_tree_paths(child, into);
        }
    }

    /// Children of a missing branch are covered by the branch root; only
    /// maximal missing subtrees are returned.
    fn exiled_root_subtrees<'tree>(
        previous: &'tree ViewNode,
        vanished: &HashSet<crate::view::NodePath>,
    ) -> Vec<&'tree ViewNode> {
        let mut out = Vec::new();
        fn visit<'tree>(
            node: &'tree ViewNode,
            vanished: &HashSet<crate::view::NodePath>,
            out: &mut Vec<&'tree ViewNode>,
        ) {
            if vanished.contains(&node.identity) {
                out.push(node);
                return;
            }
            for child in &node.children {
                visit(child, vanished, out);
            }
        }
        // Only container-like branches are meaningful to an exit transition;
        // leaves simply disappear, which is fine because subtree root
        // forking provides the rest.
        visit(previous, vanished, &mut out);
        out
    }

    /// Collect the root identities of every `AnimatedVisibility` subtree in
    /// `previous` (marker or ancestor-marker semantics: only outermost markers).
    fn collect_animated_visibility_roots<'tree>(
        previous: &'tree ViewNode,
        out: &mut Vec<&'tree ViewNode>,
    ) {
        if matches!(previous.kind, crate::view::ViewKind::AnimatedVisibility) {
            out.push(previous);
            return;
        }
        for child in &previous.children {
            Self::collect_animated_visibility_roots(child, out);
        }
    }

    /// Snapshot missing subtree roots from the previous frame into the
    /// presence list. Called before the end-of-frame clears. When the
    /// whole-app gate is off, only `AnimatedVisibility` subtrees that
    /// disappeared are ghosted — every path other than the marker branch
    /// still snaps out immediately.
    pub(crate) fn detect_presence_residues(&mut self, current: &ViewTree) {
        let Some(previous) = self.last_painted_tree.clone() else {
            if std::env::var_os("AME_PRESENCE_DEBUG").is_some() {
                eprintln!("presence-detect: no previous tree to compare against");
            }
            return;
        };
        if !self.presence_enabled {
            // Per-node presence (REQ-357 phase 3): retain ghosts only for
            // branches the app explicitly declared `AnimatedVisibility`.
            let current_paths = {
                let mut set = HashSet::new();
                Self::collect_tree_paths(&current.root, &mut set);
                set
            };
            let mut markers = Vec::new();
            Self::collect_animated_visibility_roots(&previous.root, &mut markers);
            if std::env::var_os("AME_PRESENCE_DEBUG").is_some() {
                eprintln!("presence-per-node: markers={}", markers.len());
            }
            if markers.is_empty() {
                return;
            }
            let vanished: HashSet<crate::view::NodePath> = markers
                .into_iter()
                .map(|node| &node.identity)
                .filter(|identity| !current_paths.contains(*identity))
                .cloned()
                .collect();
            if std::env::var_os("AME_PRESENCE_DEBUG").is_some() {
                eprintln!("presence-per-node: vanished={vanished:?}");
            }
            if vanished.is_empty() {
                return;
            }
            const PRESENCE_DURATION: std::time::Duration = std::time::Duration::from_millis(220);
            let now = self.animation_now();
            for root in Self::exiled_root_subtrees(&previous.root, &vanished) {
                let bounds = self
                    .previous_layout_bounds
                    .get(&root.identity)
                    .copied()
                    .unwrap_or([0.0, 0.0, 0.0, 0.0]);
                if std::env::var_os("AME_PRESENCE_DEBUG").is_some() {
                    eprintln!(
                        "presence-per-node: root={:?} bounds={bounds:?}",
                        root.identity
                    );
                }
                if bounds[2] <= 0.0 || bounds[3] <= 0.0 {
                    continue;
                }
                self.presence_records.push(PresenceRecord {
                    subtree: root.clone(),
                    bounds,
                    started: now,
                    duration: PRESENCE_DURATION,
                    easing: crate::view::Easing::EaseOutCubic,
                });
            }
            return;
        }
        if std::env::var_os("AME_PRESENCE_DEBUG").is_some() {
            eprintln!(
                "presence-detect: current nodes={} previous nodes={}",
                {
                    let mut current_paths = HashSet::new();
                    Self::collect_tree_paths(&current.root, &mut current_paths);
                    current_paths.len()
                },
                {
                    let mut previous_paths = HashSet::new();
                    Self::collect_tree_paths(&previous.root, &mut previous_paths);
                    previous_paths.len()
                }
            );
        }
        let current_paths = {
            let mut set = HashSet::new();
            Self::collect_tree_paths(&current.root, &mut set);
            set
        };
        let vanished: HashSet<crate::view::NodePath> = {
            let mut set = HashSet::new();
            Self::collect_tree_paths(&previous.root, &mut set);
            set.difference(&current_paths).cloned().collect()
        };
        if std::env::var_os("AME_PRESENCE_DEBUG").is_some() {
            eprintln!("presence-detect vanished={vanished:?}");
        }
        if vanished.is_empty() {
            return;
        }
        const PRESENCE_DURATION: std::time::Duration = std::time::Duration::from_millis(220);
        let now = self.animation_now();
        for root in Self::exiled_root_subtrees(&previous.root, &vanished) {
            // A vanished node at this path is always re-registered — it
            // may be replaced by a fresh ghost of a different kind sharing
            // the same parent slot (e.g. conditional branch switch).
            let bounds = self
                .previous_layout_bounds
                .get(&root.identity)
                .copied()
                .unwrap_or([0.0, 0.0, 0.0, 0.0]);
            if std::env::var_os("AME_PRESENCE_DEBUG").is_some() {
                eprintln!(
                    "presence-detect root={:?} bounds={bounds:?} has_key={}",
                    root.identity,
                    self.previous_layout_bounds.contains_key(&root.identity)
                );
            }
            if bounds[2] <= 0.0 || bounds[3] <= 0.0 {
                continue;
            }
            if std::env::var_os("AME_PRESENCE_DEBUG").is_some() {
                eprintln!(
                    "presence-detect insert root={:?} kind={:?}",
                    root.identity, root.kind
                );
            }
            self.presence_records.push(PresenceRecord {
                subtree: root.clone(),
                bounds,
                started: now,
                duration: PRESENCE_DURATION,
                easing: crate::view::Easing::EaseOutCubic,
            });
        }
    }

    /// Promote presence ghosts whose root path reappeared in the current
    /// tree into re-entry records. The re-mounted node paints through its
    /// own fade-in layer, so it starts from the ghost's current appearance
    /// instead of popping in fully opaque (REQ-357 phase 2).
    ///
    /// Called between residue detection and paint. A re-entered node's own
    /// opacity/state is left untouched; the fade is a separate paint-time
    /// layer keyed by the same path.
    pub(crate) fn reconcile_reentry_records(&mut self, current: &ViewTree) {
        if self.presence_records.is_empty() {
            return;
        }
        let now = self.animation_now();
        let current_paths = {
            let mut set = HashSet::new();
            Self::collect_tree_paths(&current.root, &mut set);
            set
        };
        let mut promoted: Vec<PresenceRecord> = Vec::new();
        let mut retained: Vec<PresenceRecord> = Vec::with_capacity(self.presence_records.len());
        for record in std::mem::take(&mut self.presence_records) {
            if current_paths.contains(&record.subtree.identity) {
                promoted.push(record);
            } else {
                retained.push(record);
            }
        }
        self.presence_records = retained;
        for record in promoted {
            let progress = (now.saturating_duration_since(record.started).as_secs_f32()
                / record.duration.as_secs_f32())
            .clamp(0.0, 1.0);
            let exit_alpha = (1.0 - record.easing.sample_progress(progress)).clamp(0.0, 1.0);
            if exit_alpha >= 1.0 {
                // Fully opaque ghost re-entering: nothing to carry.
                continue;
            }
            // RE-entry records decay back to full opacity over the same
            // duration window, preserving the easing's mirror shape so the
            // two transitions meet at the midpoint smoothly.
            self.reentry_records.insert(
                record.subtree.identity.clone(),
                ReentryRecord {
                    start_alpha: exit_alpha,
                    started: now,
                    duration: std::time::Duration::from_millis(220),
                    easing: crate::view::Easing::EaseOutCubic,
                },
            );
        }
    }

    /// Drop aged-out records and report whether any ghost is currently on a
    /// frame-by-frame schedule (for `has_active_animations`).
    pub(crate) fn prune_presence_records(&mut self) {
        let now = self.animation_now();
        self.presence_records
            .retain(|record| now.saturating_duration_since(record.started) < record.duration);
    }

    pub(crate) fn presence_records_active(&self) -> bool {
        !self.presence_records.is_empty()
    }

    /// Paint every retained presence record as a fading overlay layer bounded
    /// by the stored absolute bounds. Returns whether anything was drawn.
    pub(crate) fn paint_presence_residues(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        states: &mut ViewStateStore,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> bool {
        if self.presence_records.is_empty() {
            return false;
        }
        let now = self.animation_now();
        // The ghost must not leak into interaction metadata.
        let saved_interaction = self.preserve_interaction_metadata;
        self.preserve_interaction_metadata = true;
        let saved_focus_order = std::mem::take(&mut self.focus_order);
        let saved_hover_actions = std::mem::take(&mut self.hover_action_bounds);
        let saved_button_bounds = std::mem::take(&mut self.button_bounds);
        let exiled: Vec<PresenceRecord> = std::mem::take(&mut self.presence_records);
        let mut painted_any = false;
        let mut records_collected: Vec<PresenceRecord> = Vec::new();
        for record in exiled.into_iter() {
            let progress = (now.saturating_duration_since(record.started).as_secs_f32()
                / record.duration.as_secs_f32())
            .clamp(0.0, 1.0);
            let alpha = (1.0 - record.easing.sample_progress(progress)).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            painted_any = true;
            // Build a shadow layout for the retained subtree keyed by its
            // stored bounds, paint it into a dedicated scene, then compose it
            // with the main frame.
            let saved_layout_nodes = std::mem::take(&mut self.layout_nodes);
            let saved_layout_tree = std::mem::take(&mut self.layout_tree);
            // Retained node caches point at Taffy node ids owned by the main
            // layout object — clearing is essential for the shadow tree to
            // start from an empty namespace with no stale key references.
            let saved_retained = std::mem::take(&mut self.retained_layout_nodes);
            let saved_virtual = std::mem::take(&mut self.virtual_content_nodes);
            self.virtual_leading_nodes.clear();
            self.virtual_trailing_nodes.clear();
            let mut shadow_layout = LayoutTree::new();
            let shadow_root = match self.create_layout_node(&mut shadow_layout, &record.subtree) {
                Ok(root) => root,
                Err(error) => {
                    eprintln!("presence subtree layout failed: {error}");
                    self.layout_nodes = saved_layout_nodes;
                    self.layout_tree = saved_layout_tree;
                    continue;
                }
            };
            if let Err(error) =
                shadow_layout.compute(shadow_root, record.bounds[2], record.bounds[3])
            {
                eprintln!("presence compute failed: {error}");
                self.layout_nodes = saved_layout_nodes;
                self.layout_tree = saved_layout_tree;
                self.retained_layout_nodes = saved_retained;
                self.virtual_content_nodes = saved_virtual;
                continue;
            }
            let origin = shadow_layout
                .layout(shadow_root)
                .map(|box_| (box_.location.x, box_.location.y))
                .unwrap_or((0.0, 0.0));
            let mut exiled_scene = Scene::new();
            self.layout_tree = shadow_layout;
            let paint_layout = std::mem::take(&mut self.layout_tree);
            let paint_result = self.paint_node(
                &mut exiled_scene,
                &paint_layout,
                &record.subtree,
                states,
                theme,
                assets,
                state_context,
                record.bounds[0] - origin.0,
                record.bounds[1] - origin.1,
                canvas,
            );
            self.layout_tree = paint_layout;
            if let Err(error) = paint_result {
                eprintln!("presence subtree paint failed: {error}");
            }
            self.layout_nodes = saved_layout_nodes;
            self.layout_tree = saved_layout_tree;
            self.retained_layout_nodes = saved_retained;
            self.virtual_content_nodes = saved_virtual;
            self.layout_tree_valid = true;
            let clip_rect = Rect::new(
                f64::from(record.bounds[0]),
                f64::from(record.bounds[1]),
                f64::from(record.bounds[0] + record.bounds[2]),
                f64::from(record.bounds[1] + record.bounds[3]),
            );
            scene.push_layer(
                Fill::NonZero,
                vello::peniko::BlendMode::default(),
                alpha,
                Affine::IDENTITY,
                &clip_rect,
            );
            scene.append(&exiled_scene, Some(Affine::IDENTITY));
            scene.pop_layer();
            records_collected.push(record);
        }
        self.presence_records = records_collected;
        self.preserve_interaction_metadata = saved_interaction;
        self.focus_order = saved_focus_order;
        self.hover_action_bounds = saved_hover_actions;
        self.button_bounds = saved_button_bounds;
        painted_any
    }

    /// Paint-time alpha for a re-entered node, advancing the record. Returns
    /// `None` once the fade completes (or if this identity was never
    /// re-entered) — the caller paints fully opaque.
    pub(crate) fn reentry_alpha(&mut self, identity: &crate::view::NodePath) -> Option<f32> {
        if std::env::var_os("AME_REENTRY_DEBUG").is_some() {
            eprintln!(
                "reentry_alpha called for {:?}; records={}; now={}",
                identity,
                self.reentry_records.len(),
                self.animation_time_override
                    .map(|t| format!("{:?}", t))
                    .unwrap_or("wall".to_owned())
            );
        }
        let now = self.animation_now();
        let record = self.reentry_records.get_mut(identity)?;
        let elapsed = now.saturating_duration_since(record.started);
        if std::env::var_os("AME_REENTRY_DEBUG").is_some() {
            eprintln!(
                "  elapsed={}ms duration={}ms",
                elapsed.as_millis(),
                record.duration.as_millis()
            );
        }
        let progress = if record.duration.is_zero() {
            1.0
        } else {
            (elapsed.as_secs_f32() / record.duration.as_secs_f32()).clamp(0.0, 1.0)
        };
        let eased = record.easing.sample_progress(progress);
        let alpha = record.start_alpha + (1.0 - record.start_alpha) * eased;
        if progress >= 1.0 || alpha >= 1.0 {
            self.reentry_records.remove(identity);
            return None;
        }
        Some(alpha)
    }

    /// Whether any re-entry fade is in progress (hosts keep frames scheduled).
    pub(crate) fn reentry_records_active(&self) -> bool {
        !self.reentry_records.is_empty()
    }
}
