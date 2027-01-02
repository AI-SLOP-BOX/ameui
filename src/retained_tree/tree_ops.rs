use super::*;

impl Default for RetainedTree {
    fn default() -> Self {
        Self {
            arena: RetainedArena::new(),
            root: None,
            by_view_id: HashMap::new(),
            current_epoch: 0,
            last_swept_ids: Vec::new(),
        }
    }
}

impl RetainedTree {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.arena.len()
    }

    pub fn is_empty(&self) -> bool {
        self.arena.is_empty()
    }

    pub fn root(&self) -> Option<RetainedNodeId> {
        self.root
    }

    pub fn get(&self, id: RetainedNodeId) -> Option<&RetainedNode> {
        self.arena.get(id)
    }

    pub fn get_mut(&mut self, id: RetainedNodeId) -> Option<&mut RetainedNode> {
        self.arena.get_mut(id)
    }

    pub fn node_for_view(&self, view_id: ViewId) -> Option<RetainedNodeId> {
        self.by_view_id.get(&view_id).copied()
    }

    /// Drains the `RetainedNodeId`s swept (removed or entering `NodeLifecycle::Exiting`)
    /// during the most recent reconciliation so callers can unsubscribe them from `BindingArena`.
    pub fn take_last_swept_ids(&mut self) -> Vec<RetainedNodeId> {
        std::mem::take(&mut self.last_swept_ids)
    }

    pub fn clear_dirty_recursive(&mut self, id: RetainedNodeId) {
        let children = if let Some(node) = self.arena.get_mut(id) {
            node.dirty.clear_all();
            node.children.clone()
        } else {
            return;
        };
        for child in children {
            self.clear_dirty_recursive(child);
        }
    }

    /// Reconciles an incoming `ViewNode` descriptor tree against the persistent
    /// `RetainedArena` in three phases:
    /// 1. Top-down `LocalIdentity` traverse & reconcile (`seen_epoch` stamp)
    /// 2. Mark & Sweep unmount (respecting `exiting_until` grace periods)
    /// 3. Bottom-up dirty bubbling (stopping at relayout / repaint boundaries)
    pub fn reconcile(&mut self, root_view: &ViewNode, now: Instant) -> ReconcileStats {
        self.current_epoch = self.current_epoch.wrapping_add(1).max(1);
        let epoch = self.current_epoch;
        self.by_view_id.clear();
        self.last_swept_ids.clear();

        let mut stats = ReconcileStats::default();
        let mut dirty_leaves: Vec<(RetainedNodeId, bool, bool)> = Vec::new();

        let root_local_id = LocalIdentity {
            widget_tag: view_kind_tag(&root_view.kind),
            segment: root_view.identity.segments.last().cloned(),
            occurrence: 0,
        };
        let root_id = self.reconcile_subtree(
            root_view,
            None,
            root_local_id,
            epoch,
            &mut stats,
            &mut dirty_leaves,
        );
        self.root = Some(root_id);

        // Phase 2: Sweep nodes not seen in this epoch unless still in exit grace.
        let mut to_remove = Vec::new();
        for (id, node) in self.arena.iter_mut() {
            if node.seen_epoch == epoch {
                continue;
            }
            if let NodeLifecycle::Exiting(ref snapshot) = node.lifecycle {
                if now < snapshot.until {
                    stats.exit_retained += 1;
                    continue;
                }
            } else if let Some(until) = node.exiting_until {
                if now < until {
                    stats.exit_retained += 1;
                    continue;
                }
            } else if let Some(grace) = node.exit_grace
                && !grace.is_zero()
            {
                let until = now + grace;
                node.exiting_until = Some(until);
                node.lifecycle = NodeLifecycle::Exiting(Box::new(FrozenSnapshot {
                    cached_scene: node.cached_scene.clone(),
                    bounds: node.last_bounds,
                    started: now,
                    until,
                }));
                self.last_swept_ids.push(id);
                stats.exit_retained += 1;
                continue;
            }
            to_remove.push(id);
        }
        for id in to_remove {
            if let Some(removed) = self.arena.remove(id) {
                self.last_swept_ids.push(id);
                stats.unmounted += 1;
                if let Some(parent_id) = removed.parent
                    && let Some(parent) = self.arena.get_mut(parent_id)
                {
                    parent.children.retain(|&c| c != id);
                    if parent.child_lookup.get(&removed.local_id) == Some(&id) {
                        parent.child_lookup.remove(&removed.local_id);
                    }
                    parent
                        .dirty
                        .insert(DirtyFlags::NEEDS_LAYOUT | DirtyFlags::NEEDS_PAINT);
                    dirty_leaves.push((parent_id, true, true));
                }
            }
        }

        // Phase 3: Bottom-up dirty bubbling, stopping at relayout / repaint boundaries.
        let mut seen_layout_roots = HashSet::new();
        let mut seen_repaint_boundaries = HashSet::new();
        for (start_id, needs_layout, needs_paint) in dirty_leaves {
            if needs_layout {
                self.bubble_layout(start_id, &mut seen_layout_roots);
            }
            if needs_paint {
                self.bubble_paint(start_id, &mut seen_repaint_boundaries);
            }
        }
        stats.relayout_roots = seen_layout_roots.len();
        stats.repaint_boundaries_invalidated = seen_repaint_boundaries.len();
        stats
    }

    fn reconcile_subtree(
        &mut self,
        view: &ViewNode,
        parent: Option<RetainedNodeId>,
        local_id: LocalIdentity,
        epoch: u64,
        stats: &mut ReconcileStats,
        dirty_leaves: &mut Vec<(RetainedNodeId, bool, bool)>,
    ) -> RetainedNodeId {
        let relayout_boundary = is_relayout_boundary(&view.kind);
        let repaint_boundary = is_repaint_boundary(&view.kind, &view.identity);
        let exit_grace = has_exit_retention(&view.kind);

        let existing_id = match parent {
            Some(pid) => self
                .arena
                .get(pid)
                .and_then(|p| p.child_lookup.get(&local_id).copied()),
            None => self
                .root
                .filter(|&rid| self.arena.get(rid).is_some_and(|r| r.local_id == local_id)),
        };

        let (node_id, mut props_changed) = if let Some(id) = existing_id {
            stats.reused += 1;
            let node = self.arena.get_mut(id).expect("existing node in arena");
            let changed = node.props_kind != view.kind
                || node.props_modifiers != view.modifiers
                || node.props_accessibility != view.accessibility;
            node.parent = parent;
            node.view_id = view.id;
            if node.identity != view.identity {
                node.identity = view.identity.clone();
            }
            node.seen_epoch = epoch;
            node.exiting_until = None;
            node.lifecycle = NodeLifecycle::Active;
            node.exit_grace = exit_grace;
            node.is_relayout_boundary = relayout_boundary;
            node.is_repaint_boundary = repaint_boundary;
            if changed {
                node.props_kind = view.kind.clone();
                node.props_modifiers = view.modifiers.clone();
                node.props_accessibility = view.accessibility.clone();
                node.dirty.insert(DirtyFlags::all_dirty());
                node.cached_scene = None;
                node.cached_boundary_meta = None;
                node.cached_text_layout = None;
                stats.updated_props += 1;
            }
            (id, changed)
        } else {
            let id = self.arena.insert(RetainedNode {
                id: RetainedNodeId {
                    index: 0,
                    generation: 0,
                },
                parent,
                view_id: view.id,
                identity: view.identity.clone(),
                local_id: local_id.clone(),
                children: Vec::with_capacity(view.children.len()),
                child_lookup: HashMap::with_capacity(view.children.len()),
                props_kind: view.kind.clone(),
                props_modifiers: view.modifiers.clone(),
                props_accessibility: view.accessibility.clone(),
                seen_epoch: epoch,
                exit_grace,
                exiting_until: None,
                is_relayout_boundary: relayout_boundary,
                is_repaint_boundary: repaint_boundary,
                dirty: DirtyFlags::all_dirty(),
                cached_scene: None,
                cached_boundary_meta: None,
                cached_text_layout: None,
                last_bounds: [0.0; 4],
                visual_transform: vello::kurbo::Affine::IDENTITY,
                lifecycle: NodeLifecycle::Active,
            });
            if let Some(node) = self.arena.get_mut(id) {
                node.id = id;
            }
            stats.mounted += 1;
            (id, true)
        };

        self.by_view_id.insert(view.id, node_id);

        let mut seen_counts: HashMap<(u16, Option<NodePathSegment>), u32> =
            HashMap::with_capacity(view.children.len());
        let mut new_children = Vec::with_capacity(view.children.len());
        let mut new_lookup = HashMap::with_capacity(view.children.len());

        for child in &view.children {
            let tag = view_kind_tag(&child.kind);
            let seg = child.identity.segments.last().cloned();
            let occ = seen_counts
                .entry((tag, seg.clone()))
                .and_modify(|c| *c += 1)
                .or_insert(0);
            let child_local = LocalIdentity {
                widget_tag: tag,
                segment: seg,
                occurrence: *occ,
            };
            let child_id = self.reconcile_subtree(
                child,
                Some(node_id),
                child_local.clone(),
                epoch,
                stats,
                dirty_leaves,
            );
            new_children.push(child_id);
            new_lookup.insert(child_local, child_id);
        }

        if let Some(node) = self.arena.get_mut(node_id) {
            if node.children != new_children {
                node.children = new_children;
                node.dirty.insert(DirtyFlags::all_dirty());
                node.cached_scene = None;
                node.cached_boundary_meta = None;
                props_changed = true;
            }
            node.child_lookup = new_lookup;
        }

        if props_changed {
            dirty_leaves.push((node_id, true, true));
        }

        node_id
    }

    fn bubble_layout(
        &mut self,
        start_id: RetainedNodeId,
        relayout_roots: &mut HashSet<RetainedNodeId>,
    ) {
        let mut cursor = Some(start_id);
        while let Some(id) = cursor {
            let Some(node) = self.arena.get_mut(id) else {
                break;
            };
            if id != start_id {
                node.dirty.insert(DirtyFlags::CHILD_NEEDS_LAYOUT);
            }
            if node.is_relayout_boundary || node.parent.is_none() {
                relayout_roots.insert(id);
                break;
            }
            cursor = node.parent;
        }
    }

    fn bubble_paint(
        &mut self,
        start_id: RetainedNodeId,
        repaint_boundaries: &mut HashSet<RetainedNodeId>,
    ) {
        let mut cursor = Some(start_id);
        while let Some(id) = cursor {
            let Some(node) = self.arena.get_mut(id) else {
                break;
            };
            if id != start_id {
                node.dirty.insert(DirtyFlags::CHILD_NEEDS_PAINT);
            }
            if node.is_repaint_boundary {
                node.cached_scene = None;
                node.cached_boundary_meta = None;
                repaint_boundaries.insert(id);
            }
            cursor = node.parent;
        }
    }

    /// Stores a recorded `vello::Scene` on a repaint boundary and clears its paint dirty flags.
    pub fn store_boundary_scene(&mut self, id: RetainedNodeId, scene: vello::Scene) -> bool {
        let Some(node) = self.arena.get_mut(id) else {
            return false;
        };
        if !node.is_repaint_boundary {
            return false;
        }
        node.cached_scene = Some(scene);
        node.cached_boundary_meta = None;
        node.dirty.clear(DirtyFlags::NEEDS_PAINT);
        node.dirty.clear(DirtyFlags::CHILD_NEEDS_PAINT);
        true
    }

    /// Stores a recorded `vello::Scene` along with its geometry/theme metadata.
    pub fn store_boundary_scene_with_meta(
        &mut self,
        id: RetainedNodeId,
        scene: vello::Scene,
        meta: BoundaryCacheMeta,
    ) -> bool {
        let Some(node) = self.arena.get_mut(id) else {
            return false;
        };
        if !node.is_repaint_boundary {
            return false;
        }
        node.cached_scene = Some(scene);
        node.cached_boundary_meta = Some(meta);
        node.dirty.clear(DirtyFlags::NEEDS_PAINT);
        node.dirty.clear(DirtyFlags::CHILD_NEEDS_PAINT);
        true
    }

    /// Returns a cached scene for a clean repaint boundary.
    pub fn clean_boundary_scene(&self, id: RetainedNodeId) -> Option<&vello::Scene> {
        let node = self.arena.get(id)?;
        if node.is_repaint_boundary
            && !node.dirty.contains(DirtyFlags::NEEDS_PAINT)
            && !node.dirty.contains(DirtyFlags::CHILD_NEEDS_PAINT)
        {
            node.cached_scene.as_ref()
        } else {
            None
        }
    }

    /// Returns a cached scene only when clean, metadata matches, and no live
    /// interaction metadata was emitted inside the boundary.
    pub fn clean_boundary_scene_matching(
        &self,
        id: RetainedNodeId,
        meta: &BoundaryCacheMeta,
    ) -> Option<&vello::Scene> {
        let node = self.arena.get(id)?;
        if node.is_repaint_boundary
            && !node.dirty.contains(DirtyFlags::NEEDS_PAINT)
            && !node.dirty.contains(DirtyFlags::CHILD_NEEDS_PAINT)
            && let Some(stored) = node.cached_boundary_meta.as_ref()
            && !stored.has_interaction_metadata
            && stored == meta
        {
            node.cached_scene.as_ref()
        } else {
            None
        }
    }

    /// Returns the cached Parley text layout stored directly on `id`, if any.
    pub fn cached_text_layout(&self, id: RetainedNodeId) -> Option<&CachedTextLayout> {
        self.arena.get(id)?.cached_text_layout.as_ref()
    }

    /// Stores a shaped Parley text layout directly on `id`.
    pub fn store_text_layout(&mut self, id: RetainedNodeId, cached: CachedTextLayout) -> bool {
        let Some(node) = self.arena.get_mut(id) else {
            return false;
        };
        node.cached_text_layout = Some(cached);
        true
    }

    /// Records the node's layout bounds (`[x, y, width, height]`) without re-running Taffy.
    pub fn set_node_bounds(&mut self, id: RetainedNodeId, bounds: [f32; 4]) -> bool {
        let Some(node) = self.arena.get_mut(id) else {
            return false;
        };
        node.last_bounds = bounds;
        true
    }

    /// Records a local visual `Affine` transform on `id` (e.g. from `Scale` / `PaintEffect`).
    pub fn set_node_visual_transform(
        &mut self,
        id: RetainedNodeId,
        transform: vello::kurbo::Affine,
    ) -> bool {
        let Some(node) = self.arena.get_mut(id) else {
            return false;
        };
        node.visual_transform = transform;
        true
    }

    /// Maps a world-space pointer coordinate into `id`'s local space using the
    /// cumulative `Affine` chain from the root down to `id`.
    pub fn world_to_local(
        &self,
        id: RetainedNodeId,
        world_x: f64,
        world_y: f64,
    ) -> Option<(f64, f64)> {
        if !world_x.is_finite() || !world_y.is_finite() {
            return None;
        }
        let mut chain = Vec::new();
        let mut cursor = Some(id);
        while let Some(curr) = cursor {
            let node = self.arena.get(curr)?;
            if node.is_exiting() {
                return None;
            }
            chain.push(node.visual_transform);
            cursor = node.parent;
        }
        let mut cumulative = vello::kurbo::Affine::IDENTITY;
        for transform in chain.into_iter().rev() {
            cumulative *= transform;
        }
        if cumulative == vello::kurbo::Affine::IDENTITY {
            return Some((world_x, world_y));
        }
        let det = cumulative.determinant();
        if !det.is_finite() || det.abs() <= 1e-12 {
            return None;
        }
        let local = cumulative.inverse() * vello::kurbo::Point::new(world_x, world_y);
        Some((local.x, local.y))
    }

    /// Hit-tests `world_x, world_y` across the retained tree in reverse paint
    /// order using cumulative inverse `Affine` transforms, skipping any nodes
    /// in `NodeLifecycle::Exiting`.
    pub fn hit_test_point(&self, world_x: f64, world_y: f64) -> Option<RetainedNodeId> {
        if !world_x.is_finite() || !world_y.is_finite() {
            return None;
        }
        let root_id = self.root?;
        self.hit_test_subtree(root_id, vello::kurbo::Affine::IDENTITY, world_x, world_y)
    }

    fn hit_test_subtree(
        &self,
        id: RetainedNodeId,
        parent_transform: vello::kurbo::Affine,
        world_x: f64,
        world_y: f64,
    ) -> Option<RetainedNodeId> {
        let node = self.arena.get(id)?;
        if node.is_exiting() {
            return None;
        }
        let cumulative = parent_transform * node.visual_transform;
        for &child_id in node.children.iter().rev() {
            if let Some(hit) = self.hit_test_subtree(child_id, cumulative, world_x, world_y) {
                return Some(hit);
            }
        }
        let [x, y, w, h] = node.last_bounds;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let (local_x, local_y) = if cumulative == vello::kurbo::Affine::IDENTITY {
            (world_x, world_y)
        } else {
            let det = cumulative.determinant();
            if !det.is_finite() || det.abs() <= 1e-12 {
                return None;
            }
            let pt = cumulative.inverse() * vello::kurbo::Point::new(world_x, world_y);
            (pt.x, pt.y)
        };
        if local_x >= f64::from(x)
            && local_y >= f64::from(y)
            && local_x < f64::from(x + w)
            && local_y < f64::from(y + h)
        {
            Some(id)
        } else {
            None
        }
    }

    /// Invalidates all node-embedded Parley text layouts (e.g. on font setup changes).
    pub fn invalidate_all_text_layouts(&mut self) {
        for (_, node) in self.arena.iter_mut() {
            node.cached_text_layout = None;
        }
    }

    /// Applies a leaf-only binding update directly to `id` without full tree
    /// reconciliation, clearing `cached_scene` (and `cached_text_layout` for
    /// text changes) and bubbling dirty flags up to relayout/repaint boundaries.
    pub fn apply_leaf_prop_dirty(
        &mut self,
        id: RetainedNodeId,
        target: LeafPropTarget,
    ) -> DirtyFlags {
        let Some(node) = self.arena.get_mut(id) else {
            return DirtyFlags::NONE;
        };
        node.cached_scene = None;
        node.cached_boundary_meta = None;
        let flags = match target {
            LeafPropTarget::TextContent => {
                node.cached_text_layout = None;
                DirtyFlags::NEEDS_LAYOUT | DirtyFlags::NEEDS_PAINT | DirtyFlags::NEEDS_A11Y
            }
            LeafPropTarget::SliderValue
            | LeafPropTarget::ProgressBarValue
            | LeafPropTarget::ButtonDisabled => DirtyFlags::NEEDS_PAINT | DirtyFlags::NEEDS_A11Y,
            LeafPropTarget::ButtonTone | LeafPropTarget::Opacity => DirtyFlags::NEEDS_PAINT,
        };
        node.dirty.insert(flags);
        let mut seen_layout = HashSet::new();
        let mut seen_paint = HashSet::new();
        if flags.contains(DirtyFlags::NEEDS_LAYOUT) {
            self.bubble_layout(id, &mut seen_layout);
        }
        if flags.contains(DirtyFlags::NEEDS_PAINT) {
            self.bubble_paint(id, &mut seen_paint);
        }
        if flags.contains(DirtyFlags::NEEDS_A11Y) {
            self.bubble_a11y(id);
        }
        flags
    }

    fn bubble_a11y(&mut self, start_id: RetainedNodeId) {
        let mut cursor = self.arena.get(start_id).and_then(|n| n.parent);
        while let Some(pid) = cursor {
            let Some(parent) = self.arena.get_mut(pid) else {
                break;
            };
            if parent.dirty.contains(DirtyFlags::CHILD_NEEDS_A11Y) {
                break;
            }
            parent.dirty.insert(DirtyFlags::CHILD_NEEDS_A11Y);
            cursor = parent.parent;
        }
    }

    /// Drains all nodes whose accessibility semantics/bounds changed (`NEEDS_A11Y`)
    /// so AccessKit `TreeUpdate` can apply incremental updates without walking clean subtrees.
    pub fn drain_dirty_a11y_nodes(&mut self) -> Vec<RetainedNodeId> {
        let mut out = Vec::new();
        for (id, node) in self.arena.iter_mut() {
            if node.dirty.contains(DirtyFlags::NEEDS_A11Y) {
                out.push(id);
            }
            node.dirty
                .clear(DirtyFlags::NEEDS_A11Y | DirtyFlags::CHILD_NEEDS_A11Y);
        }
        out
    }

    /// Invalidates all cached repaint boundary scenes (e.g. on global hover/scroll/theme changes).
    pub fn invalidate_all_repaint_boundaries(&mut self) {
        for (_, node) in self.arena.iter_mut() {
            if node.is_repaint_boundary {
                node.cached_scene = None;
                node.cached_boundary_meta = None;
                node.dirty.insert(DirtyFlags::NEEDS_PAINT);
            }
        }
    }
}
