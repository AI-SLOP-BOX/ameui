//! Native-lifecycle integrations for [`crate::lang::AmeRuntime`].
//!
//! The runtime keeps its language core in `lang.rs`; this module hosts the
//! integrations that depend on host services such as background task
//! execution. Items from the language module are re-exported so submodule
//! files can use the same `use super::*` imports as the rest of the crate.

pub(in crate::lang) use super::*;

#[path = "runtime/tasks.rs"]
pub(in crate::lang) mod tasks;
