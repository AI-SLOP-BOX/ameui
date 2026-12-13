//! Retained widget node arena, 4-pass frame pipeline guard, and two-layer
//! state bindings (`StatePath` + `BindingHandle`) for `#241` and `#242`.
//!
//! Keeps Ame UI's serializable `ViewTree` / `ViewNode` as a lightweight
//! descriptor while retaining persistent node identity, dirty flags,
//! exit-retention grace windows, and per-boundary `vello::Scene` caches in a
//! generational `RetainedArena`.

#![forbid(unsafe_code)]

use crate::view::{NodePath, NodePathSegment, ViewId, ViewKind, ViewNode};
use crate::wasm_time::Instant;
use std::time::Duration;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

// ---------------------------------------------------------------------------
// Generational Arena / RetainedNodeId
// ---------------------------------------------------------------------------

/// Generational handle to a persistent node in [`RetainedArena`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RetainedNodeId {
    pub index: u32,
    pub generation: u32,
}

#[derive(Debug)]
struct ArenaSlot<T> {
    generation: u32,
    value: Option<T>,
}

/// Generational slot-map arena (`#![forbid(unsafe_code)]`) for retained nodes.
#[derive(Debug, Default)]
pub struct RetainedArena<T> {
    slots: Vec<ArenaSlot<T>>,
    free: Vec<u32>,
    len: usize,
}

impl<T> RetainedArena<T> {
    pub fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            len: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn insert(&mut self, value: T) -> RetainedNodeId {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            debug_assert!(slot.value.is_none());
            slot.value = Some(value);
            self.len += 1;
            RetainedNodeId {
                index,
                generation: slot.generation,
            }
        } else {
            let index = self.slots.len() as u32;
            self.slots.push(ArenaSlot {
                generation: 1,
                value: Some(value),
            });
            self.len += 1;
            RetainedNodeId {
                index,
                generation: 1,
            }
        }
    }

    pub fn contains(&self, id: RetainedNodeId) -> bool {
        self.slots
            .get(id.index as usize)
            .is_some_and(|slot| slot.generation == id.generation && slot.value.is_some())
    }

    pub fn get(&self, id: RetainedNodeId) -> Option<&T> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.generation == id.generation {
            slot.value.as_ref()
        } else {
            None
        }
    }

    pub fn get_mut(&mut self, id: RetainedNodeId) -> Option<&mut T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation == id.generation {
            slot.value.as_mut()
        } else {
            None
        }
    }

    pub fn remove(&mut self, id: RetainedNodeId) -> Option<T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        let value = slot.value.take()?;
        slot.generation = slot.generation.wrapping_add(1).max(1);
        self.free.push(id.index);
        self.len -= 1;
        Some(value)
    }

    pub fn iter(&self) -> impl Iterator<Item = (RetainedNodeId, &T)> {
        self.slots.iter().enumerate().filter_map(|(i, slot)| {
            slot.value.as_ref().map(|v| {
                (
                    RetainedNodeId {
                        index: i as u32,
                        generation: slot.generation,
                    },
                    v,
                )
            })
        })
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (RetainedNodeId, &mut T)> {
        self.slots.iter_mut().enumerate().filter_map(|(i, slot)| {
            let generation = slot.generation;
            slot.value.as_mut().map(move |v| {
                (
                    RetainedNodeId {
                        index: i as u32,
                        generation,
                    },
                    v,
                )
            })
        })
    }
}

// ---------------------------------------------------------------------------
// 4-Pass Frame Pipeline Guard
// ---------------------------------------------------------------------------

/// Strict unidirectional frame pass phases (Event -> Update/Lifecycle -> Layout -> Paint).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum FramePass {
    #[default]
    Idle,
    Event,
    UpdateLifecycle,
    Layout,
    Paint,
}

/// Guards frame-pass invariants so structural tree mutations only happen in
/// [`FramePass::UpdateLifecycle`], layout only in [`FramePass::Layout`], and
/// scene recording only in [`FramePass::Paint`].
#[derive(Debug, Default)]
pub struct FramePipelineGuard {
    pass: FramePass,
}

impl FramePipelineGuard {
    pub fn new() -> Self {
        Self {
            pass: FramePass::Idle,
        }
    }

    pub fn current_pass(&self) -> FramePass {
        self.pass
    }

    pub fn begin_event(&mut self) -> Result<(), &'static str> {
        if self.pass != FramePass::Idle {
            return Err("Event pass must start from Idle");
        }
        self.pass = FramePass::Event;
        Ok(())
    }

    pub fn begin_update_lifecycle(&mut self) -> Result<(), &'static str> {
        if !matches!(self.pass, FramePass::Idle | FramePass::Event) {
            return Err("UpdateLifecycle pass must follow Idle or Event");
        }
        self.pass = FramePass::UpdateLifecycle;
        Ok(())
    }

    pub fn begin_layout(&mut self) -> Result<(), &'static str> {
        if self.pass != FramePass::UpdateLifecycle {
            return Err("Layout pass must follow UpdateLifecycle");
        }
        self.pass = FramePass::Layout;
        Ok(())
    }

    pub fn begin_paint(&mut self) -> Result<(), &'static str> {
        if !matches!(self.pass, FramePass::UpdateLifecycle | FramePass::Layout) {
            return Err("Paint pass must follow UpdateLifecycle or Layout");
        }
        self.pass = FramePass::Paint;
        Ok(())
    }

    pub fn finish_frame(&mut self) {
        self.pass = FramePass::Idle;
    }

    pub fn assert_can_mutate_structure(&self) -> Result<(), &'static str> {
        if self.pass == FramePass::UpdateLifecycle || self.pass == FramePass::Idle {
            Ok(())
        } else {
            Err("tree structure cannot be mutated during Event, Layout, or Paint pass")
        }
    }
}

// ---------------------------------------------------------------------------
// DirtyFlags & LocalIdentity
// ---------------------------------------------------------------------------

/// Bitflags tracking per-node and subtree invalidation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DirtyFlags(u8);

impl std::ops::BitOr for DirtyFlags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl DirtyFlags {
    pub const NONE: Self = Self(0);
    pub const NEEDS_LAYOUT: Self = Self(1 << 0);
    pub const NEEDS_PAINT: Self = Self(1 << 1);
    pub const CHILD_NEEDS_LAYOUT: Self = Self(1 << 2);
    pub const CHILD_NEEDS_PAINT: Self = Self(1 << 3);
    pub const NEEDS_A11Y: Self = Self(1 << 4);
    pub const CHILD_NEEDS_A11Y: Self = Self(1 << 5);

    pub fn all_dirty() -> Self {
        Self(Self::NEEDS_LAYOUT.0 | Self::NEEDS_PAINT.0 | Self::NEEDS_A11Y.0)
    }

    pub fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub fn clear(&mut self, other: Self) {
        self.0 &= !other.0;
    }

    pub fn clear_all(&mut self) {
        self.0 = 0;
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Top-down local identity within a parent node (no full-path string allocation).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LocalIdentity {
    pub widget_tag: u16,
    pub segment: Option<NodePathSegment>,
    pub occurrence: u32,
}

fn view_kind_tag(kind: &ViewKind) -> u16 {
    let discriminant = std::mem::discriminant(kind);
    let mut hasher = DefaultHasher::new();
    discriminant.hash(&mut hasher);
    (hasher.finish() & 0xFFFF) as u16
}

fn view_kind_fingerprint(node: &ViewNode) -> u64 {
    let mut hasher = DefaultHasher::new();
    std::mem::discriminant(&node.kind).hash(&mut hasher);
    if let Ok(bytes) = serde_json::to_vec(&node.kind) {
        bytes.hash(&mut hasher);
    }
    node.accessibility.is_some().hash(&mut hasher);
    hasher.finish()
}

fn is_relayout_boundary(kind: &ViewKind) -> bool {
    matches!(
        kind,
        ViewKind::ScrollView { .. }
            | ViewKind::HorizontalScrollView { .. }
            | ViewKind::VirtualList { .. }
            | ViewKind::HorizontalVirtualList { .. }
            | ViewKind::Frame {
                width: Some(_),
                height: Some(_),
                ..
            }
    )
}

fn is_repaint_boundary(kind: &ViewKind, identity: &NodePath) -> bool {
    matches!(
        kind,
        ViewKind::ScrollView { .. }
            | ViewKind::HorizontalScrollView { .. }
            | ViewKind::VirtualList { .. }
            | ViewKind::HorizontalVirtualList { .. }
            | ViewKind::Card
            | ViewKind::CardStyled { .. }
            | ViewKind::PaintEffect { .. }
    ) || matches!(identity.segments.last(), Some(NodePathSegment::Key(_)))
}

/// Geometry and styling snapshot required to safely replay a boundary's `vello::Scene`.
#[derive(Debug, Clone, PartialEq)]
pub struct BoundaryCacheMeta {
    pub parent_origin: (u32, u32),
    pub layout_location: (u32, u32),
    pub size: (u32, u32),
    pub scale_bits: u32,
    pub theme: crate::theme::Theme,
    pub has_interaction_metadata: bool,
}

fn has_exit_retention(kind: &ViewKind) -> Option<Duration> {
    match kind {
        ViewKind::AnimatedVisibility => Some(Duration::from_millis(220)),
        _ => None,
    }
}

/// Cached Parley text layout embedded directly inside a [`RetainedNode`].
#[derive(Clone)]
pub struct CachedTextLayout {
    pub content_hash: u64,
    pub available_width_bits: u32,
    pub scaled_size_bits: u32,
    pub wrap_tag: u8,
    pub max_lines: Option<usize>,
    pub layout: parley::Layout<[u8; 4]>,
}

/// Frozen visual snapshot captured when an exit-retained node enters its grace window.
#[derive(Clone)]
pub struct FrozenSnapshot {
    pub cached_scene: Option<vello::Scene>,
    pub bounds: [f32; 4],
    pub started: Instant,
    pub until: Instant,
}

/// Lifecycle state of a [`RetainedNode`] across reconciliation epochs.
#[derive(Clone, Default)]
pub enum NodeLifecycle {
    #[default]
    Active,
    Exiting(Box<FrozenSnapshot>),
}

// ---------------------------------------------------------------------------
// RetainedNode & RetainedTree (Reconciliation + Mark & Sweep + Bubbling)
// ---------------------------------------------------------------------------

/// Persistent retained widget node backed by [`RetainedArena`].
pub struct RetainedNode {
    pub id: RetainedNodeId,
    pub parent: Option<RetainedNodeId>,
    pub view_id: ViewId,
    pub identity: NodePath,
    pub local_id: LocalIdentity,
    pub children: Vec<RetainedNodeId>,
    child_lookup: HashMap<LocalIdentity, RetainedNodeId>,
    pub props_fingerprint: u64,
    pub seen_epoch: u64,
    pub exit_grace: Option<Duration>,
    pub exiting_until: Option<Instant>,
    pub is_relayout_boundary: bool,
    pub is_repaint_boundary: bool,
    pub dirty: DirtyFlags,
    pub cached_scene: Option<vello::Scene>,
    pub cached_boundary_meta: Option<BoundaryCacheMeta>,
    pub cached_text_layout: Option<CachedTextLayout>,
    pub last_bounds: [f32; 4],
    pub visual_transform: vello::kurbo::Affine,
    pub lifecycle: NodeLifecycle,
}

impl RetainedNode {
    pub fn is_exiting(&self) -> bool {
        matches!(self.lifecycle, NodeLifecycle::Exiting(_))
    }
}

/// Summary of one [`RetainedTree::reconcile`] pass.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ReconcileStats {
    pub mounted: usize,
    pub reused: usize,
    pub updated_props: usize,
    pub unmounted: usize,
    pub exit_retained: usize,
    pub relayout_roots: usize,
    pub repaint_boundaries_invalidated: usize,
}

/// Persistent retained node tree reconciled top-down from `ViewNode` descriptors.
pub struct RetainedTree {
    arena: RetainedArena<RetainedNode>,
    root: Option<RetainedNodeId>,
    by_view_id: HashMap<ViewId, RetainedNodeId>,
    current_epoch: u64,
    last_swept_ids: Vec<RetainedNodeId>,
}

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
                    parent.child_lookup.remove(&removed.local_id);
                    parent.dirty.insert(DirtyFlags::NEEDS_LAYOUT | DirtyFlags::NEEDS_PAINT);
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
        let fingerprint = view_kind_fingerprint(view);
        let relayout_boundary = is_relayout_boundary(&view.kind);
        let repaint_boundary = is_repaint_boundary(&view.kind, &view.identity);
        let exit_grace = has_exit_retention(&view.kind);

        let existing_id = match parent {
            Some(pid) => self
                .arena
                .get(pid)
                .and_then(|p| p.child_lookup.get(&local_id).copied()),
            None => self.root.filter(|&rid| {
                self.arena
                    .get(rid)
                    .is_some_and(|r| r.local_id == local_id)
            }),
        };

        let (node_id, mut props_changed) = if let Some(id) = existing_id {
            stats.reused += 1;
            let node = self.arena.get_mut(id).expect("existing node in arena");
            let changed = node.props_fingerprint != fingerprint;
            node.parent = parent;
            node.view_id = view.id;
            node.identity = view.identity.clone();
            node.seen_epoch = epoch;
            node.exiting_until = None;
            node.lifecycle = NodeLifecycle::Active;
            node.exit_grace = exit_grace;
            node.is_relayout_boundary = relayout_boundary;
            node.is_repaint_boundary = repaint_boundary;
            if changed {
                node.props_fingerprint = fingerprint;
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
                props_fingerprint: fingerprint,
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

    fn bubble_layout(&mut self, start_id: RetainedNodeId, relayout_roots: &mut HashSet<RetainedNodeId>) {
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
        self.hit_test_subtree(
            root_id,
            vello::kurbo::Affine::IDENTITY,
            world_x,
            world_y,
        )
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

// ---------------------------------------------------------------------------
// Two-Layer Binding: StatePath (Serializable) + BindingHandle (O(1) Runtime)
// ---------------------------------------------------------------------------

/// Serializable structural path segment for `.ame` DSL and JSON Lines bindings.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum StatePathSegment {
    Field(String),
    KeyedId(String),
    Index(usize),
}

/// Serializable state binding path across the `.ame` / JSON Lines boundary.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct StatePath {
    pub segments: Vec<StatePathSegment>,
}

impl StatePath {
    pub fn new(segments: Vec<StatePathSegment>) -> Self {
        Self { segments }
    }

    pub fn from_dotted(raw: &str) -> Self {
        let segments = raw
            .split('.')
            .filter(|s| !s.is_empty())
            .map(|seg| {
                if let Some(id) = seg.strip_prefix("id:") {
                    StatePathSegment::KeyedId(id.to_owned())
                } else if let Ok(idx) = seg.parse::<usize>() {
                    StatePathSegment::Index(idx)
                } else {
                    StatePathSegment::Field(seg.to_owned())
                }
            })
            .collect();
        Self { segments }
    }
}

/// Lightweight copyable runtime handle resolved once from a [`StatePath`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BindingHandle {
    pub slot: u32,
    pub generation: u32,
}

impl BindingHandle {
    /// Generation reserved for AOT-allocated static slots (`0..static_count`).
    pub const STATIC_GENERATION: u32 = 0;

    /// Creates a compile-time handle for an AOT-allocated static slot.
    pub const fn static_slot(slot: u32) -> Self {
        Self {
            slot,
            generation: Self::STATIC_GENERATION,
        }
    }

    /// Returns whether this handle refers to an AOT-allocated static slot.
    pub const fn is_static(self) -> bool {
        self.generation == Self::STATIC_GENERATION
    }
}

/// Leaf widget property targeted by a direct fast-path binding update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LeafPropTarget {
    TextContent,
    SliderValue,
    ProgressBarValue,
    ButtonDisabled,
    ButtonTone,
    Opacity,
}

#[derive(Debug)]
struct BindingEntry<T> {
    generation: u32,
    path: StatePath,
    value: Option<T>,
    subscribers: HashSet<RetainedNodeId>,
    leaf_subscriptions: HashMap<RetainedNodeId, LeafPropTarget>,
    has_structural_subscribers: bool,
    dirty: bool,
}

/// Maximum reactive propagation hops permitted in a single frame before
/// halting to prevent circular binding updates from hanging the UI thread.
pub const MAX_REACTIVE_PROPAGATION_HOPS: usize = 16;

/// Slot-backed runtime binding store enabling O(1) zero-allocation updates.
#[derive(Debug, Default)]
pub struct BindingArena<T> {
    entries: Vec<BindingEntry<T>>,
    path_to_slot: HashMap<StatePath, u32>,
    free: Vec<u32>,
    static_count: u32,
    frame_propagation_hops: usize,
    last_propagation_warning: Option<String>,
}

impl<T: PartialEq> BindingArena<T> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            path_to_slot: HashMap::new(),
            free: Vec::new(),
            static_count: 0,
            frame_propagation_hops: 0,
            last_propagation_warning: None,
        }
    }

    /// Resets the per-frame reactive propagation hop counter.
    pub fn begin_reactive_frame(&mut self) {
        self.frame_propagation_hops = 0;
    }

    /// Returns and clears any diagnostic warning emitted when reactive
    /// propagation exceeded [`MAX_REACTIVE_PROPAGATION_HOPS`].
    pub fn take_propagation_warning(&mut self) -> Option<String> {
        self.last_propagation_warning.take()
    }

    fn check_propagation_budget(&mut self) -> bool {
        self.frame_propagation_hops = self.frame_propagation_hops.saturating_add(1);
        if self.frame_propagation_hops > MAX_REACTIVE_PROPAGATION_HOPS {
            for entry in &mut self.entries {
                entry.dirty = false;
            }
            self.last_propagation_warning = Some(format!(
                "reactive propagation exceeded {MAX_REACTIVE_PROPAGATION_HOPS} hops in a single frame; cycle halted"
            ));
            return false;
        }
        true
    }

    /// Pre-allocates AOT static slots (`0..static_count`, `generation = 0`)
    /// while registering their `StatePath`s for hybrid dynamic lookups.
    pub fn with_static_slots(static_bindings: impl IntoIterator<Item = (StatePath, T)>) -> Self {
        let mut entries = Vec::new();
        let mut path_to_slot = HashMap::new();
        for (path, initial) in static_bindings {
            let slot = entries.len() as u32;
            path_to_slot.insert(path.clone(), slot);
            entries.push(BindingEntry {
                generation: BindingHandle::STATIC_GENERATION,
                path,
                value: Some(initial),
                subscribers: HashSet::new(),
                leaf_subscriptions: HashMap::new(),
                has_structural_subscribers: false,
                dirty: false,
            });
        }
        let static_count = entries.len() as u32;
        Self {
            entries,
            path_to_slot,
            free: Vec::new(),
            static_count,
            frame_propagation_hops: 0,
            last_propagation_warning: None,
        }
    }

    /// Pre-allocates AOT static slots (`0..static_count`, `generation = 0`)
    /// directly from initial values without runtime path hashing.
    pub fn from_static_values(values: impl IntoIterator<Item = T>) -> Self {
        let mut entries = Vec::new();
        for initial in values {
            entries.push(BindingEntry {
                generation: BindingHandle::STATIC_GENERATION,
                path: StatePath::default(),
                value: Some(initial),
                subscribers: HashSet::new(),
                leaf_subscriptions: HashMap::new(),
                has_structural_subscribers: false,
                dirty: false,
            });
        }
        let static_count = entries.len() as u32;
        Self {
            entries,
            path_to_slot: HashMap::new(),
            free: Vec::new(),
            static_count,
            frame_propagation_hops: 0,
            last_propagation_warning: None,
        }
    }

    /// Number of AOT-reserved static slots (`0..static_count`).
    pub const fn static_count(&self) -> u32 {
        self.static_count
    }

    /// O(1) direct array access for an AOT static slot (`slot < static_count`).
    pub fn get_static(&self, slot: u32) -> Option<&T> {
        if slot >= self.static_count {
            return None;
        }
        self.entries.get(slot as usize)?.value.as_ref()
    }

    /// O(1) direct update for an AOT static slot (`slot < static_count`).
    pub fn set_static(&mut self, slot: u32, next: T) -> Result<bool, &'static str> {
        if slot >= self.static_count {
            return Err("invalid static binding slot");
        }
        self.set(BindingHandle::static_slot(slot), next)
    }

    /// Resolves `path` to a [`BindingHandle`], inserting `initial` if absent.
    pub fn resolve_or_insert(&mut self, path: StatePath, initial: T) -> BindingHandle {
        if let Some(&slot) = self.path_to_slot.get(&path) {
            let entry = &self.entries[slot as usize];
            return BindingHandle {
                slot,
                generation: entry.generation,
            };
        }
        if let Some(slot) = self.free.pop() {
            let entry = &mut self.entries[slot as usize];
            entry.path = path.clone();
            entry.value = Some(initial);
            entry.subscribers.clear();
            entry.leaf_subscriptions.clear();
            entry.has_structural_subscribers = false;
            entry.dirty = false;
            self.path_to_slot.insert(path, slot);
            BindingHandle {
                slot,
                generation: entry.generation,
            }
        } else {
            let slot = self.entries.len() as u32;
            self.entries.push(BindingEntry {
                generation: 1,
                path: path.clone(),
                value: Some(initial),
                subscribers: HashSet::new(),
                leaf_subscriptions: HashMap::new(),
                has_structural_subscribers: false,
                dirty: false,
            });
            self.path_to_slot.insert(path, slot);
            BindingHandle {
                slot,
                generation: 1,
            }
        }
    }

    pub fn get(&self, handle: BindingHandle) -> Option<&T> {
        let entry = self.entries.get(handle.slot as usize)?;
        if entry.generation == handle.generation {
            entry.value.as_ref()
        } else {
            None
        }
    }

    pub fn set(&mut self, handle: BindingHandle, next: T) -> Result<bool, &'static str> {
        let Some(entry) = self.entries.get_mut(handle.slot as usize) else {
            return Err("invalid binding handle");
        };
        if entry.generation != handle.generation || entry.value.is_none() {
            return Err("stale binding handle");
        }
        let changed = entry.value.as_ref() != Some(&next);
        if changed {
            entry.value = Some(next);
            entry.dirty = true;
        }
        Ok(changed)
    }

    pub fn subscribe(&mut self, handle: BindingHandle, node: RetainedNodeId) -> bool {
        let Some(entry) = self.entries.get_mut(handle.slot as usize) else {
            return false;
        };
        if entry.generation != handle.generation || entry.value.is_none() {
            return false;
        }
        entry.has_structural_subscribers = true;
        entry.subscribers.insert(node)
    }

    /// Subscribes a retained leaf node's property to `handle` for direct
    /// in-place fast-path updates that bypass full `ViewTree` re-lowering.
    pub fn subscribe_leaf_prop(
        &mut self,
        handle: BindingHandle,
        node: RetainedNodeId,
        target: LeafPropTarget,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(handle.slot as usize) else {
            return false;
        };
        if entry.generation != handle.generation || entry.value.is_none() {
            return false;
        }
        entry.subscribers.insert(node);
        entry.leaf_subscriptions.insert(node, target);
        true
    }

    /// Removes all structural and leaf-property subscriptions for `node` across
    /// every slot (typically called when a node is unmounted/swept).
    pub fn unsubscribe_node(&mut self, node: RetainedNodeId) -> usize {
        let mut removed = 0;
        for entry in &mut self.entries {
            let sub_removed = entry.subscribers.remove(&node);
            let leaf_removed = entry.leaf_subscriptions.remove(&node).is_some();
            if sub_removed || leaf_removed {
                removed += 1;
            }
        }
        removed
    }

    /// Batch-removes subscriptions for all `nodes` swept during reconciliation.
    pub fn unsubscribe_nodes(&mut self, nodes: &[RetainedNodeId]) -> usize {
        if nodes.is_empty() {
            return 0;
        }
        let mut removed = 0;
        for entry in &mut self.entries {
            for &node in nodes {
                let sub_removed = entry.subscribers.remove(&node);
                let leaf_removed = entry.leaf_subscriptions.remove(&node).is_some();
                if sub_removed || leaf_removed {
                    removed += 1;
                }
            }
        }
        removed
    }

    /// Returns `true` when there is at least one dirty binding and every dirty
    /// binding has exclusively leaf-property subscribers.
    pub fn can_fast_path_dirty(&self) -> bool {
        let mut any_dirty = false;
        for entry in &self.entries {
            if entry.dirty {
                any_dirty = true;
                if entry.has_structural_subscribers || entry.leaf_subscriptions.is_empty() {
                    return false;
                }
            }
        }
        any_dirty
    }

    /// Drains all dirty leaf-property updates when `can_fast_path_dirty()` holds,
    /// returning `None` if any dirty binding requires a structural re-lower.
    pub fn drain_dirty_leaf_updates(
        &mut self,
    ) -> Option<Vec<(RetainedNodeId, BindingHandle, LeafPropTarget)>> {
        if !self.can_fast_path_dirty() {
            return None;
        }
        let any_dirty = self.entries.iter().any(|entry| entry.dirty);
        if any_dirty && !self.check_propagation_budget() {
            return Some(Vec::new());
        }
        let mut updates = Vec::new();
        for (slot, entry) in self.entries.iter_mut().enumerate() {
            if entry.dirty {
                entry.dirty = false;
                let handle = BindingHandle {
                    slot: slot as u32,
                    generation: entry.generation,
                };
                for (&node, &target) in &entry.leaf_subscriptions {
                    updates.push((node, handle, target));
                }
            }
        }
        Some(updates)
    }

    pub fn drain_dirty_subscribers(&mut self) -> Vec<RetainedNodeId> {
        let any_dirty = self.entries.iter().any(|entry| entry.dirty);
        if any_dirty && !self.check_propagation_budget() {
            return Vec::new();
        }
        let mut nodes = Vec::new();
        for entry in &mut self.entries {
            if entry.dirty {
                entry.dirty = false;
                nodes.extend(entry.subscribers.iter().copied());
            }
        }
        nodes
    }

    pub fn remove(&mut self, handle: BindingHandle) -> bool {
        if handle.slot < self.static_count || handle.is_static() {
            return false;
        }
        let Some(entry) = self.entries.get_mut(handle.slot as usize) else {
            return false;
        };
        if entry.generation != handle.generation || entry.value.is_none() {
            return false;
        }
        self.path_to_slot.remove(&entry.path);
        entry.value = None;
        entry.subscribers.clear();
        entry.leaf_subscriptions.clear();
        entry.has_structural_subscribers = false;
        entry.dirty = false;
        entry.generation = entry.generation.wrapping_add(1).max(1);
        self.free.push(handle.slot);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{ButtonView, View};

    #[test]
    fn reconcile_preserves_retained_ids_and_tracks_dirty_props() {
        let now = Instant::now();
        let tree1 = View::VStack(vec![
            View::Text("Static".into()),
            View::Button(ButtonView::new("Count: 0")),
        ])
        .build()
        .expect("builds")
        .tree;

        let mut retained = RetainedTree::new();
        let s1 = retained.reconcile(&tree1.root, now);
        assert_eq!(s1.mounted, 3);
        assert_eq!(s1.reused, 0);

        let root_id = retained.root().expect("root");
        let text_id = retained.get(root_id).unwrap().children[0];
        let btn_id = retained.get(root_id).unwrap().children[1];
        retained.clear_dirty_recursive(root_id);

        // Rebuild with only the button label changed.
        let tree2 = View::VStack(vec![
            View::Text("Static".into()),
            View::Button(ButtonView::new("Count: 1")),
        ])
        .build()
        .expect("builds")
        .tree;

        let s2 = retained.reconcile(&tree2.root, now);
        assert_eq!(s2.reused, 3);
        assert_eq!(s2.updated_props, 1);
        assert_eq!(retained.get(root_id).unwrap().children[0], text_id);
        assert_eq!(retained.get(root_id).unwrap().children[1], btn_id);
        assert!(retained.get(text_id).unwrap().dirty.is_empty());
        assert!(
            retained
                .get(btn_id)
                .unwrap()
                .dirty
                .contains(DirtyFlags::NEEDS_LAYOUT | DirtyFlags::NEEDS_PAINT)
        );
        assert!(
            retained
                .get(root_id)
                .unwrap()
                .dirty
                .contains(DirtyFlags::CHILD_NEEDS_LAYOUT | DirtyFlags::CHILD_NEEDS_PAINT)
        );
    }

    #[test]
    fn dirty_layout_bubbling_stops_at_relayout_boundary() {
        let now = Instant::now();
        let tree1 = View::VStack(vec![View::Frame {
            width: Some(200),
            height: Some(100),
            animation: None,
            child: Box::new(View::Text("A".into())),
        }])
        .build()
        .expect("builds")
        .tree;

        let mut retained = RetainedTree::new();
        retained.reconcile(&tree1.root, now);
        let root_id = retained.root().unwrap();
        let frame_id = retained.get(root_id).unwrap().children[0];
        assert!(retained.get(frame_id).unwrap().is_relayout_boundary);
        retained.clear_dirty_recursive(root_id);

        let tree2 = View::VStack(vec![View::Frame {
            width: Some(200),
            height: Some(100),
            animation: None,
            child: Box::new(View::Text("B".into())),
        }])
        .build()
        .expect("builds")
        .tree;

        let stats = retained.reconcile(&tree2.root, now);
        assert_eq!(stats.relayout_roots, 1);
        assert!(
            retained
                .get(frame_id)
                .unwrap()
                .dirty
                .contains(DirtyFlags::CHILD_NEEDS_LAYOUT)
        );
        // Relayout boundary stops CHILD_NEEDS_LAYOUT from bubbling to root.
        assert!(
            !retained
                .get(root_id)
                .unwrap()
                .dirty
                .contains(DirtyFlags::CHILD_NEEDS_LAYOUT)
        );
    }

    #[test]
    fn repaint_boundary_caches_and_invalidates_vello_scene() {
        let now = Instant::now();
        let tree = View::Card(vec![View::Text("Hello".into())])
            .build()
            .expect("builds")
            .tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree.root, now);
        let card_id = retained.root().unwrap();
        assert!(retained.get(card_id).unwrap().is_repaint_boundary);
        assert!(retained.clean_boundary_scene(card_id).is_none());

        assert!(retained.store_boundary_scene(card_id, vello::Scene::new()));
        assert!(retained.clean_boundary_scene(card_id).is_some());

        // Mutating child invalidates the parent repaint boundary scene.
        let tree2 = View::Card(vec![View::Text("World".into())])
            .build()
            .expect("builds")
            .tree;
        let stats = retained.reconcile(&tree2.root, now);
        assert_eq!(stats.repaint_boundaries_invalidated, 1);
        assert!(retained.clean_boundary_scene(card_id).is_none());
    }

    #[test]
    fn frame_pipeline_guard_enforces_unidirectional_passes() {
        let mut guard = FramePipelineGuard::new();
        assert!(guard.begin_event().is_ok());
        assert!(guard.assert_can_mutate_structure().is_err());
        assert!(guard.begin_paint().is_err());
        assert!(guard.begin_update_lifecycle().is_ok());
        assert!(guard.assert_can_mutate_structure().is_ok());
        assert!(guard.begin_layout().is_ok());
        assert!(guard.assert_can_mutate_structure().is_err());
        assert!(guard.begin_paint().is_ok());
        guard.finish_frame();
        assert_eq!(guard.current_pass(), FramePass::Idle);
    }

    #[test]
    fn binding_arena_resolves_state_path_and_detects_stale_handles() {
        let mut bindings = BindingArena::new();
        let path = StatePath::from_dotted("layers.id:42.opacity");
        let handle = bindings.resolve_or_insert(path.clone(), 0.5_f32);
        assert_eq!(bindings.get(handle), Some(&0.5));

        let fake_node = RetainedNodeId {
            index: 0,
            generation: 1,
        };
        assert!(bindings.subscribe(handle, fake_node));
        assert_eq!(bindings.set(handle, 0.5), Ok(false));
        assert!(bindings.drain_dirty_subscribers().is_empty());

        assert_eq!(bindings.set(handle, 0.8), Ok(true));
        assert_eq!(bindings.drain_dirty_subscribers(), vec![fake_node]);

        assert!(bindings.remove(handle));
        assert!(bindings.set(handle, 1.0).is_err());
    }

    #[test]
    fn binding_arena_hybrid_static_and_dynamic_slots() {
        let mut bindings = BindingArena::with_static_slots([
            (StatePath::from_dotted("count"), 10_i64),
            (StatePath::from_dotted("title"), 20_i64),
        ]);
        assert_eq!(bindings.static_count(), 2);

        let static_h0 = BindingHandle::static_slot(0);
        let static_h1 = BindingHandle::static_slot(1);
        assert!(static_h0.is_static());
        assert_eq!(bindings.get(static_h0), Some(&10));
        assert_eq!(bindings.get(static_h1), Some(&20));
        assert_eq!(bindings.get_static(1), Some(&20));
        assert_eq!(bindings.set_static(0, 42), Ok(true));
        assert_eq!(bindings.get_static(0), Some(&42));

        // Hybrid resolution returns the same static handle with generation = 0.
        let resolved_static = bindings.resolve_or_insert(StatePath::from_dotted("count"), 99);
        assert_eq!(resolved_static, static_h0);
        assert_eq!(bindings.get(resolved_static), Some(&42));

        // Static slots cannot be removed.
        assert!(!bindings.remove(static_h0));
        assert_eq!(bindings.get_static(0), Some(&42));

        // Dynamic slots live at static_count.. with generation >= 1.
        let dyn_h = bindings.resolve_or_insert(StatePath::from_dotted("embedded.zoom"), 100);
        assert!(!dyn_h.is_static());
        assert_eq!(dyn_h.slot, 2);
        assert!(dyn_h.generation >= 1);
        assert!(bindings.remove(dyn_h));
        assert!(bindings.get(dyn_h).is_none());
    }

    #[test]
    fn retained_node_embedded_text_layout_invalidates_on_props_change() {
        let now = Instant::now();
        let tree1 = View::Text("Hello".into()).build().expect("builds").tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree1.root, now);
        let root_id = retained.root().unwrap();
        assert!(retained.cached_text_layout(root_id).is_none());

        let cached = CachedTextLayout {
            content_hash: 123,
            available_width_bits: 100.0_f32.to_bits(),
            scaled_size_bits: 14.0_f32.to_bits(),
            wrap_tag: 2,
            max_lines: None,
            layout: parley::Layout::new(),
        };
        assert!(retained.store_text_layout(root_id, cached));
        assert_eq!(
            retained.cached_text_layout(root_id).map(|c| c.content_hash),
            Some(123)
        );

        // Same props keep the embedded layout
        retained.reconcile(&tree1.root, now);
        assert!(retained.cached_text_layout(root_id).is_some());

        // Changing text invalidates the embedded layout
        let tree2 = View::Text("World".into()).build().expect("builds").tree;
        retained.reconcile(&tree2.root, now);
        assert!(retained.cached_text_layout(root_id).is_none());
    }

    #[test]
    fn exit_retention_freezes_snapshot_and_resets_on_reentry() {
        let t0 = Instant::now();
        let tree_with = View::VStack(vec![View::AnimatedVisibility {
            child: Box::new(View::Text("Toast".into())),
        }])
        .build()
        .expect("builds")
        .tree;
        let tree_without = View::VStack(vec![]).build().expect("builds").tree;

        let mut retained = RetainedTree::new();
        retained.reconcile(&tree_with.root, t0);
        let root_id = retained.root().unwrap();
        let anim_id = retained.get(root_id).unwrap().children[0];
        assert!(retained.get(anim_id).unwrap().exit_grace.is_some());
        assert!(!retained.get(anim_id).unwrap().is_exiting());

        // Vanish at t0 + 10ms -> transitions to Exiting(FrozenSnapshot)
        let t1 = t0 + Duration::from_millis(10);
        let stats = retained.reconcile(&tree_without.root, t1);
        assert_eq!(stats.exit_retained, 1);
        assert!(retained.get(anim_id).unwrap().is_exiting());

        // Still exiting at t0 + 100ms
        let t2 = t0 + Duration::from_millis(100);
        let stats2 = retained.reconcile(&tree_without.root, t2);
        assert_eq!(stats2.exit_retained, 1);

        // Re-appear at t0 + 120ms -> mounts active node
        let t3 = t0 + Duration::from_millis(120);
        retained.reconcile(&tree_with.root, t3);
        let new_anim_id = retained.get(root_id).unwrap().children[0];
        assert!(!retained.get(new_anim_id).unwrap().is_exiting());

        // Vanish again and wait past 220ms -> unmounted
        let t4 = t0 + Duration::from_millis(130);
        retained.reconcile(&tree_without.root, t4);
        assert!(retained.get(new_anim_id).unwrap().is_exiting());
        let t5 = t0 + Duration::from_millis(400);
        let stats_end = retained.reconcile(&tree_without.root, t5);
        assert_eq!(stats_end.exit_retained, 0);
        assert!(retained.get(anim_id).is_none());
        assert!(retained.get(new_anim_id).is_none());
    }

    #[test]
    fn retained_tree_hit_test_uses_cumulative_affine_and_skips_exiting() {
        let now = Instant::now();
        let tree = View::VStack(vec![
            View::Text("ChildA".into()),
            View::AnimatedVisibility {
                child: Box::new(View::Text("Exiting".into())),
            },
        ])
        .build()
        .expect("builds")
        .tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree.root, now);
        let root_id = retained.root().unwrap();
        let child_a = retained.get(root_id).unwrap().children[0];
        let anim_id = retained.get(root_id).unwrap().children[1];

        // Root translates by (+100, +50), child_a scales 2x at local (0, 0, 20, 10)
        retained.set_node_bounds(root_id, [0.0, 0.0, 400.0, 400.0]);
        retained.set_node_visual_transform(
            root_id,
            vello::kurbo::Affine::translate((100.0, 50.0)),
        );
        retained.set_node_bounds(child_a, [0.0, 0.0, 20.0, 10.0]);
        retained.set_node_visual_transform(child_a, vello::kurbo::Affine::scale(2.0));
        retained.set_node_bounds(anim_id, [0.0, 0.0, 100.0, 100.0]);

        // World point (130, 65) -> root local (30, 15) -> child_a local (15, 7.5), inside [0..20, 0..10]
        assert_eq!(retained.world_to_local(child_a, 130.0, 65.0), Some((15.0, 7.5)));
        // Topmost child_a vs anim_id: anim_id is later in children, so at (130, 65) -> root local (30, 15) anim_id hits first while Active
        assert_eq!(retained.hit_test_point(130.0, 65.0), Some(anim_id));

        // Transition anim_id to Exiting -> hit_test_point must skip Exiting and hit child_a
        let tree_without_anim = View::VStack(vec![View::Text("ChildA".into())])
            .build()
            .expect("builds")
            .tree;
        retained.reconcile(&tree_without_anim.root, now + Duration::from_millis(10));
        assert!(retained.get(anim_id).unwrap().is_exiting());
        assert_eq!(retained.world_to_local(anim_id, 130.0, 65.0), None);
        assert_eq!(retained.hit_test_point(130.0, 65.0), Some(child_a));
    }

    #[test]
    fn leaf_prop_fast_path_updates_dirty_flags_without_structural_relower() {
        let now = Instant::now();
        let tree = View::VStack(vec![
            View::Text("00:00".into()),
            View::ProgressBar(10),
        ])
        .build()
        .expect("builds")
        .tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree.root, now);
        let root_id = retained.root().unwrap();
        let text_id = retained.get(root_id).unwrap().children[0];
        let progress_id = retained.get(root_id).unwrap().children[1];
        retained.clear_dirty_recursive(root_id);

        let mut arena = BindingArena::with_static_slots([
            (StatePath::from_dotted("progress"), 10_i64),
            (StatePath::from_dotted("timecode"), 0_i64),
        ]);
        let h_prog = BindingHandle::static_slot(0);
        let h_time = BindingHandle::static_slot(1);
        assert!(arena.subscribe_leaf_prop(h_prog, progress_id, LeafPropTarget::ProgressBarValue));
        assert!(arena.subscribe_leaf_prop(h_time, text_id, LeafPropTarget::TextContent));

        arena.set_static(0, 50).unwrap();
        assert!(arena.can_fast_path_dirty());
        let updates = arena.drain_dirty_leaf_updates().expect("fast path");
        assert_eq!(updates, vec![(progress_id, h_prog, LeafPropTarget::ProgressBarValue)]);
        let flags = retained.apply_leaf_prop_dirty(progress_id, LeafPropTarget::ProgressBarValue);
        assert_eq!(flags, DirtyFlags::NEEDS_PAINT | DirtyFlags::NEEDS_A11Y);
        assert!(!retained.get(progress_id).unwrap().dirty.contains(DirtyFlags::NEEDS_LAYOUT));
        assert!(retained.get(progress_id).unwrap().dirty.contains(DirtyFlags::NEEDS_PAINT));

        // TextContent requires NEEDS_LAYOUT | NEEDS_PAINT
        arena.set_static(1, 42).unwrap();
        let text_updates = arena.drain_dirty_leaf_updates().expect("fast path");
        assert_eq!(text_updates, vec![(text_id, h_time, LeafPropTarget::TextContent)]);
        let text_flags = retained.apply_leaf_prop_dirty(text_id, LeafPropTarget::TextContent);
        assert_eq!(text_flags, DirtyFlags::NEEDS_LAYOUT | DirtyFlags::NEEDS_PAINT | DirtyFlags::NEEDS_A11Y);
    }

    #[test]
    fn leaf_prop_dirty_sets_needs_a11y_and_drain_clears_it() {
        let now = Instant::now();
        let tree_view = View::VStack(vec![View::Text("Hello".into())]).build().unwrap().tree;
        let mut tree = RetainedTree::new();
        tree.reconcile(&tree_view.root, now);
        let root_id = tree.root().unwrap();
        let text_id = tree.get(root_id).unwrap().children[0];
        let initial = tree.drain_dirty_a11y_nodes();
        assert!(initial.contains(&text_id));
        assert!(tree.drain_dirty_a11y_nodes().is_empty());

        let flags = tree.apply_leaf_prop_dirty(text_id, LeafPropTarget::TextContent);
        assert!(flags.contains(DirtyFlags::NEEDS_A11Y));
        assert!(tree.get(root_id).unwrap().dirty.contains(DirtyFlags::CHILD_NEEDS_A11Y));
        let drained = tree.drain_dirty_a11y_nodes();
        assert_eq!(drained, vec![text_id]);
        assert!(!tree.get(root_id).unwrap().dirty.contains(DirtyFlags::CHILD_NEEDS_A11Y));
    }

    #[test]
    fn reactive_propagation_halts_after_max_hops() {
        let mut arena = BindingArena::<i32>::new();
        let slot = arena.resolve_or_insert(StatePath::default(), 0);
        arena.begin_reactive_frame();
        for i in 1..=MAX_REACTIVE_PROPAGATION_HOPS {
            assert!(arena.set(slot, i as i32).unwrap());
            let _ = arena.drain_dirty_subscribers();
        }
        assert!(arena.take_propagation_warning().is_none());
        assert!(arena.set(slot, 999).unwrap());
        let halted = arena.drain_dirty_subscribers();
        assert!(halted.is_empty());
        assert!(arena.take_propagation_warning().is_some());
    }

    #[test]
    fn sweep_unsubscribes_unmounted_nodes_from_binding_arena() {
        let now = Instant::now();
        let tree1 = View::VStack(vec![
            View::Text("keep".into()),
            View::ProgressBar(10),
        ])
        .build()
        .expect("builds")
        .tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree1.root, now);
        let root_id = retained.root().unwrap();
        let keep_id = retained.get(root_id).unwrap().children[0];
        let drop_id = retained.get(root_id).unwrap().children[1];

        let mut arena = BindingArena::with_static_slots([
            (StatePath::from_dotted("keep"), 1_i64),
            (StatePath::from_dotted("drop"), 10_i64),
        ]);
        let h_keep = BindingHandle::static_slot(0);
        let h_drop = BindingHandle::static_slot(1);
        assert!(arena.subscribe_leaf_prop(h_keep, keep_id, LeafPropTarget::TextContent));
        assert!(arena.subscribe_leaf_prop(h_drop, drop_id, LeafPropTarget::ProgressBarValue));

        // Unmount the ProgressBar
        let tree2 = View::VStack(vec![View::Text("keep".into())])
            .build()
            .expect("builds")
            .tree;
        retained.reconcile(&tree2.root, now);
        let swept = retained.take_last_swept_ids();
        assert_eq!(swept, vec![drop_id]);
        assert_eq!(arena.unsubscribe_nodes(&swept), 1);
        assert!(retained.take_last_swept_ids().is_empty());

        // Setting the unsubscribed slot no longer targets the dead node
        arena.set_static(1, 99).unwrap();
        assert!(!arena.can_fast_path_dirty());
        assert!(arena.drain_dirty_subscribers().is_empty());

        // Surviving subscription still fast-paths
        arena.set_static(0, 2).unwrap();
        assert!(arena.can_fast_path_dirty());
        assert_eq!(
            arena.drain_dirty_leaf_updates(),
            Some(vec![(keep_id, h_keep, LeafPropTarget::TextContent)])
        );
    }
}
