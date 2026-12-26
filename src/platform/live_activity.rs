//! Opt-in iOS Live Activities / Dynamic Island bridge contract (`ActivityKit`).
//!
//! No-op on non-iOS platforms or when no host bridge is registered.

/// Opaque identifier for an active Live Activity instance.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LiveActivityId(pub String);

/// Key-value payload describing a Live Activity state update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveActivityPayload {
    /// Activity type name matching the host `ActivityAttributes` definition.
    pub activity_type: String,
    /// Serialized JSON state payload for the activity content state.
    pub state_json: String,
}

impl LiveActivityPayload {
    /// Returns `true` when both `activity_type` and `state_json` are non-empty.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.activity_type.trim().is_empty() && !self.state_json.trim().is_empty()
    }
}

/// Errors reported by a Live Activity bridge backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveActivityError {
    /// Live Activities are unsupported or disabled on the current host.
    Unsupported,
    /// The referenced activity ID was not found.
    NotFound,
    /// Host backend returned an error message.
    Backend(String),
}

impl LiveActivityError {
    /// Returns `true` when Live Activities are unsupported on this host.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when the referenced activity ID was not found.
    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self, Self::NotFound)
    }
}

/// Host bridge contract for starting, updating, and ending Live Activities.
pub trait LiveActivityBridge {
    /// Starts a new Live Activity and returns its identifier.
    fn start(&self, payload: &LiveActivityPayload) -> Result<LiveActivityId, LiveActivityError>;

    /// Updates an existing Live Activity state payload.
    fn update(&self, id: &LiveActivityId, state_json: &str) -> Result<(), LiveActivityError>;

    /// Ends an active Live Activity, optionally supplying a final state.
    fn end(
        &self,
        id: &LiveActivityId,
        final_state_json: Option<&str>,
    ) -> Result<(), LiveActivityError>;
}

/// Default no-op bridge for platforms without `ActivityKit`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopLiveActivityBridge;

impl LiveActivityBridge for NoopLiveActivityBridge {
    fn start(&self, _payload: &LiveActivityPayload) -> Result<LiveActivityId, LiveActivityError> {
        Err(LiveActivityError::Unsupported)
    }

    fn update(&self, _id: &LiveActivityId, _state_json: &str) -> Result<(), LiveActivityError> {
        Err(LiveActivityError::Unsupported)
    }

    fn end(
        &self,
        _id: &LiveActivityId,
        _final_state_json: Option<&str>,
    ) -> Result<(), LiveActivityError> {
        Err(LiveActivityError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_bridge_returns_unsupported() {
        let bridge = NoopLiveActivityBridge;
        let payload = LiveActivityPayload {
            activity_type: "Timer".to_owned(),
            state_json: "{\"remaining\":60}".to_owned(),
        };
        assert!(payload.is_valid());
        let empty = LiveActivityPayload {
            activity_type: " ".to_owned(),
            state_json: "{}".to_owned(),
        };
        assert!(!empty.is_valid());

        let id = LiveActivityId("act-1".to_owned());

        assert!(bridge.start(&payload).unwrap_err().is_unsupported());
        assert!(LiveActivityError::NotFound.is_not_found());
        assert_eq!(
            bridge.update(&id, "{}"),
            Err(LiveActivityError::Unsupported)
        );
        assert_eq!(bridge.end(&id, None), Err(LiveActivityError::Unsupported));
    }
}
