//! Thread-safe state values that invalidate the current application on change.

pub mod binding_invalidation;

use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

#[cfg(debug_assertions)]
use std::{sync::OnceLock, thread::ThreadId};

use winit::event_loop::EventLoopProxy;

use crate::core::window::RuntimeEvent;
use crate::view::{NodePath, View};

/// Stable identity for a state cell, shared by all clones of its handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StateId(u64);

impl StateId {
    pub fn get(self) -> u64 {
        self.0
    }
}

static NEXT_STATE_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static DEPENDENCY_SCOPES: RefCell<Vec<HashSet<StateId>>> = const { RefCell::new(Vec::new()) };
    static VIEW_BUILD_DEPTH: Cell<usize> = const { Cell::new(0) };
    static UNTRACKED_VIEW_READ: Cell<bool> = const { Cell::new(false) };
}

#[cfg(debug_assertions)]
static ACTIVE_DEPENDENCY_READS: OnceLock<Mutex<HashMap<StateId, HashMap<ThreadId, usize>>>> =
    OnceLock::new();

#[cfg(debug_assertions)]
fn update_active_read(id: StateId, thread: ThreadId, add: bool) {
    let active = ACTIVE_DEPENDENCY_READS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut active = active.lock().unwrap_or_else(|poison| {
        eprintln!("ame-ui: recovered poisoned dependency registry");
        poison.into_inner()
    });
    if add {
        *active.entry(id).or_default().entry(thread).or_default() += 1;
    } else if let Some(threads) = active.get_mut(&id) {
        if let Some(count) = threads.get_mut(&thread) {
            *count -= 1;
            if *count == 0 {
                threads.remove(&thread);
            }
        }
        if threads.is_empty() {
            active.remove(&id);
        }
    }
}

/// Captures synchronous `State::get()` reads made on the calling thread while
/// constructing one declarative view node. Reads from a spawned worker thread
/// are outside this dependency scope and do not subscribe the node.
/// The `view!` macro uses this so dependencies stay local to the node expression.
pub fn track_view(build: impl FnOnce() -> View) -> View {
    struct ScopeGuard {
        active: bool,
        #[cfg(debug_assertions)]
        thread: ThreadId,
    }
    impl ScopeGuard {
        fn finish(&mut self) -> HashSet<StateId> {
            if !self.active {
                return HashSet::new();
            }
            self.active = false;
            let dependencies =
                DEPENDENCY_SCOPES.with(|scopes| scopes.borrow_mut().pop().unwrap_or_default());
            #[cfg(debug_assertions)]
            for id in &dependencies {
                update_active_read(*id, self.thread, false);
            }
            dependencies
        }
    }
    impl Drop for ScopeGuard {
        fn drop(&mut self) {
            let _ = self.finish();
        }
    }

    DEPENDENCY_SCOPES.with(|scopes| scopes.borrow_mut().push(HashSet::new()));
    let mut guard = ScopeGuard {
        active: true,
        #[cfg(debug_assertions)]
        thread: std::thread::current().id(),
    };
    let view = build();
    let dependencies = guard.finish();
    drop(guard);
    view.with_dependencies(dependencies.into_iter().collect())
}

fn record_read(id: StateId) {
    let (in_scope, inserted) = DEPENDENCY_SCOPES.with(|scopes| {
        let mut scopes = scopes.borrow_mut();
        let Some(scope) = scopes.last_mut() else {
            return (false, false);
        };
        (true, scope.insert(id))
    });
    #[cfg(debug_assertions)]
    {
        let current = std::thread::current().id();
        if inserted {
            update_active_read(id, current, true);
        }
        if !in_scope {
            let active = ACTIVE_DEPENDENCY_READS.get_or_init(|| Mutex::new(HashMap::new()));
            let active = active
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            debug_assert!(
                !active
                    .get(&id)
                    .is_some_and(|threads| threads.keys().any(|thread| thread != &current)),
                "State::get for this value ran on a different thread from an active view dependency scope"
            );
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = (in_scope, inserted);
    if !in_scope {
        VIEW_BUILD_DEPTH.with(|depth| {
            if depth.get() > 0 {
                UNTRACKED_VIEW_READ.with(|untracked| untracked.set(true));
            }
        });
    }
}

/// Creates state values that notify an Ame runtime when their value changes.
#[derive(Clone, Default)]
pub struct StateContext {
    invalidator: Arc<Invalidator>,
}

impl StateContext {
    pub(crate) fn bind(&self, proxy: EventLoopProxy<RuntimeEvent>) {
        // Values may have changed before the event loop existed. The first
        // rendered tree observes their latest values, so clear that startup
        // queue before publishing the proxy to concurrent state writers.
        *self
            .invalidator
            .pending_changes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = PendingStateChanges::default();
        *self.invalidator.proxy.lock().unwrap_or_else(|poison| {
            eprintln!("ame-ui: recovered poisoned state lock");
            poison.into_inner()
        }) = Some(proxy);
    }

    pub(crate) fn take_pending_changes(&self) -> (HashSet<StateId>, bool) {
        let mut pending = self
            .invalidator
            .pending_changes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let states = std::mem::take(&mut pending.states);
        let requires_full_rebuild = std::mem::replace(&mut pending.requires_full_rebuild, false);
        pending.event_queued = false;
        (states, requires_full_rebuild)
    }

    pub(crate) fn asset_ready(&self, key: crate::asset::AssetKey) {
        if let Some(proxy) = self
            .invalidator
            .proxy
            .lock()
            .unwrap_or_else(|poison| {
                eprintln!("ame-ui: recovered poisoned state lock");
                poison.into_inner()
            })
            .as_ref()
        {
            let _ = proxy.send_event(RuntimeEvent::AssetReady(key));
        }
    }

    pub fn state<T>(&self, value: T) -> State<T>
    where
        T: Clone + PartialEq + Send + 'static,
    {
        let id = StateId(NEXT_STATE_ID.fetch_add(1, Ordering::Relaxed));
        binding_invalidation::register_binding_name(id, format!("state#{}", id.get()));
        State {
            value: Arc::new(Mutex::new(value)),
            invalidator: Arc::clone(&self.invalidator),
            id,
            dependency_tracked: true,
            lease: Some(Arc::new(BindingNameLease(id))),
        }
    }

    /// Creates a state cell whose binding name is registered up front, so a
    /// change to it can be matched against tracked view dependencies.
    pub fn named_state<T>(&self, name: impl Into<String>, value: T) -> State<T>
    where
        T: Clone + PartialEq + Send + 'static,
    {
        let id = StateId(NEXT_STATE_ID.fetch_add(1, Ordering::Relaxed));
        binding_invalidation::register_binding_name(id, name);
        State {
            value: Arc::new(Mutex::new(value)),
            invalidator: Arc::clone(&self.invalidator),
            id,
            dependency_tracked: true,
            lease: Some(Arc::new(BindingNameLease(id))),
        }
    }

    pub fn view_state_store(&self) -> ViewStateStore {
        ViewStateStore {
            invalidator: Arc::clone(&self.invalidator),
            values: HashMap::new(),
        }
    }
}

/// Stores widget-local state under stable structural identities.
pub struct ViewStateStore {
    invalidator: Arc<Invalidator>,
    values: HashMap<NodePath, Box<dyn Any + Send>>,
}

impl ViewStateStore {
    /// Returns the existing state for a node, or creates it with `initial`.
    pub fn state_for<T>(&mut self, path: &NodePath, initial: T) -> Result<State<T>, StateStoreError>
    where
        T: Clone + PartialEq + Send + 'static,
    {
        if let Some(value) = self.values.get(path) {
            return value
                .downcast_ref::<State<T>>()
                .cloned()
                .ok_or_else(|| StateStoreError {
                    path: path.clone(),
                    expected_type: std::any::type_name::<T>(),
                });
        }

        let state = State {
            value: Arc::new(Mutex::new(initial)),
            invalidator: Arc::clone(&self.invalidator),
            id: StateId(NEXT_STATE_ID.fetch_add(1, Ordering::Relaxed)),
            dependency_tracked: false,
            lease: None,
        };
        self.values.insert(path.clone(), Box::new(state.clone()));
        Ok(state)
    }

    /// Returns an existing state cell without creating or mutating one.
    pub fn existing<T>(&self, path: &NodePath) -> Option<State<T>>
    where
        T: Clone + PartialEq + Send + 'static,
    {
        self.values
            .get(path)
            .and_then(|value| value.downcast_ref::<State<T>>().cloned())
    }

    /// Drops state for nodes that are no longer present in the current tree.
    pub fn retain_paths(&mut self, active: &HashSet<NodePath>) {
        self.values.retain(|path, _| active.contains(path));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateStoreError {
    pub path: NodePath,
    pub expected_type: &'static str,
}

impl std::fmt::Display for StateStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "state type mismatch at {:?}; requested {}",
            self.path, self.expected_type
        )
    }
}

impl std::error::Error for StateStoreError {}

struct Invalidator {
    proxy: Mutex<Option<EventLoopProxy<RuntimeEvent>>>,
    pending_changes: Mutex<PendingStateChanges>,
}

#[derive(Default)]
struct PendingStateChanges {
    states: HashSet<StateId>,
    requires_full_rebuild: bool,
    event_queued: bool,
}

impl Default for Invalidator {
    fn default() -> Self {
        Self {
            proxy: Mutex::new(None),
            pending_changes: Mutex::new(PendingStateChanges::default()),
        }
    }
}

impl Invalidator {
    fn notify(&self, state: StateId, dependency_tracked: bool) {
        let should_send = {
            let mut pending = self
                .pending_changes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if dependency_tracked {
                pending.states.insert(state);
            } else {
                pending.requires_full_rebuild = true;
            }
            if pending.event_queued {
                false
            } else {
                pending.event_queued = true;
                true
            }
        };
        if !should_send {
            return;
        }

        let proxy = self
            .proxy
            .lock()
            .unwrap_or_else(|poison| {
                eprintln!("ame-ui: recovered poisoned state lock");
                poison.into_inner()
            })
            .clone();
        if proxy.is_none_or(|proxy| proxy.send_event(RuntimeEvent::StateChanged).is_err()) {
            self.pending_changes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .event_queued = false;
        }
    }
}

/// A cloneable state handle. Updates invalidate the app only when the value changes.
struct BindingNameLease(StateId);

impl Drop for BindingNameLease {
    fn drop(&mut self) {
        binding_invalidation::unregister_binding_name(self.0);
    }
}

pub struct State<T> {
    value: Arc<Mutex<T>>,
    invalidator: Arc<Invalidator>,
    id: StateId,
    dependency_tracked: bool,
    lease: Option<Arc<BindingNameLease>>,
}

impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        Self {
            value: Arc::clone(&self.value),
            invalidator: Arc::clone(&self.invalidator),
            id: self.id,
            dependency_tracked: self.dependency_tracked,
            lease: self.lease.as_ref().map(Arc::clone),
        }
    }
}

impl<T> State<T>
where
    T: Clone + PartialEq + Send + 'static,
{
    /// Stable identity of this binding, used to register its human-readable
    /// name with the binding-dependency invalidation index.
    pub fn id(&self) -> StateId {
        self.id
    }

    pub fn get(&self) -> T {
        record_read(self.id);
        self.value
            .lock()
            .unwrap_or_else(|poison| {
                eprintln!("ame-ui: recovered poisoned state lock");
                poison.into_inner()
            })
            .clone()
    }

    pub fn set(&self, value: T) {
        let changed = {
            let mut current = self.value.lock().unwrap_or_else(|poison| {
                eprintln!("ame-ui: recovered poisoned state lock");
                poison.into_inner()
            });
            if *current == value {
                false
            } else {
                *current = value;
                true
            }
        };
        if changed {
            self.invalidator.notify(self.id, self.dependency_tracked);
        }
    }

    /// Runs `update` only when the stored value differs from `replacement`;
    /// a no-op keeps dependent views untouched.
    pub fn update_if_changed(&self, replacement: T, update: impl FnOnce(&mut T)) {
        let changed = {
            let mut current = self.value.lock().unwrap_or_else(|poison| {
                eprintln!("ame-ui: recovered poisoned state lock");
                poison.into_inner()
            });
            if *current == replacement {
                false
            } else {
                let previous = current.clone();
                update(&mut current);
                *current != previous
            }
        };
        if changed {
            self.invalidator.notify(self.id, self.dependency_tracked);
        }
    }

    /// Reads the current value through a shared reference without cloning.
    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        record_read(self.id);
        let current = self.value.lock().unwrap_or_else(|poison| {
            eprintln!("ame-ui: recovered poisoned state lock");
            poison.into_inner()
        });
        read(&current)
    }

    pub fn update<R>(&self, update: impl FnOnce(&mut T) -> R) -> R {
        let (changed, outcome) = {
            let mut current = self.value.lock().unwrap_or_else(|poison| {
                eprintln!("ame-ui: recovered poisoned state lock");
                poison.into_inner()
            });
            let previous = current.clone();
            let outcome = update(&mut current);
            (*current != previous, outcome)
        };
        if changed {
            self.invalidator.notify(self.id, self.dependency_tracked);
        }
        outcome
    }
}

impl State<bool> {
    /// Inverts the boolean state value.
    pub fn toggle(&self) {
        self.update(|val| *val = !*val);
    }
}

#[path = "state/persistence.rs"]
mod persistence;
pub use persistence::{PersistentState, PersistentStateContext, PersistentStateError};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{NodePathSegment, StableKey};

    fn keyed_path(key: &str) -> NodePath {
        NodePath {
            segments: vec![NodePathSegment::Key(StableKey::from(key))],
        }
    }

    #[test]
    fn update_if_changed_skips_notification_for_no_op_updates() {
        let context = StateContext::default();
        let state = context.state(1_i64);
        let _ = context.take_pending_changes();

        state.update_if_changed(2, |value| *value = 1);
        assert_eq!(state.get(), 1);
        let (pending, requires_full_rebuild) = context.take_pending_changes();
        assert!(!pending.contains(&state.id()));
        assert!(!requires_full_rebuild);

        state.update_if_changed(2, |value| *value = 9);
        assert_eq!(state.get(), 9);
        let (pending, _) = context.take_pending_changes();
        assert!(pending.contains(&state.id()));
    }

    #[test]
    fn keyed_state_stays_with_its_item_when_order_changes() {
        let context = StateContext::default();
        let mut store = context.view_state_store();
        let apple = keyed_path("apple");
        let orange = keyed_path("orange");

        store.state_for(&apple, 0_u32).unwrap().set(7);
        store.state_for(&orange, 0_u32).unwrap().set(3);

        // Build in reverse order, as after a keyed collection reorder.
        assert_eq!(store.state_for(&orange, 0_u32).unwrap().get(), 3);
        assert_eq!(store.state_for(&apple, 0_u32).unwrap().get(), 7);
    }

    #[test]
    fn removed_state_is_pruned_and_recreated_from_its_initial_value() {
        let context = StateContext::default();
        let mut store = context.view_state_store();
        let removed = keyed_path("removed");
        store
            .state_for(&removed, String::from("initial"))
            .unwrap()
            .set("edited".into());

        store.retain_paths(&HashSet::new());

        assert_eq!(
            store
                .state_for(&removed, String::from("initial"))
                .unwrap()
                .get(),
            "initial"
        );
    }

    #[test]
    fn conditional_branches_have_distinct_state_and_inactive_state_is_pruned() {
        let context = StateContext::default();
        let mut store = context.view_state_store();
        let then_path = NodePath {
            segments: vec![NodePathSegment::Branch(
                crate::view::ConditionalBranch::Then,
            )],
        };
        let else_path = NodePath {
            segments: vec![NodePathSegment::Branch(
                crate::view::ConditionalBranch::Else,
            )],
        };

        store.state_for(&then_path, 0_u32).unwrap().set(10);
        store.retain_paths(&HashSet::from([else_path.clone()]));
        assert_eq!(store.state_for(&else_path, 0_u32).unwrap().get(), 0);
        assert_eq!(store.state_for(&then_path, 0_u32).unwrap().get(), 0);
    }
}
