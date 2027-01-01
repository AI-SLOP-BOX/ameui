//! REQ-517: tray-resident lifecycle (windowless standby).
//!
//! A menu-bar / tray resident app must outlive its window. Closing the window
//! switches the process into a light standby in which the `wgpu` surface, every
//! offscreen texture and the ViewTree cache are *actually dropped*, and a later
//! tray/hotkey show request rebuilds an equivalent active scene.
//!
//! This is the pure, GPU-agnostic core of that lifecycle:
//!
//! * [`LifecycleState`] — the `Active` / `Standby` state machine. The process is
//!   never modeled as exiting; only the window's resources come and go.
//! * [`MockResourceRegistry`] — a registry of mock surface / texture / tree
//!   cache handles whose *live handle count* is observable. Each handle is an
//!   `Arc<()>` token, so a pin can prove a release truly drops the owning handle
//!   instead of merely zeroing a bookkeeping counter.
//! * [`ResidentLifecycle`] — owns the registry plus the host-supplied
//!   [`SceneSpec`] needed to rebuild an equivalent active scene on show. The
//!   spec deliberately survives standby; that is what makes restoration
//!   possible without keeping any GPU resource alive.
//!
//! HONEST SCOPE / RESIDUAL: there is no real winit window, no `wgpu` surface or
//! texture, no Vello renderer and no tray/hotkey OS integration here. The
//! registry stores `Arc<()>` tokens standing in for GPU resources; release and
//! rebuild are driven explicitly by the host. Swapping real handles into the
//! registry (as a host adapter) and driving `close_window` / `show` from real
//! window-close and tray/hotkey callbacks is pending. This module performs no
//! I/O, spawns no threads and reads no clock.

use std::{collections::HashMap, sync::Arc};

/// Lifecycle phase of a resident application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleState {
    /// The window exists and its GPU resources are live.
    Active,
    /// The window is closed but the process stays resident with zero GPU
    /// resources held.
    Standby,
}

impl LifecycleState {
    /// Whether the window (and its resources) are currently live.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }

    /// Whether the process is in the lightweight resident standby.
    pub fn is_standby(self) -> bool {
        matches!(self, Self::Standby)
    }
}

/// The three resource families REQ-517 requires to be released in standby.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ResourceKind {
    /// The `wgpu` surface bound to the window.
    Surface,
    /// Offscreen / intermediate render textures.
    OffscreenTexture,
    /// Cached ViewTree layout and paint data.
    ViewTreeCache,
}

impl ResourceKind {
    /// All families, for exhaustive "zero live resources" assertions.
    pub const ALL: [Self; 3] = [Self::Surface, Self::OffscreenTexture, Self::ViewTreeCache];

    /// Stable diagnostic name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Surface => "surface",
            Self::OffscreenTexture => "offscreen-texture",
            Self::ViewTreeCache => "view-tree-cache",
        }
    }
}

/// Opaque id assigned to a registered resource. Ids are never reused within a
/// registry, so a rebuilt resource can be distinguished from the released one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ResourceId(u64);

impl ResourceId {
    /// Numeric value, useful for host diagnostics.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Description of one resource the active scene needs. Pure data: a host
/// derives this from its window/size/format settings and feeds it to
/// [`ResidentLifecycle`], which rebuilds from it after standby.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceSpec {
    pub kind: ResourceKind,
    pub label: String,
    /// Estimated footprint in bytes, used only for reporting and pins.
    pub bytes: usize,
}

impl ResourceSpec {
    pub fn new(kind: ResourceKind, label: impl Into<String>, bytes: usize) -> Self {
        Self {
            kind,
            label: label.into(),
            bytes,
        }
    }
}

/// The set of resources to create whenever the scene is active. This is the
/// "equivalent state" a show request restores; it is kept across standby while
/// none of the actual handles are.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SceneSpec {
    resources: Vec<ResourceSpec>,
}

impl SceneSpec {
    pub fn new(resources: impl Into<Vec<ResourceSpec>>) -> Self {
        Self {
            resources: resources.into(),
        }
    }

    /// Append one resource requirement.
    pub fn push(&mut self, spec: ResourceSpec) {
        self.resources.push(spec);
    }

    pub fn resources(&self) -> &[ResourceSpec] {
        &self.resources
    }

    /// A representative tray-app scene: one surface, two offscreen textures and
    /// one ViewTree cache. Handy for tests and mock-backed hosts.
    pub fn sample() -> Self {
        Self::new(vec![
            ResourceSpec::new(ResourceKind::Surface, "window-surface", 8 * 1024 * 1024),
            ResourceSpec::new(
                ResourceKind::OffscreenTexture,
                "vello-scratch",
                4 * 1024 * 1024,
            ),
            ResourceSpec::new(ResourceKind::OffscreenTexture, "glyph-atlas", 1024 * 1024),
            ResourceSpec::new(ResourceKind::ViewTreeCache, "view-tree", 512 * 1024),
        ])
    }
}

/// A kind/label/footprint triple identifying a resource, with no live handle
/// attached. Snapshots are comparable across a standby/show cycle.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ResourceFingerprint {
    pub kind: ResourceKind,
    pub label: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResourceSnapshot {
    /// Sorted so two scenes built in a different order still compare equal.
    entries: Vec<ResourceFingerprint>,
}

impl ResourceSnapshot {
    pub fn entries(&self) -> &[ResourceFingerprint] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn count_of(&self, kind: ResourceKind) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.kind == kind)
            .count()
    }

    pub fn bytes(&self) -> usize {
        self.entries.iter().map(|entry| entry.bytes).sum()
    }
}

/// One live mock handle. `handle` is owned only so that clearing the registry
/// drops the GPU stand-in; its drop is what the pins observe via a witness.
#[derive(Debug)]
struct LiveResource {
    id: ResourceId,
    kind: ResourceKind,
    label: String,
    bytes: usize,
    handle: Arc<()>,
}

impl LiveResource {
    fn fingerprint(&self) -> ResourceFingerprint {
        ResourceFingerprint {
            kind: self.kind,
            label: self.label.clone(),
            bytes: self.bytes,
        }
    }
}

/// Mock registry of the GPU resources held while the window is active.
#[derive(Debug, Default)]
pub struct MockResourceRegistry {
    resources: HashMap<ResourceId, LiveResource>,
    next_id: u64,
}

impl MockResourceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a mock handle for `spec` and returns its id together with a
    /// *witness* token sharing the same allocation. While the registry owns the
    /// resource `Arc::strong_count(witness) >= 2`; after a release it drops to
    /// 1. That is what makes the release pin discriminating.
    pub fn register(&mut self, spec: &ResourceSpec) -> (ResourceId, Arc<()>) {
        self.next_id = self.next_id.saturating_add(1);
        let id = ResourceId(self.next_id);
        let handle = Arc::new(());
        self.resources.insert(
            id,
            LiveResource {
                id,
                kind: spec.kind,
                label: spec.label.clone(),
                bytes: spec.bytes,
                handle: handle.clone(),
            },
        );
        (id, handle)
    }

    /// Drops every live handle now. Idempotent; returns how many were released.
    pub fn release_all(&mut self) -> usize {
        let released = self.resources.len();
        self.resources.clear();
        released
    }

    /// Drops only the handles of one family. Returns how many were released.
    pub fn release_kind(&mut self, kind: ResourceKind) -> usize {
        let ids: Vec<ResourceId> = self
            .resources
            .values()
            .filter(|resource| resource.kind == kind)
            .map(|resource| resource.id)
            .collect();
        for id in &ids {
            self.resources.remove(id);
        }
        ids.len()
    }

    /// Number of currently live handles.
    pub fn live_count(&self) -> usize {
        self.resources.len()
    }

    /// Number of currently live handles of one family.
    pub fn live_count_of(&self, kind: ResourceKind) -> usize {
        self.resources
            .values()
            .filter(|resource| resource.kind == kind)
            .count()
    }

    /// Sum of the estimated footprints of live handles.
    pub fn live_bytes(&self) -> usize {
        self.resources.values().map(|resource| resource.bytes).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.resources.is_empty()
    }

    pub fn ids(&self) -> impl Iterator<Item = ResourceId> + '_ {
        self.resources.keys().copied()
    }

    /// Clones of the owned handle tokens, for observing real drops in tests.
    pub fn witnesses(&self) -> Vec<Arc<()>> {
        self.resources
            .values()
            .map(|resource| resource.handle.clone())
            .collect()
    }

    /// A comparable, handle-free view of the live resources.
    pub fn snapshot(&self) -> ResourceSnapshot {
        let mut entries: Vec<_> = self
            .resources
            .values()
            .map(LiveResource::fingerprint)
            .collect();
        entries.sort();
        ResourceSnapshot { entries }
    }
}

/// Cumulative transition counts, kept for host diagnostics and pins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LifecycleStats {
    pub standby_transitions: usize,
    pub show_transitions: usize,
    pub resources_released: usize,
    pub resources_rebuilt: usize,
}

/// The resident lifecycle: keeps the process (and the scene description) alive
/// across window close, while releasing every GPU resource in standby and
/// rebuilding an equivalent set on show.
#[derive(Debug)]
pub struct ResidentLifecycle {
    state: LifecycleState,
    scene: SceneSpec,
    registry: MockResourceRegistry,
    stats: LifecycleStats,
}

impl ResidentLifecycle {
    /// Start active with the resources described by `scene` already built.
    pub fn new(scene: SceneSpec) -> Self {
        let mut lifecycle = Self {
            state: LifecycleState::Active,
            scene,
            registry: MockResourceRegistry::new(),
            stats: LifecycleStats::default(),
        };
        lifecycle.rebuild();
        lifecycle
    }

    /// Recreate every resource in the scene spec. Fresh ids/handles are issued,
    /// so this is a real rebuild rather than a resurrection of old handles.
    fn rebuild(&mut self) -> usize {
        for spec in self.scene.resources() {
            self.registry.register(spec);
        }
        let count = self.registry.live_count();
        self.stats.resources_rebuilt = self.stats.resources_rebuilt.saturating_add(count);
        count
    }

    /// Close the window: drop every GPU resource but keep the process resident.
    /// Returns `true` only when an `Active -> Standby` transition occurred;
    /// calling it again while already in standby is a harmless no-op.
    pub fn close_window(&mut self) -> bool {
        if self.state.is_standby() {
            return false;
        }
        let released = self.registry.release_all();
        self.stats.standby_transitions = self.stats.standby_transitions.saturating_add(1);
        self.stats.resources_released = self.stats.resources_released.saturating_add(released);
        self.state = LifecycleState::Standby;
        true
    }

    /// Alias for [`Self::close_window`] phrased as the state transition.
    pub fn enter_standby(&mut self) -> bool {
        self.close_window()
    }

    /// Tray/hotkey show request: rebuild an equivalent active scene from the
    /// retained spec. Returns `true` only when `Standby -> Active` occurred;
    /// showing an already-active window is a no-op.
    pub fn show(&mut self) -> bool {
        if self.state.is_active() {
            return false;
        }
        self.rebuild();
        self.stats.show_transitions = self.stats.show_transitions.saturating_add(1);
        self.state = LifecycleState::Active;
        true
    }

    pub fn state(&self) -> LifecycleState {
        self.state
    }

    pub fn registry(&self) -> &MockResourceRegistry {
        &self.registry
    }

    pub fn scene(&self) -> &SceneSpec {
        &self.scene
    }

    pub fn stats(&self) -> LifecycleStats {
        self.stats
    }

    /// Handle-free view of the currently live resources.
    pub fn snapshot(&self) -> ResourceSnapshot {
        self.registry.snapshot()
    }

    pub fn live_count(&self) -> usize {
        self.registry.live_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// Discriminating pin for the completion condition's first half: entering
    /// standby drops every surface/texture/tree-cache handle while the process
    /// object stays alive and usable. Checking `Arc::strong_count` (not just the
    /// registry count) proves the handles are really released — a fake that
    /// only zeroed counters would leave the witnesses at 2 and fail here.
    #[test]
    fn standby_releases_all_gpu_handles_but_keeps_process_resident() {
        let mut lifecycle = ResidentLifecycle::new(SceneSpec::sample());
        assert_eq!(lifecycle.state(), LifecycleState::Active);
        assert_eq!(lifecycle.live_count(), 4, "sample scene has four resources");
        let before = lifecycle.snapshot();

        let witnesses = lifecycle.registry().witnesses();
        assert!(witnesses.iter().all(|w| Arc::strong_count(w) == 2));

        assert!(lifecycle.close_window());
        assert_eq!(lifecycle.state(), LifecycleState::Standby);

        // The owned handles are gone, not just uncounted.
        assert!(
            witnesses.iter().all(|w| Arc::strong_count(w) == 1),
            "standby must drop the actual GPU resource handles"
        );
        // Zero live resources for every required family.
        assert_eq!(lifecycle.live_count(), 0);
        assert_eq!(lifecycle.registry().live_bytes(), 0);
        for kind in ResourceKind::ALL {
            assert_eq!(lifecycle.registry().live_count_of(kind), 0, "{kind:?}");
        }
        assert_eq!(lifecycle.snapshot(), ResourceSnapshot::default());
        assert_eq!(lifecycle.stats().resources_released, before.len());
        assert_eq!(lifecycle.stats().standby_transitions, 1);

        // Process stays resident: the lifecycle still holds its scene spec and
        // a second close is a harmless no-op.
        assert_eq!(lifecycle.scene(), &SceneSpec::sample());
        assert!(!lifecycle.close_window());
        assert_eq!(lifecycle.stats().standby_transitions, 1);
    }

    /// Discriminating pin for the completion condition's second half: a show
    /// request restores an equivalent state with *fresh* handles. Comparing the
    /// full snapshots pins "same state"; asserting the old witnesses are still
    /// dropped and the new ones live rules out resurrecting the old handles.
    #[test]
    fn show_rebuilds_equivalent_scene_with_fresh_handles() {
        let mut lifecycle = ResidentLifecycle::new(SceneSpec::sample());
        let before = lifecycle.snapshot();
        let old_witnesses = lifecycle.registry().witnesses();
        let old_ids: Vec<_> = lifecycle.registry().ids().collect();

        assert!(lifecycle.close_window());
        assert!(old_witnesses.iter().all(|w| Arc::strong_count(w) == 1));

        assert!(lifecycle.show());
        assert_eq!(lifecycle.state(), LifecycleState::Active);

        // Equivalent state: same kinds, labels and footprints as before standby.
        assert_eq!(lifecycle.snapshot(), before);
        assert_eq!(lifecycle.live_count(), before.len());
        for kind in ResourceKind::ALL {
            assert_eq!(
                lifecycle.registry().live_count_of(kind),
                before.count_of(kind),
                "{kind:?}"
            );
        }
        assert_eq!(lifecycle.registry().live_bytes(), before.bytes());

        // Fresh resources: old handles are still dropped, new handles are live,
        // and no id was reused.
        assert!(old_witnesses.iter().all(|w| Arc::strong_count(w) == 1));
        let new_witnesses = lifecycle.registry().witnesses();
        assert_eq!(new_witnesses.len(), before.len());
        assert!(new_witnesses.iter().all(|w| Arc::strong_count(w) == 2));
        let new_ids: Vec<_> = lifecycle.registry().ids().collect();
        assert!(new_ids.iter().all(|id| !old_ids.contains(id)));
        assert_eq!(lifecycle.stats().show_transitions, 1);
        assert_eq!(lifecycle.stats().resources_rebuilt, before.len() * 2);

        // Showing an already-active window is a no-op.
        assert!(!lifecycle.show());
        assert_eq!(lifecycle.stats().show_transitions, 1);
    }

    /// Repeated tray cycles always return to the same equivalent state and
    /// keep releasing/rebuilding real handles each time.
    #[test]
    fn repeated_standby_show_cycles_are_stable() {
        let mut lifecycle = ResidentLifecycle::new(SceneSpec::sample());
        let baseline = lifecycle.snapshot();

        for _ in 0..3 {
            let witnesses = lifecycle.registry().witnesses();
            assert!(lifecycle.close_window());
            assert_eq!(lifecycle.live_count(), 0);
            assert!(witnesses.iter().all(|w| Arc::strong_count(w) == 1));

            assert!(lifecycle.show());
            assert_eq!(lifecycle.snapshot(), baseline);
            assert!(
                lifecycle
                    .registry()
                    .witnesses()
                    .iter()
                    .all(|w| Arc::strong_count(w) == 2)
            );
        }

        let stats = lifecycle.stats();
        assert_eq!(stats.standby_transitions, 3);
        assert_eq!(stats.show_transitions, 3);
        assert_eq!(stats.resources_released, baseline.len() * 3);
        assert_eq!(stats.resources_rebuilt, baseline.len() * 4);
    }

    /// Restoration follows the supplied spec rather than a hardcoded sample:
    /// a scene with only one texture comes back with exactly that one texture.
    #[test]
    fn rebuild_uses_the_supplied_scene_spec() {
        let scene = SceneSpec::new(vec![ResourceSpec::new(
            ResourceKind::OffscreenTexture,
            "only-texture",
            128,
        )]);
        let mut lifecycle = ResidentLifecycle::new(scene);
        assert_eq!(lifecycle.live_count(), 1);
        assert_eq!(lifecycle.registry().live_count_of(ResourceKind::Surface), 0);

        assert!(lifecycle.close_window());
        assert!(lifecycle.show());

        assert_eq!(
            lifecycle.snapshot().entries(),
            &[ResourceFingerprint {
                kind: ResourceKind::OffscreenTexture,
                label: "only-texture".to_owned(),
                bytes: 128,
            }]
        );
    }

    /// Per-family release is available to hosts that drop e.g. only the
    /// offscreen textures between frames while the surface stays alive.
    #[test]
    fn registry_can_release_one_family_in_isolation() {
        let mut registry = MockResourceRegistry::new();
        let surface = ResourceSpec::new(ResourceKind::Surface, "s", 40);
        let texture = ResourceSpec::new(ResourceKind::OffscreenTexture, "t", 20);
        let cache = ResourceSpec::new(ResourceKind::ViewTreeCache, "c", 10);
        let (_, surface_witness) = registry.register(&surface);
        registry.register(&texture);
        registry.register(&cache);
        assert_eq!(registry.live_count(), 3);

        assert_eq!(registry.release_kind(ResourceKind::OffscreenTexture), 1);
        assert_eq!(registry.live_count(), 2);
        assert_eq!(registry.live_count_of(ResourceKind::OffscreenTexture), 0);
        assert_eq!(Arc::strong_count(&surface_witness), 2, "surface untouched");
        assert_eq!(registry.live_bytes(), 50);

        assert_eq!(registry.release_all(), 2);
        assert!(registry.is_empty());
        assert_eq!(Arc::strong_count(&surface_witness), 1);
        assert_eq!(registry.release_all(), 0);
    }
}
