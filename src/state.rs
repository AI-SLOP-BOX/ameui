//! Thread-safe state values that invalidate the current application on change.

use std::{
    any::Any,
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use winit::event_loop::EventLoopProxy;

use crate::core::window::RuntimeEvent;
use crate::view::NodePath;

/// Creates state values that notify an Ame runtime when their value changes.
#[derive(Clone, Default)]
pub struct StateContext {
    invalidator: Arc<Invalidator>,
}

impl StateContext {
    pub(crate) fn bind(&self, proxy: EventLoopProxy<RuntimeEvent>) {
        *self
            .invalidator
            .proxy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(proxy);
    }

    pub(crate) fn clear_pending(&self) {
        self.invalidator.pending.store(false, Ordering::Release);
    }

    pub fn state<T>(&self, value: T) -> State<T>
    where
        T: Clone + PartialEq + Send + 'static,
    {
        State {
            value: Arc::new(Mutex::new(value)),
            invalidator: Arc::clone(&self.invalidator),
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
        };
        self.values.insert(path.clone(), Box::new(state.clone()));
        Ok(state)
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
    pending: AtomicBool,
}

impl Default for Invalidator {
    fn default() -> Self {
        Self {
            proxy: Mutex::new(None),
            pending: AtomicBool::new(false),
        }
    }
}

impl Invalidator {
    fn notify(&self) {
        if self
            .pending
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }

        let proxy = self
            .proxy
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if proxy.is_none_or(|proxy| proxy.send_event(RuntimeEvent::StateChanged).is_err()) {
            self.pending.store(false, Ordering::Release);
        }
    }
}

/// A cloneable state handle. Updates invalidate the app only when the value changes.
pub struct State<T> {
    value: Arc<Mutex<T>>,
    invalidator: Arc<Invalidator>,
}

impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        Self {
            value: Arc::clone(&self.value),
            invalidator: Arc::clone(&self.invalidator),
        }
    }
}

impl<T> State<T>
where
    T: Clone + PartialEq + Send + 'static,
{
    pub fn get(&self) -> T {
        self.value
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn set(&self, value: T) {
        let changed = {
            let mut current = self
                .value
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *current == value {
                false
            } else {
                *current = value;
                true
            }
        };
        if changed {
            self.invalidator.notify();
        }
    }

    pub fn update(&self, update: impl FnOnce(&mut T)) {
        let changed = {
            let mut current = self
                .value
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let previous = current.clone();
            update(&mut current);
            *current != previous
        };
        if changed {
            self.invalidator.notify();
        }
    }
}
