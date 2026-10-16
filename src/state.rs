//! Thread-safe state values that invalidate the current application on change.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use winit::event_loop::EventLoopProxy;

use crate::core::window::RuntimeEvent;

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
}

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
