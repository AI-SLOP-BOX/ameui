//! Runtime support for `View::sync_scroll` / `ViewKind::SyncScroll`.
//!
//! `SyncScroll { views, proportional }` names a set of scroll viewport IDs.
//! `View::validate` already guarantees every named ID belongs to a real
//! viewport in the wrapped subtree. At paint time those IDs are resolved to
//! structural node identities and registered in the renderer (see
//! [`WidgetRenderer::register_sync_group`]). When a real scroll event moves one
//! registered viewport, [`WidgetRenderer::sync_scroll_source`] writes the
//! mapped offset into its peers so the panes stay together on screen.
//!
//! The mapping itself is pure ([`sync_offset`]) and pinned by unit tests at the
//! bottom of this module.

use super::*;
use crate::view::{NodePath, ViewKind, ViewNode};

/// One registered `SyncScroll` group: the resolved viewport identities in
/// declaration order, plus the offset mapping mode.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SyncGroup {
    pub(crate) members: Vec<NodePath>,
    pub(crate) proportional: bool,
}

/// The scrollable ID declared by a viewport node, if any. These are exactly
/// the IDs collected by `view::validate` (`HorizontalScrollView.id` and the
/// virtual lists' `source_id`), so resolution here cannot disagree with
/// validation.
pub(crate) fn scroll_id_of(node: &ViewNode) -> Option<&str> {
    match &node.kind {
        ViewKind::HorizontalScrollView { id: Some(id), .. }
        | ViewKind::HorizontalVirtualList {
            source_id: Some(id),
            ..
        }
        | ViewKind::VirtualList {
            source_id: Some(id),
            ..
        } => Some(id.as_str()),
        _ => None,
    }
}

/// Resolve a `SyncScroll` declaration against the wrapped subtree.
///
/// Declaration order is preserved and missing IDs are skipped; validation
/// rejects a group naming a missing ID before the tree reaches the renderer,
/// so this only needs to be defensive.
pub(crate) fn collect_group_members(root: &ViewNode, views: &[String]) -> Vec<NodePath> {
    fn walk(node: &ViewNode, views: &[String], resolved: &mut [Option<NodePath>]) {
        if let Some(id) = scroll_id_of(node)
            && let Some(slot) = views.iter().position(|view| view == id)
            && resolved[slot].is_none()
        {
            resolved[slot] = Some(node.identity.clone());
        }
        for child in &node.children {
            walk(child, views, resolved);
        }
    }
    let mut resolved = vec![None; views.len()];
    walk(root, views, &mut resolved);
    resolved.into_iter().flatten().collect()
}

/// Map a source scroll offset onto a target viewport's scrollable range.
///
/// * Absolute (`proportional == false`): the peer receives the same logical
///   offset, clamped into its own range.
/// * Proportional: the peer receives the same normalized ratio, i.e.
///   `source / source_extent * target_extent`, clamped into its own range.
///
/// `source_extent` and `target_extent` are the viewports' maximum offsets
/// (`content extent - viewport extent`). Non-finite inputs collapse to `0.0`
/// so a corrupt motion value can never poison its peers.
pub(crate) fn sync_offset(
    source: f64,
    source_extent: f64,
    target_extent: f64,
    proportional: bool,
) -> f64 {
    if !source.is_finite() || !source_extent.is_finite() || !target_extent.is_finite() {
        return 0.0;
    }
    let target_extent = target_extent.max(0.0);
    if !proportional {
        return source.clamp(0.0, target_extent);
    }
    let ratio = if source_extent > 0.0 {
        (source / source_extent).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (ratio * target_extent).clamp(0.0, target_extent)
}

/// Minimal, pure view of a viewport used by the sync computation.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SyncPeer {
    pub(crate) identity: NodePath,
    pub(crate) offset: f32,
    pub(crate) extent: f32,
}

/// Compute the peer updates produced when `source` scrolls to `source_offset`.
/// The source itself is excluded and results follow `group.members` order.
pub(crate) fn sync_peer_updates(
    group: &SyncGroup,
    source: &NodePath,
    source_offset: f32,
    source_extent: f32,
    peers: &[SyncPeer],
) -> Vec<(NodePath, f32)> {
    let Some(source_index) = group.members.iter().position(|id| id == source) else {
        return Vec::new();
    };
    let mut updates = Vec::new();
    for (index, member) in group.members.iter().enumerate() {
        if index == source_index {
            continue;
        }
        let Some(peer) = peers.iter().find(|peer| &peer.identity == member) else {
            continue;
        };
        let target = sync_offset(
            f64::from(source_offset),
            f64::from(source_extent),
            f64::from(peer.extent),
            group.proportional,
        ) as f32;
        if target != peer.offset {
            updates.push((member.clone(), target));
        }
    }
    updates
}

impl WidgetRenderer {
    /// Register the group declared by a painted `SyncScroll` node. The group
    /// is rebuilt every real frame alongside `scroll_bounds`, and duplicates
    /// are ignored so repeated painting of the same subtree stays idempotent.
    pub(crate) fn register_sync_group(
        &mut self,
        views: &[String],
        proportional: bool,
        subtree: &ViewNode,
    ) {
        if self.preserve_interaction_metadata || views.len() < 2 {
            return;
        }
        let members = collect_group_members(subtree, views);
        if members.len() < 2 {
            return;
        }
        let group = SyncGroup {
            members,
            proportional,
        };
        if let Some((src_off, src_ext)) = group.members.iter().find_map(|m| {
            self.scroll_bounds
                .iter()
                .find(|b| &b.identity == m)
                .map(|b| (b.motion.get().offset, b.max_offset))
                .or_else(|| {
                    self.pending_sync_offsets
                        .get(m)
                        .map(|(offset, extent, _)| (*offset, *extent))
                })
        }) {
            for member in &group.members {
                if !self.scroll_bounds.iter().any(|b| &b.identity == member) {
                    self.pending_sync_offsets.entry(member.clone()).or_insert((
                        src_off,
                        src_ext,
                        group.proportional,
                    ));
                }
            }
        }
        if !self.sync_groups.contains(&group) {
            self.sync_groups.push(group);
        }
    }

    /// Propagate a real scroll of `source` to every registered peer.
    ///
    /// Called from the shared scroll mutation path, so touch drags, wheel
    /// events, momentum and headless scroll requests all take the same route.
    /// Viewports not named by a `SyncScroll` group are left untouched.
    pub(crate) fn sync_scroll_source(
        &mut self,
        source: &NodePath,
        source_offset: f32,
        source_extent: f32,
    ) {
        if self.sync_groups.is_empty() || self.preserve_interaction_metadata {
            return;
        }
        let peers = self
            .scroll_bounds
            .iter()
            .map(|bounds| SyncPeer {
                identity: bounds.identity.clone(),
                offset: bounds.motion.get().offset,
                extent: bounds.max_offset,
            })
            .collect::<Vec<_>>();
        let mut updates = Vec::new();
        for group in &self.sync_groups {
            updates.extend(sync_peer_updates(
                group,
                source,
                source_offset,
                source_extent,
                &peers,
            ));
        }
        for group in &self.sync_groups {
            if group.members.iter().any(|m| m == source) {
                for member in &group.members {
                    if member != source && !self.scroll_bounds.iter().any(|b| &b.identity == member)
                    {
                        self.pending_sync_offsets.insert(
                            member.clone(),
                            (source_offset, source_extent, group.proportional),
                        );
                    }
                }
            }
        }
        if updates.is_empty() {
            return;
        }
        for (identity, target) in updates {
            if let Some(bounds) = self
                .scroll_bounds
                .iter()
                .find(|bounds| bounds.identity == identity)
            {
                let motion = bounds.motion.get();
                if motion.offset != target {
                    bounds.motion.set(ScrollMotion {
                        offset: target,
                        velocity: 0.0,
                        overscroll: 0.0,
                        spring_velocity: 0.0,
                        overscroll_held: false,
                        restore_from: 0.0,
                        restore_elapsed_ms: 0,
                        snap_target: None,
                        ..motion
                    });
                }
            }
        }
        self.invalidate_paint_cache();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::NodePathSegment;

    fn path(slot: u32) -> NodePath {
        NodePath {
            segments: vec![NodePathSegment::Slot(slot)],
        }
    }

    #[test]
    fn absolute_offset_is_shared_and_clamped() {
        assert_eq!(sync_offset(120.0, 500.0, 500.0, false), 120.0);
        // A peer with a smaller range clamps to its own maximum.
        assert_eq!(sync_offset(120.0, 500.0, 80.0, false), 80.0);
        // Negative and non-finite offsets collapse to the top.
        assert_eq!(sync_offset(-4.0, 500.0, 500.0, false), 0.0);
        assert_eq!(sync_offset(f64::NAN, 500.0, 500.0, false), 0.0);
    }

    #[test]
    fn proportional_offset_preserves_ratio() {
        // 40% down a 1000px range -> 40% down a 250px range.
        assert_eq!(sync_offset(400.0, 1000.0, 250.0, true), 100.0);
        // A degenerate source range has no ratio -> peer returns to the top.
        assert_eq!(sync_offset(40.0, 0.0, 250.0, true), 0.0);
        // The ratio is clamped so an overscrolled source cannot pass the end.
        assert_eq!(sync_offset(2000.0, 1000.0, 250.0, true), 250.0);
    }

    #[test]
    fn registered_group_syncs_peer_offsets() {
        let members = vec![path(0), path(1), path(2)];
        let absolute = SyncGroup {
            members: members.clone(),
            proportional: false,
        };
        let peers = vec![
            SyncPeer {
                identity: path(0),
                offset: 60.0,
                extent: 400.0,
            },
            SyncPeer {
                identity: path(1),
                offset: 0.0,
                extent: 400.0,
            },
            SyncPeer {
                identity: path(2),
                offset: 0.0,
                extent: 90.0,
            },
        ];
        let updates = sync_peer_updates(&absolute, &path(0), 60.0, 400.0, &peers);
        assert_eq!(updates, vec![(path(1), 60.0), (path(2), 60.0)]);
        // A source offset past a short peer's range clamps to that peer's max.
        let updates = sync_peer_updates(&absolute, &path(0), 120.0, 400.0, &peers);
        assert_eq!(updates, vec![(path(1), 120.0), (path(2), 90.0)]);

        let proportional = SyncGroup {
            members,
            proportional: true,
        };
        let updates = sync_peer_updates(&proportional, &path(0), 200.0, 400.0, &peers);
        // 50% source -> 50% of the 400px and 90px peer ranges.
        assert_eq!(updates, vec![(path(1), 200.0), (path(2), 45.0)]);

        // A scroll from a viewport outside the group changes nothing.
        let updates = sync_peer_updates(&absolute, &path(9), 60.0, 400.0, &peers);
        assert!(updates.is_empty());
    }

    #[test]
    fn renderer_writes_synced_offset_into_peer_scroll_state() {
        let mut renderer = WidgetRenderer::default();
        let (header, row) = (path(0), path(1));
        let mut store = StateContext::default().view_state_store();
        let header_motion = store.state_for(&header, ScrollMotion::default()).unwrap();
        let row_motion = store.state_for(&row, ScrollMotion::default()).unwrap();
        // The scroll handler moved the source to 120 before sync runs.
        header_motion.set(ScrollMotion {
            offset: 120.0,
            ..ScrollMotion::default()
        });
        renderer.scroll_bounds = vec![
            ScrollBounds {
                identity: header.clone(),
                motion: header_motion.clone(),
                x: 0.0,
                y: 0.0,
                width: 200.0,
                height: 100.0,
                max_offset: 400.0,
                horizontal: true,
                scrollbar: crate::view::ScrollbarVisibility::Auto,
                clips: Vec::new(),
                paint_transform: vello::kurbo::Affine::IDENTITY,
            },
            ScrollBounds {
                identity: row.clone(),
                motion: row_motion.clone(),
                x: 0.0,
                y: 120.0,
                width: 200.0,
                height: 100.0,
                max_offset: 90.0,
                horizontal: true,
                scrollbar: crate::view::ScrollbarVisibility::Auto,
                clips: Vec::new(),
                paint_transform: vello::kurbo::Affine::IDENTITY,
            },
        ];
        renderer.sync_groups = vec![SyncGroup {
            members: vec![header.clone(), row.clone()],
            proportional: false,
        }];

        renderer.sync_scroll_source(&header, 120.0, 400.0);

        assert_eq!(header_motion.get().offset, 120.0);
        // The short peer clamps to its own 90px range; one event moved it.
        assert_eq!(row_motion.get().offset, 90.0);
    }
}

/// Motion phase of a scrollable container (#1502).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(dead_code)]
pub enum ScrollPhase {
    #[default]
    Idle,
    Tracking,
    Decelerating,
}

/// Computes `(entered, exited)` item indices when a scroll container's visible range changes (#1502).
#[allow(dead_code)]
pub fn visible_item_transitions(
    before: std::ops::Range<usize>,
    after: std::ops::Range<usize>,
) -> (Vec<usize>, Vec<usize>) {
    let entered = after.clone().filter(|i| !before.contains(i)).collect();
    let exited = before.filter(|i| !after.contains(i)).collect();
    (entered, exited)
}

#[cfg(test)]
mod visibility_phase_tests {
    use super::*;

    #[test]
    fn reports_entered_and_exited_items_and_default_idle_phase() {
        assert_eq!(ScrollPhase::default(), ScrollPhase::Idle);
        let (entered, exited) = visible_item_transitions(0..5, 3..8);
        assert_eq!(entered, vec![5, 6, 7]);
        assert_eq!(exited, vec![0, 1, 2]);
        assert_eq!(visible_item_transitions(2..4, 2..4), (vec![], vec![]));
    }
}
