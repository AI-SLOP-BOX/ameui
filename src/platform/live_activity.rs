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

    /// Validates that the payload is present and carries JSON state.
    pub fn validate(&self) -> Result<(), LiveActivityError> {
        if !self.is_valid() {
            return Err(LiveActivityError::Backend(
                "live activity payload requires activity_type and state_json".to_string(),
            ));
        }
        serde_json::from_str::<serde_json::Value>(&self.state_json)
            .map_err(|error| LiveActivityError::Backend(format!("invalid state_json: {error}")))?;
        Ok(())
    }

    /// Encodes the payload into the canonical JSON envelope passed to the host
    /// ActivityKit shim (`{"activity_type": ..., "state": ...}`).
    pub fn encode(&self) -> Result<String, LiveActivityError> {
        self.validate()?;
        let state: serde_json::Value = serde_json::from_str(&self.state_json)
            .map_err(|error| LiveActivityError::Backend(format!("invalid state_json: {error}")))?;
        serde_json::to_string(&serde_json::json!({
            "activity_type": self.activity_type,
            "state": state,
        }))
        .map_err(|error| LiveActivityError::Backend(format!("cannot encode payload: {error}")))
    }
}

/// Errors reported by a Live Activity bridge backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveActivityError {
    /// Live Activities are unsupported or disabled on the current host.
    Unsupported,
    /// The referenced activity ID was not found.
    NotFound,
    /// The activity has expired and is no longer updateable.
    Expired,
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

/// Host-installed ActivityKit bridge. On iOS a Swift shim calls into the
/// ActivityKit framework (`Activity.request`, `Activity.update`, `Activity.end`)
/// and registers the resulting operations here.
pub struct HostLiveActivityBridge {
    start: Box<
        dyn Fn(&LiveActivityPayload) -> Result<LiveActivityId, LiveActivityError> + Send + Sync,
    >,
    update: Box<dyn Fn(&LiveActivityId, &str) -> Result<(), LiveActivityError> + Send + Sync>,
    end: Box<dyn Fn(&LiveActivityId, Option<&str>) -> Result<(), LiveActivityError> + Send + Sync>,
}

impl HostLiveActivityBridge {
    /// Wraps host-provided ActivityKit operations.
    pub fn new(
        start: impl Fn(&LiveActivityPayload) -> Result<LiveActivityId, LiveActivityError>
        + Send
        + Sync
        + 'static,
        update: impl Fn(&LiveActivityId, &str) -> Result<(), LiveActivityError> + Send + Sync + 'static,
        end: impl Fn(&LiveActivityId, Option<&str>) -> Result<(), LiveActivityError>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self {
            start: Box::new(start),
            update: Box::new(update),
            end: Box::new(end),
        }
    }
}

impl LiveActivityBridge for HostLiveActivityBridge {
    fn start(&self, payload: &LiveActivityPayload) -> Result<LiveActivityId, LiveActivityError> {
        payload.validate()?;
        (self.start)(payload)
    }

    fn update(&self, id: &LiveActivityId, state_json: &str) -> Result<(), LiveActivityError> {
        validate_state_json(state_json)?;
        (self.update)(id, state_json)
    }

    fn end(
        &self,
        id: &LiveActivityId,
        final_state_json: Option<&str>,
    ) -> Result<(), LiveActivityError> {
        if let Some(state) = final_state_json {
            validate_state_json(state)?;
        }
        (self.end)(id, final_state_json)
    }
}

fn validate_state_json(state_json: &str) -> Result<(), LiveActivityError> {
    if state_json.trim().is_empty() {
        return Err(LiveActivityError::Backend(
            "live activity state_json must not be empty".to_string(),
        ));
    }
    serde_json::from_str::<serde_json::Value>(state_json)
        .map(|_| ())
        .map_err(|error| LiveActivityError::Backend(format!("invalid state_json: {error}")))
}

static HOST_LIVE_ACTIVITY_BRIDGE: std::sync::OnceLock<
    std::sync::Mutex<Option<std::sync::Arc<dyn LiveActivityBridge + Send + Sync>>>,
> = std::sync::OnceLock::new();

fn host_bridge_slot()
-> &'static std::sync::Mutex<Option<std::sync::Arc<dyn LiveActivityBridge + Send + Sync>>> {
    HOST_LIVE_ACTIVITY_BRIDGE.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_live_activity_bridge() -> Option<std::sync::Arc<dyn LiveActivityBridge + Send + Sync>> {
    let slot = host_bridge_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide native ActivityKit bridge.
///
/// Registering `None` disables Live Activities (for example when the user has
/// turned them off in Settings), causing subsequent calls to return
/// [`LiveActivityError::Unsupported`].
pub fn register_live_activity_bridge(
    bridge: Option<std::sync::Arc<dyn LiveActivityBridge + Send + Sync>>,
) {
    if let Ok(mut slot) = host_bridge_slot().lock() {
        *slot = bridge;
    }
}

/// Native Live Activity bridge that forwards to the registered host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeLiveActivityBridge;

impl LiveActivityBridge for NativeLiveActivityBridge {
    fn start(&self, payload: &LiveActivityPayload) -> Result<LiveActivityId, LiveActivityError> {
        payload.validate()?;
        host_live_activity_bridge().map_or(Err(LiveActivityError::Unsupported), |bridge| {
            bridge.start(payload)
        })
    }

    fn update(&self, id: &LiveActivityId, state_json: &str) -> Result<(), LiveActivityError> {
        validate_state_json(state_json)?;
        host_live_activity_bridge().map_or(Err(LiveActivityError::Unsupported), |bridge| {
            bridge.update(id, state_json)
        })
    }

    fn end(
        &self,
        id: &LiveActivityId,
        final_state_json: Option<&str>,
    ) -> Result<(), LiveActivityError> {
        if let Some(state) = final_state_json {
            validate_state_json(state)?;
        }
        host_live_activity_bridge().map_or(Err(LiveActivityError::Unsupported), |bridge| {
            bridge.end(id, final_state_json)
        })
    }
}

/// Tracks one Live Activity's lifecycle, including expiration handling.
#[derive(Clone, Debug, Default)]
pub struct LiveActivityManager {
    active_id: Option<LiveActivityId>,
    expires_at_ms: Option<u64>,
}

impl LiveActivityManager {
    /// Creates an empty manager.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            active_id: None,
            expires_at_ms: None,
        }
    }

    /// Returns the active activity identifier, if any.
    #[must_use]
    pub fn active_id(&self) -> Option<&LiveActivityId> {
        self.active_id.as_ref()
    }

    /// Starts a Live Activity, ending any tracked already-expired activity first.
    pub fn start(
        &mut self,
        bridge: &dyn LiveActivityBridge,
        payload: &LiveActivityPayload,
        now_ms: u64,
        ttl_ms: Option<u64>,
    ) -> Result<LiveActivityId, LiveActivityError> {
        payload.validate()?;
        if self.active_id.is_some() {
            self.expire_if_needed(bridge, now_ms)?;
        }
        if self.active_id.is_some() {
            return Err(LiveActivityError::Backend(
                "a live activity is already active".to_string(),
            ));
        }
        let id = bridge.start(payload)?;
        self.expires_at_ms = ttl_ms.map(|ttl| now_ms.saturating_add(ttl));
        self.active_id = Some(id.clone());
        Ok(id)
    }

    /// Updates the active Live Activity, failing with `Expired` once its TTL passed.
    pub fn update(
        &mut self,
        bridge: &dyn LiveActivityBridge,
        state_json: &str,
        now_ms: u64,
    ) -> Result<(), LiveActivityError> {
        validate_state_json(state_json)?;
        let Some(id) = self.active_id.clone() else {
            return Err(LiveActivityError::NotFound);
        };
        if self.is_expired(now_ms) {
            let _ = bridge.end(&id, Some(state_json));
            self.active_id = None;
            self.expires_at_ms = None;
            return Err(LiveActivityError::Expired);
        }
        bridge.update(&id, state_json)
    }

    /// Ends the active Live Activity and clears tracked state.
    pub fn end(
        &mut self,
        bridge: &dyn LiveActivityBridge,
        final_state_json: Option<&str>,
    ) -> Result<(), LiveActivityError> {
        let Some(id) = self.active_id.take() else {
            return Err(LiveActivityError::NotFound);
        };
        self.expires_at_ms = None;
        bridge.end(&id, final_state_json)
    }

    /// Ends the tracked activity if its TTL elapsed, returning whether it expired.
    pub fn expire_if_needed(
        &mut self,
        bridge: &dyn LiveActivityBridge,
        now_ms: u64,
    ) -> Result<bool, LiveActivityError> {
        if !self.is_expired(now_ms) {
            return Ok(false);
        }
        let Some(id) = self.active_id.take() else {
            self.expires_at_ms = None;
            return Ok(false);
        };
        self.expires_at_ms = None;
        bridge.end(&id, None)?;
        Ok(true)
    }

    fn is_expired(&self, now_ms: u64) -> bool {
        self.expires_at_ms.is_some_and(|expires| now_ms >= expires)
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

    #[test]
    fn payload_encodes_and_validates_json() {
        let payload = LiveActivityPayload {
            activity_type: "Timer".to_owned(),
            state_json: "{\"remaining\":60}".to_owned(),
        };
        let encoded = payload.encode().expect("valid payload");
        let value: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(value["activity_type"], "Timer");
        assert_eq!(value["state"]["remaining"], 60);

        let invalid = LiveActivityPayload {
            activity_type: "Timer".to_owned(),
            state_json: "not json".to_owned(),
        };
        assert!(matches!(
            invalid.validate(),
            Err(LiveActivityError::Backend(_))
        ));
        assert!(invalid.encode().is_err());
    }

    #[derive(Default)]
    struct FakeBridge {
        state: std::sync::Mutex<Vec<String>>,
        next_id: std::sync::atomic::AtomicU32,
        fail: std::sync::atomic::AtomicBool,
    }

    impl LiveActivityBridge for FakeBridge {
        fn start(
            &self,
            payload: &LiveActivityPayload,
        ) -> Result<LiveActivityId, LiveActivityError> {
            if self.fail.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(LiveActivityError::Unsupported);
            }
            let n = self
                .next_id
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            self.state.lock().unwrap().push(format!(
                "start:{}:{}",
                payload.activity_type, payload.state_json
            ));
            Ok(LiveActivityId(format!("act-{n}")))
        }

        fn update(&self, id: &LiveActivityId, state_json: &str) -> Result<(), LiveActivityError> {
            self.state
                .lock()
                .unwrap()
                .push(format!("update:{}:{state_json}", id.0));
            Ok(())
        }

        fn end(
            &self,
            id: &LiveActivityId,
            final_state_json: Option<&str>,
        ) -> Result<(), LiveActivityError> {
            self.state
                .lock()
                .unwrap()
                .push(format!("end:{}:{final_state_json:?}", id.0));
            Ok(())
        }
    }

    #[test]
    fn manager_runs_lifecycle_and_expires_activity() {
        let bridge = FakeBridge::default();
        let mut manager = LiveActivityManager::new();
        let payload = LiveActivityPayload {
            activity_type: "Timer".to_owned(),
            state_json: "{\"remaining\":60}".to_owned(),
        };
        let id = manager
            .start(&bridge, &payload, 1_000, Some(5_000))
            .expect("start");
        assert_eq!(id, LiveActivityId("act-1".to_owned()));
        assert!(manager.start(&bridge, &payload, 1_000, None).is_err());

        manager
            .update(&bridge, "{\"remaining\":59}", 2_000)
            .unwrap();
        assert!(manager.update(&bridge, "[]", 2_000).is_ok());

        // Expired activity end + update rejection.
        assert_eq!(
            manager.update(&bridge, "{\"remaining\":0}", 7_000),
            Err(LiveActivityError::Expired)
        );
        assert_eq!(manager.active_id(), None);
        assert_eq!(
            manager.update(&bridge, "{}", 7_001),
            Err(LiveActivityError::NotFound)
        );

        manager
            .start(&bridge, &payload, 8_000, Some(1_000))
            .unwrap();
        assert!(!manager.expire_if_needed(&bridge, 8_500).unwrap());
        assert!(manager.expire_if_needed(&bridge, 9_500).unwrap());
        assert!(manager.end(&bridge, None).unwrap_err().is_not_found());

        let log = bridge.state.lock().unwrap();
        assert_eq!(log[0], "start:Timer:{\"remaining\":60}");
        assert!(log.last().unwrap().starts_with("end:act-2:"));
    }

    #[test]
    fn disabled_and_unregistered_native_bridge_report_unsupported() {
        let payload = LiveActivityPayload {
            activity_type: "Timer".to_owned(),
            state_json: "{\"remaining\":60}".to_owned(),
        };
        register_live_activity_bridge(None);
        let native = NativeLiveActivityBridge;
        assert!(native.start(&payload).unwrap_err().is_unsupported());

        let bridge = std::sync::Arc::new(FakeBridge::default());
        register_live_activity_bridge(Some(
            bridge as std::sync::Arc<dyn LiveActivityBridge + Send + Sync>,
        ));
        let id = native.start(&payload).expect("registered bridge");
        assert_eq!(id.0, "act-1");
        native.update(&id, "{\"remaining\":30}").unwrap();
        native.end(&id, Some("{\"remaining\":0}")).unwrap();
        // Host validation still rejects malformed JSON before dispatch.
        assert!(matches!(
            native.update(&id, "not json"),
            Err(LiveActivityError::Backend(_))
        ));
        register_live_activity_bridge(None);
        assert!(native.start(&payload).unwrap_err().is_unsupported());
    }
}

#[cfg(test)]
mod host_callback_tests {
    use super::*;

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct ClearingLiveActivityBridge;

    impl LiveActivityBridge for ClearingLiveActivityBridge {
        fn start(
            &self,
            _payload: &LiveActivityPayload,
        ) -> Result<LiveActivityId, LiveActivityError> {
            register_live_activity_bridge(None);
            Ok(LiveActivityId("act-reentrant".to_owned()))
        }

        fn update(&self, _id: &LiveActivityId, _state_json: &str) -> Result<(), LiveActivityError> {
            Ok(())
        }

        fn end(
            &self,
            _id: &LiveActivityId,
            _final_state_json: Option<&str>,
        ) -> Result<(), LiveActivityError> {
            Ok(())
        }
    }

    #[test]
    fn host_bridge_can_unregister_during_start_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        register_live_activity_bridge(Some(std::sync::Arc::new(ClearingLiveActivityBridge)));
        let native = NativeLiveActivityBridge;
        let payload = LiveActivityPayload {
            activity_type: "Timer".to_owned(),
            state_json: "{\"remaining\":60}".to_owned(),
        };
        assert_eq!(
            native.start(&payload),
            Ok(LiveActivityId("act-reentrant".to_owned()))
        );
        assert!(native.start(&payload).unwrap_err().is_unsupported());
        register_live_activity_bridge(None);
    }
}
