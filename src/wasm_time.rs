//! Platform-safe monotonic clock for the wasm browser host.
//!
//! `crate::wasm_time::Instant::now()` traps on `wasm32-unknown-unknown`
//! (`time not implemented on this platform`). All paint/event code that may
//! run in the browser uses this alias instead; native builds keep `std`'s
//! `Instant` unchanged.

#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
#[cfg(target_arch = "wasm32")]
pub use web_time::Instant;
