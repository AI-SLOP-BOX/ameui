//! Web / WASM host bridges: DOM event mapping, the browser runner and its
//! platform helpers. Native builds compile only the shared pure slices.

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) mod dom_event_map;
#[cfg(target_arch = "wasm32")]
pub mod wasm_runner;
pub mod wasm_time;
pub mod web_host_bridge;
