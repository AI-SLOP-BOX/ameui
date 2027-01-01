//! REQ-510: single-instance startup + deep-link IPC (`myapp://...`) — pure core.
//!
//! This module is the platform-agnostic slice of handling an OAuth return or a
//! custom-URL-scheme open without duplicating the resident process. It contains
//! no sockets, locks, Apple Events or registry keys: a host supplies the real
//! OS primitive, while [`MockIpcBroker`] is a deterministic in-process stand-in
//! that models the single-instance lock and the URL-forwarding channel.
//!
//! Flow:
//!
//! 1. [`SingleInstance::launch`] claims the lock. The first launch installs the
//!    URL handler and becomes primary; later launches never install a handler
//!    and never start a second process — they only relay the URL.
//! 2. [`SingleInstance::open_url`] parses the URL (scheme + host + path +
//!    percent-decoded query/fragment) and either handles it locally (primary)
//!    or forwards the parsed [`DeepLinkEvent`] to the primary handler.
//! 3. Dropping the primary releases the lock, so a later launch can become
//!    primary again. The mock keeps delivery/forward history for inspection.
//!
//! Honest scope note: there is no real OS IPC here. Named mutex / local socket
//! / `CFNotificationCenter` / `RegisterWindowMessage` wiring and the actual
//! window fronting call are pending; this module pins the protocol only.

mod parser;
mod single_instance;
#[cfg(test)]
mod tests;

pub use parser::{
    AME_SCHEME, DEFAULT_SCHEME, DeepLink, DeepLinkError, MAX_DEEP_LINK_LEN, parse_ame_deep_link,
    parse_deep_link, parse_deep_link_for_scheme, validate_deep_link, validate_deep_link_for_scheme,
};
pub(crate) use parser::{decode_deep_link_message, encode_deep_link_message, trace_deep_link};
pub use single_instance::{
    DeepLinkEvent, Delivery, LaunchRole, MockIpcBroker, ProcessId, SingleInstance,
};
