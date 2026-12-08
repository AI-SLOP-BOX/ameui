//! REQ-219〜230: pure host-contract / version-negotiation model.
//!
//! External hosts (JSON Lines clients and the wasm browser runner) and the
//! runtime must agree on a protocol version and on capability flags before
//! exchanging GUI messages. [`negotiate`] takes what a host *offers* and what
//! the application *requires*, returning a [`Negotiated`] agreement or a
//! [`ContractError`] with an explicit reason. Pure: no I/O, clock, OS, widgets
//! or views, so success / rejection / forward / backward compatibility are
//! pinned with cheap deterministic tests.
//!
//! Flags mirror the real schema steps (v3 baseline -> v10 docking).
//!
//! HONEST SCOPE / RESIDUAL: this is a contract model, not the live JSON Lines
//! handshake; the runtime still advertises `crate::event::HOST_PROTOCOL_VERSION`
//! and no host sends a [`HostContract`] before `ready` here. Wiring this into
//! the running process and OS-real host verification (tray, windows, drag &
//! drop, clipboard) remain follow-up work owned by centralized CI / platform
//! owners. This module only guarantees the pure decision is correct.

mod capabilities;
mod negotiation;
#[cfg(test)]
mod tests;

pub use capabilities::{Capability, HostCapabilities};
pub use negotiation::{ContractError, HostContract, Negotiated, negotiate};

/// Oldest host protocol version this runtime can talk to.
pub const MIN_SUPPORTED_VERSION: u16 = 3;

/// Newest host protocol version this runtime understands. Hosts above this
/// ceiling are rejected with [`ContractError::VersionTooNew`] instead of being
/// guessed at, which is the forward-compatibility boundary.
pub const MAX_SUPPORTED_VERSION: u16 = 10;

/// Version this runtime emits by default. It sits inside the supported window;
/// a host speaking a newer version up to [`MAX_SUPPORTED_VERSION`] is still
/// understood and the agreement uses the host's version.
pub const NATIVE_VERSION: u16 = 9;
