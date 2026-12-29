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
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::time::Duration;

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
    if let Some(modifiers) = &node.modifiers
        && let Ok(bytes) = serde_json::to_vec(modifiers.as_ref())
    {
        bytes.hash(&mut hasher);
    }
    if let Ok(bytes) = serde_json::to_vec(&node.accessibility) {
        bytes.hash(&mut hasher);
    }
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

mod bindings;
mod tree_ops;
pub use bindings::*;

#[cfg(test)]
mod tests;
