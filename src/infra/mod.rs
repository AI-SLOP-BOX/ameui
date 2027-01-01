//! `infra` domain modules, re-exported from the crate root.

pub(crate) mod async_guard;
#[doc(hidden)]
pub mod atomic_file;
#[doc(hidden)]
pub mod backup;
#[doc(hidden)]
pub mod cap_policy;
#[doc(hidden)]
pub mod crash_recovery;
pub mod feature_presets;
pub mod host_contract;
#[doc(hidden)]
pub mod memory_budget;
pub mod os_feature_matrix;
#[doc(hidden)]
pub mod persist;
#[doc(hidden)]
pub mod pkg_manager;
pub mod snapshot_policy;
pub mod telemetry;
