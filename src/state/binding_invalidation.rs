//! Binding-name registry shared by state changes and view dependency rows.
//!
//! A state cell is identified by an opaque [`StateId`], but dependency
//! invalidation is expressed in binding *names* (`user`, `user.name`, ...).
//! This module keeps the two worlds connected: every state gets a default
//! name on creation, and hosts that want dotted paths can replace it with
//! `register_binding_name`. `AmeRuntime` reads the registry when it turns the
//! built view tree's per-node state reads into `diff_update` rows.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::state::StateId;

static BINDING_NAMES: OnceLock<Mutex<HashMap<StateId, String>>> = OnceLock::new();

fn names() -> &'static Mutex<HashMap<StateId, String>> {
    BINDING_NAMES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Associates a state cell with a binding path such as `user.name`.
///
/// Later registrations for the same cell replace earlier ones, so a host can
/// refine the default `state#<id>` name assigned at creation time.
pub fn register_binding_name(id: StateId, name: impl Into<String>) {
    let mut registry = names()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    registry.insert(id, name.into());
}

/// Name currently registered for a state cell, if any.
pub fn binding_name(id: StateId) -> Option<String> {
    names()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&id)
        .cloned()
}

/// Visits the binding-name registry under a single lock so full ViewTree
/// dependency walks do not re-lock the global mutex per node dependency (#724).
pub fn with_binding_names<R>(f: impl FnOnce(&HashMap<StateId, String>) -> R) -> R {
    let registry = names()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(&registry)
}

/// Removes the binding name registered for a dropped state cell.
pub fn unregister_binding_name(id: StateId) {
    let mut registry = names()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    registry.remove(&id);
}
