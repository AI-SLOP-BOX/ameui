//! VoIP incoming call contract (`CallKit` / `ConnectionService`) (#2635).
//!
//! Hosts integrate `CXProvider` + `PushKit` on iOS and the Telecom
//! `ConnectionService` on Android, then register a [`VoipCallBackend`] adapter
//! so AmeUI can present and drive lock-screen call UI. Events originate from
//! the OS and are polled or forwarded through the host.

use std::sync::Arc;

/// Metadata describing an incoming VoIP call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoipCall {
    pub call_id: String,
    pub caller_name: String,
    pub handle: String,
    pub is_video: bool,
}

impl VoipCall {
    /// Returns `true` when required identifiers are non-empty.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.call_id.trim().is_empty() && !self.handle.trim().is_empty()
    }
}

/// Lifecycle event emitted by the OS call system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallEvent {
    Incoming(VoipCall),
    Answered { call_id: String },
    Declined { call_id: String },
    Ended { call_id: String },
    Muted { call_id: String, muted: bool },
    Held { call_id: String, held: bool },
}

impl CallEvent {
    /// Returns the call id this event refers to.
    #[must_use]
    pub fn call_id(&self) -> &str {
        match self {
            Self::Incoming(call) => &call.call_id,
            Self::Answered { call_id }
            | Self::Declined { call_id }
            | Self::Ended { call_id }
            | Self::Muted { call_id, .. }
            | Self::Held { call_id, .. } => call_id,
        }
    }

    /// Returns `true` for terminal call events.
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Declined { .. } | Self::Ended { .. })
    }
}

/// Errors reported by a VoIP backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoipError {
    /// VoIP call UI is unavailable on this platform.
    Unsupported,
    /// Invalid call metadata.
    InvalidCall(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl VoipError {
    /// Returns `true` when VoIP is unsupported.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for VoIP incoming call UI and call actions.
pub trait VoipCallBackend: Send + Sync {
    /// Presents the incoming call screen for `call`.
    fn show_incoming_call(&self, call: &VoipCall) -> Result<(), VoipError>;

    /// Answers an incoming call.
    fn answer_call(&self, call_id: &str) -> Result<(), VoipError>;

    /// Declines an incoming call.
    fn decline_call(&self, call_id: &str) -> Result<(), VoipError>;

    /// Ends an active call.
    fn end_call(&self, call_id: &str) -> Result<(), VoipError>;

    /// Updates the muted state of an active call.
    fn set_muted(&self, call_id: &str, muted: bool) -> Result<(), VoipError>;

    /// Updates the held state of an active call.
    fn set_held(&self, call_id: &str, held: bool) -> Result<(), VoipError>;

    /// Polls the next OS call event, if any.
    fn poll_event(&self) -> Option<CallEvent>;
}

type HostVoipCallBackend = Arc<dyn VoipCallBackend>;

static HOST_VOIP_CALL_BACKEND: std::sync::OnceLock<std::sync::Mutex<Option<HostVoipCallBackend>>> =
    std::sync::OnceLock::new();

fn host_voip_call_slot() -> &'static std::sync::Mutex<Option<HostVoipCallBackend>> {
    HOST_VOIP_CALL_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_voip_call_backend() -> Option<HostVoipCallBackend> {
    let slot = host_voip_call_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host VoIP call backend.
pub fn register_host_voip_call_backend(backend: Option<Arc<dyn VoipCallBackend>>) {
    if let Ok(mut slot) = host_voip_call_slot().lock() {
        *slot = backend;
    }
}

/// Native VoIP backend forwarding to the registered host adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeVoipCallBackend;

impl VoipCallBackend for NativeVoipCallBackend {
    fn show_incoming_call(&self, call: &VoipCall) -> Result<(), VoipError> {
        if !call.is_valid() {
            return Err(VoipError::InvalidCall(
                "call_id and handle must not be empty".to_string(),
            ));
        }
        host_voip_call_backend().map_or(Err(VoipError::Unsupported), |b| b.show_incoming_call(call))
    }

    fn answer_call(&self, call_id: &str) -> Result<(), VoipError> {
        host_voip_call_backend().map_or(Err(VoipError::Unsupported), |b| b.answer_call(call_id))
    }

    fn decline_call(&self, call_id: &str) -> Result<(), VoipError> {
        host_voip_call_backend().map_or(Err(VoipError::Unsupported), |b| b.decline_call(call_id))
    }

    fn end_call(&self, call_id: &str) -> Result<(), VoipError> {
        host_voip_call_backend().map_or(Err(VoipError::Unsupported), |b| b.end_call(call_id))
    }

    fn set_muted(&self, call_id: &str, muted: bool) -> Result<(), VoipError> {
        host_voip_call_backend()
            .map_or(Err(VoipError::Unsupported), |b| b.set_muted(call_id, muted))
    }

    fn set_held(&self, call_id: &str, held: bool) -> Result<(), VoipError> {
        host_voip_call_backend().map_or(Err(VoipError::Unsupported), |b| b.set_held(call_id, held))
    }

    fn poll_event(&self) -> Option<CallEvent> {
        host_voip_call_backend().and_then(|b| b.poll_event())
    }
}

/// Default no-op VoIP backend returning `Unsupported` and no events.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopVoipCallBackend;

impl VoipCallBackend for NoopVoipCallBackend {
    fn show_incoming_call(&self, call: &VoipCall) -> Result<(), VoipError> {
        if !call.is_valid() {
            return Err(VoipError::InvalidCall(
                "call_id and handle must not be empty".to_string(),
            ));
        }
        Err(VoipError::Unsupported)
    }

    fn answer_call(&self, _call_id: &str) -> Result<(), VoipError> {
        Err(VoipError::Unsupported)
    }

    fn decline_call(&self, _call_id: &str) -> Result<(), VoipError> {
        Err(VoipError::Unsupported)
    }

    fn end_call(&self, _call_id: &str) -> Result<(), VoipError> {
        Err(VoipError::Unsupported)
    }

    fn set_muted(&self, _call_id: &str, _muted: bool) -> Result<(), VoipError> {
        Err(VoipError::Unsupported)
    }

    fn set_held(&self, _call_id: &str, _held: bool) -> Result<(), VoipError> {
        Err(VoipError::Unsupported)
    }

    fn poll_event(&self) -> Option<CallEvent> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call() -> VoipCall {
        VoipCall {
            call_id: "call-1".to_string(),
            caller_name: "Alice".to_string(),
            handle: "+819012345678".to_string(),
            is_video: false,
        }
    }

    #[test]
    fn call_validation_and_events() {
        assert!(call().is_valid());
        let mut invalid = call();
        invalid.handle.clear();
        assert!(!invalid.is_valid());
        assert_eq!(
            CallEvent::Answered {
                call_id: "c".into()
            }
            .call_id(),
            "c"
        );
        assert!(
            CallEvent::Ended {
                call_id: "c".into()
            }
            .is_terminal()
        );
        assert!(
            !CallEvent::Muted {
                call_id: "c".into(),
                muted: true
            }
            .is_terminal()
        );
    }

    #[test]
    fn noop_voip_is_unsupported() {
        let noop = NoopVoipCallBackend;
        let err = noop.show_incoming_call(&call()).unwrap_err();
        assert!(err.is_unsupported());
        assert!(noop.answer_call("call-1").is_err());
        assert!(noop.decline_call("call-1").is_err());
        assert!(noop.end_call("call-1").is_err());
        assert!(noop.set_muted("call-1", true).is_err());
        assert!(noop.set_held("call-1", true).is_err());
        assert_eq!(noop.poll_event(), None);
    }

    #[test]
    fn host_backend_forwards_actions() {
        struct Fake;
        impl VoipCallBackend for Fake {
            fn show_incoming_call(&self, _call: &VoipCall) -> Result<(), VoipError> {
                Ok(())
            }
            fn answer_call(&self, _call_id: &str) -> Result<(), VoipError> {
                Ok(())
            }
            fn decline_call(&self, _call_id: &str) -> Result<(), VoipError> {
                Ok(())
            }
            fn end_call(&self, call_id: &str) -> Result<(), VoipError> {
                if call_id == "call-1" {
                    Ok(())
                } else {
                    Err(VoipError::Backend("unknown".into()))
                }
            }
            fn set_muted(&self, _call_id: &str, _muted: bool) -> Result<(), VoipError> {
                Ok(())
            }
            fn set_held(&self, _call_id: &str, _held: bool) -> Result<(), VoipError> {
                Ok(())
            }
            fn poll_event(&self) -> Option<CallEvent> {
                Some(CallEvent::Incoming(call()))
            }
        }
        register_host_voip_call_backend(Some(Arc::new(Fake)));
        let native = NativeVoipCallBackend;
        native.show_incoming_call(&call()).unwrap();
        native.answer_call("call-1").unwrap();
        assert_eq!(native.poll_event(), Some(CallEvent::Incoming(call())));
        register_host_voip_call_backend(None);
        assert!(native.answer_call("call-1").is_err());
    }
}
