use super::*;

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
    leaf_subscriptions: HashMap<RetainedNodeId, Vec<LeafPropTarget>>,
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
        let targets = entry.leaf_subscriptions.entry(node).or_default();
        if !targets.contains(&target) {
            targets.push(target);
        }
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
                entry.has_structural_subscribers = entry
                    .subscribers
                    .iter()
                    .any(|n| !entry.leaf_subscriptions.contains_key(n));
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
            let mut touched = false;
            for &node in nodes {
                let sub_removed = entry.subscribers.remove(&node);
                let leaf_removed = entry.leaf_subscriptions.remove(&node).is_some();
                if sub_removed || leaf_removed {
                    removed += 1;
                    touched = true;
                }
            }
            if touched {
                entry.has_structural_subscribers = entry
                    .subscribers
                    .iter()
                    .any(|n| !entry.leaf_subscriptions.contains_key(n));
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
                for (&node, targets) in &entry.leaf_subscriptions {
                    for &target in targets {
                        updates.push((node, handle, target));
                    }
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
