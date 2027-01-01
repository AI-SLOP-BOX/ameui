//! Opt-in remote DevTools protocol for tree inspection and frame profiling
//! (#2663).
//!
//! The protocol is a local-only JSON-over-WebSocket diagnostic channel:
//! authentication tokens and loopback binds are mandatory, and the server is
//! disabled by default in release builds. It exposes the widget tree, layout
//! bounds, binding state, rebuild counters, frame timing (layout / paint /
//! raster), and Chrome Trace export compatible with `amec trace`.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Default loopback port for the opt-in DevTools WebSocket.
pub const DEFAULT_DEVTOOLS_PORT: u16 = 9229;

/// Maximum number of frame timing records retained in memory.
pub const MAX_FRAME_HISTORY: usize = 1024;

/// Configuration for the DevTools endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevToolsConfig {
    /// Whether the endpoint accepts connections.
    pub enabled: bool,
    /// Bind address; must be a loopback address (`127.0.0.1` or `[::1]`).
    pub bind_addr: String,
    /// Shared authentication token required in the first request.
    pub auth_token: String,
}

impl DevToolsConfig {
    /// Returns the release default: status for this build.
    ///
    /// Debug builds default to enabled on localhost; release builds default to
    /// disabled unless the host explicitly opts in.
    #[must_use]
    pub fn default_for_build() -> Self {
        Self {
            enabled: cfg!(debug_assertions),
            bind_addr: format!("127.0.0.1:{DEFAULT_DEVTOOLS_PORT}"),
            auth_token: generate_auth_token(),
        }
    }

    /// Creates a disabled configuration bound to localhost.
    #[must_use]
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            bind_addr: format!("127.0.0.1:{DEFAULT_DEVTOOLS_PORT}"),
            auth_token: generate_auth_token(),
        }
    }

    /// Validates configuration before binding or accepting clients.
    pub fn validate(&self) -> Result<(), String> {
        if !self.enabled {
            return Ok(());
        }
        if self.auth_token.trim().len() < 16 {
            return Err("devtools auth_token must be at least 16 characters".into());
        }
        let loopback = self
            .bind_addr
            .parse::<std::net::SocketAddr>()
            .map(|addr| addr.ip().is_loopback())
            .unwrap_or_else(|_| {
                self.bind_addr.split_once(':').is_some_and(|(host, port)| {
                    host == "localhost"
                        && !port.is_empty()
                        && port.chars().all(|c| c.is_ascii_digit())
                        && port.parse::<u16>().is_ok()
                })
            });
        if !loopback {
            return Err(format!(
                "devtools must bind to a loopback address and port, got `{}`",
                self.bind_addr
            ));
        }
        Ok(())
    }

    /// Returns the `ws://` URL advertised to local tooling.
    #[must_use]
    pub fn websocket_url(&self) -> String {
        format!("ws://{}/devtools", self.bind_addr)
    }
}

/// Generates a random 32-hex-character authentication token.
///
/// Returns an error instead of falling back to a predictable token when the OS
/// CSPRNG is unavailable.
pub fn try_generate_auth_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|error| format!("could not generate devtools auth_token: {error}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Generates a random 32-hex-character authentication token, or an empty
/// string when the OS CSPRNG is unavailable (which `validate` rejects).
#[must_use]
pub fn generate_auth_token() -> String {
    try_generate_auth_token().unwrap_or_default()
}

/// Frame timing sample recorded by the host renderer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameTiming {
    pub frame: u64,
    pub layout_us: u64,
    pub paint_us: u64,
    pub raster_us: u64,
}

/// Requests accepted by the DevTools protocol.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DevToolsRequest {
    Auth { token: String },
    InspectTree,
    LayoutBounds,
    State,
    RebuildCounts,
    FrameTimeline,
    ExportTrace,
    Ping,
}

/// Responses emitted by the DevTools protocol.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DevToolsResponse {
    AuthOk { protocol_version: u32 },
    AuthFailed,
    Tree { tree_json: String },
    LayoutBounds { bounds_json: String },
    State { state_json: String },
    RebuildCounts { rebuilds: u64, frames: u64 },
    FrameTimeline { frames: Vec<FrameTiming> },
    Trace { trace_json: String },
    Pong,
    Error { message: String },
}

/// One Chrome Trace complete (`X`) event compatible with `amec trace`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChromeTraceEvent {
    pub name: String,
    pub cat: String,
    pub ph: String,
    pub ts: u64,
    pub dur: u64,
    pub pid: u32,
    pub tid: u32,
}

/// Stateful DevTools session for one host runtime.
pub struct DevToolsSession {
    config: DevToolsConfig,
    authenticated: bool,
    rebuilds: u64,
    frames: VecDeque<FrameTiming>,
    next_frame: u64,
}

impl DevToolsSession {
    /// Creates a session for `config`.
    pub fn new(config: DevToolsConfig) -> Result<Self, String> {
        config.validate()?;
        Ok(Self {
            config,
            authenticated: false,
            rebuilds: 0,
            frames: VecDeque::new(),
            next_frame: 1,
        })
    }

    /// Returns the session configuration.
    #[must_use]
    pub fn config(&self) -> &DevToolsConfig {
        &self.config
    }

    /// Returns whether the client has authenticated.
    #[must_use]
    pub const fn is_authenticated(&self) -> bool {
        self.authenticated
    }

    /// Constant-time-ish token comparison to avoid byte-by-byte early exits.
    fn token_matches(&self, candidate: &str) -> bool {
        let expected = self.config.auth_token.as_bytes();
        let actual = candidate.as_bytes();
        if expected.len() != actual.len() {
            return false;
        }
        let mut diff = 0u8;
        for (a, b) in expected.iter().zip(actual) {
            diff |= a ^ b;
        }
        diff == 0
    }

    /// Records a completed frame and returns its sequence number.
    pub fn record_frame(&mut self, layout_us: u64, paint_us: u64, raster_us: u64) -> u64 {
        let frame = self.next_frame;
        self.next_frame += 1;
        if self.frames.len() == MAX_FRAME_HISTORY {
            self.frames.pop_front();
        }
        self.frames.push_back(FrameTiming {
            frame,
            layout_us,
            paint_us,
            raster_us,
        });
        frame
    }

    /// Increments the rebuild counter.
    pub fn record_rebuild(&mut self) {
        self.rebuilds += 1;
    }

    /// Handles a protocol request. Auth must precede inspection requests.
    pub fn handle(
        &mut self,
        request: DevToolsRequest,
        tree_json: &str,
        bounds_json: &str,
        state_json: &str,
    ) -> DevToolsResponse {
        if let DevToolsRequest::Auth { token } = &request {
            if !self.config.enabled {
                return DevToolsResponse::AuthFailed;
            }
            if self.token_matches(token) {
                self.authenticated = true;
                return DevToolsResponse::AuthOk {
                    protocol_version: 1,
                };
            }
            return DevToolsResponse::AuthFailed;
        }
        if !self.config.enabled || !self.authenticated {
            return DevToolsResponse::Error {
                message: "authentication required".into(),
            };
        }
        match request {
            DevToolsRequest::Auth { .. } => unreachable!(),
            DevToolsRequest::InspectTree => DevToolsResponse::Tree {
                tree_json: tree_json.to_string(),
            },
            DevToolsRequest::LayoutBounds => DevToolsResponse::LayoutBounds {
                bounds_json: bounds_json.to_string(),
            },
            DevToolsRequest::State => DevToolsResponse::State {
                state_json: state_json.to_string(),
            },
            DevToolsRequest::RebuildCounts => DevToolsResponse::RebuildCounts {
                rebuilds: self.rebuilds,
                frames: self.next_frame.saturating_sub(1),
            },
            DevToolsRequest::FrameTimeline => DevToolsResponse::FrameTimeline {
                frames: self.frames.iter().cloned().collect(),
            },
            DevToolsRequest::ExportTrace => DevToolsResponse::Trace {
                trace_json: self.chrome_trace_json(),
            },
            DevToolsRequest::Ping => DevToolsResponse::Pong,
        }
    }

    /// Exports recorded frames as a Chrome Trace (`amec trace` compatible)
    /// JSON event array.
    #[must_use]
    pub fn chrome_trace_json(&self) -> String {
        let mut events = Vec::new();
        for frame in &self.frames {
            let base = frame.frame.saturating_sub(1).saturating_mul(1000);
            let paint_offset = frame.layout_us;
            let raster_offset = frame.layout_us.saturating_add(frame.paint_us);
            for (name, dur, offset) in [
                ("layout", frame.layout_us, 0),
                ("paint", frame.paint_us, paint_offset),
                ("raster", frame.raster_us, raster_offset),
            ] {
                events.push(ChromeTraceEvent {
                    name: name.to_string(),
                    cat: "ameui.frame".to_string(),
                    ph: "X".to_string(),
                    ts: base.saturating_add(offset),
                    dur: dur.max(1),
                    pid: 1,
                    tid: 1,
                });
            }
        }
        serde_json::to_string(&events).unwrap_or_else(|_| "[]".to_string())
    }
}

/// Returns whether the DevTools endpoint is enabled by default in this build.
#[must_use]
pub const fn devtools_enabled_by_default() -> bool {
    cfg!(debug_assertions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_builds_disable_devtools_by_default() {
        assert_eq!(devtools_enabled_by_default(), cfg!(debug_assertions));
        let config = DevToolsConfig::default_for_build();
        assert_eq!(config.enabled, cfg!(debug_assertions));
        assert!(config.bind_addr.starts_with("127.0.0.1:"));
        assert!(config.auth_token.len() >= 16);
        if !cfg!(debug_assertions) {
            let mut session = DevToolsSession::new(config).unwrap();
            assert_eq!(
                session.handle(DevToolsRequest::InspectTree, "{}", "{}", "{}"),
                DevToolsResponse::Error {
                    message: "authentication required".into()
                }
            );
        }
    }

    #[test]
    fn validates_loopback_bind_and_token_length() {
        assert!(DevToolsConfig::disabled().validate().is_ok());
        let mut config = DevToolsConfig {
            enabled: true,
            bind_addr: "0.0.0.0:9229".into(),
            auth_token: "0123456789abcdef".into(),
        };
        assert!(config.validate().is_err());
        config.bind_addr = "[::1]:9229".into();
        assert!(config.validate().is_ok());
        config.bind_addr = "localhost:9229".into();
        assert!(config.validate().is_ok());
        for invalid in [
            "127.0.0.1",
            "127.0.0.1:notaport",
            "127.0.0.1:9229@evil.com",
            "127.0.0.1:9229 ",
            " localhost:9229",
            "localhost:9229@evil.com",
            "localhost",
        ] {
            config.bind_addr = invalid.into();
            assert!(
                config.validate().is_err(),
                "invalid bind_addr `{invalid}` must be rejected"
            );
        }
        config.bind_addr = "127.0.0.1:9229".into();
        config.auth_token = "short".into();
        assert!(config.validate().is_err());
        assert!(
            DevToolsConfig::disabled()
                .websocket_url()
                .contains("127.0.0.1")
        );
        let token = try_generate_auth_token().unwrap();
        assert_eq!(token.len(), 32);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn requires_authentication_before_inspection() {
        let mut config = DevToolsConfig::default_for_build();
        config.enabled = true;
        let token = config.auth_token.clone();
        let mut session = DevToolsSession::new(config).unwrap();
        assert!(matches!(
            session.handle(DevToolsRequest::InspectTree, "{}", "{}", "{}"),
            DevToolsResponse::Error { .. }
        ));
        assert_eq!(
            session.handle(
                DevToolsRequest::Auth {
                    token: "wrong-token-value".into()
                },
                "{}",
                "{}",
                "{}"
            ),
            DevToolsResponse::AuthFailed
        );
        assert!(!session.is_authenticated());
        assert!(matches!(
            session.handle(
                DevToolsRequest::Auth {
                    token: token.clone()
                },
                "{}",
                "{}",
                "{}"
            ),
            DevToolsResponse::AuthOk {
                protocol_version: 1
            }
        ));
        assert!(session.is_authenticated());
        assert_eq!(
            session.handle(
                DevToolsRequest::InspectTree,
                r#"{"root":{}}"#,
                r#"[0,0,10,10]"#,
                r#"{"tab":1}"#
            ),
            DevToolsResponse::Tree {
                tree_json: r#"{"root":{}}"#.into()
            }
        );
        assert_eq!(
            session.handle(DevToolsRequest::LayoutBounds, "", "[]", ""),
            DevToolsResponse::LayoutBounds {
                bounds_json: "[]".into()
            }
        );
        assert_eq!(
            session.handle(DevToolsRequest::State, "", "", r#"{"tab":1}"#),
            DevToolsResponse::State {
                state_json: r#"{"tab":1}"#.into()
            }
        );
    }

    #[test]
    fn records_frames_and_exports_chrome_trace() {
        let mut config = DevToolsConfig::default_for_build();
        config.enabled = true;
        let token = config.auth_token.clone();
        let mut session = DevToolsSession::new(config).unwrap();
        session.handle(DevToolsRequest::Auth { token }, "{}", "{}", "{}");
        assert_eq!(session.record_frame(100, 200, 300), 1);
        assert_eq!(session.record_frame(50, 60, 70), 2);
        session.record_rebuild();
        session.record_rebuild();
        assert_eq!(
            session.handle(DevToolsRequest::RebuildCounts, "", "", ""),
            DevToolsResponse::RebuildCounts {
                rebuilds: 2,
                frames: 2
            }
        );
        match session.handle(DevToolsRequest::FrameTimeline, "", "", "") {
            DevToolsResponse::FrameTimeline { frames } => {
                assert_eq!(frames.len(), 2);
                assert_eq!(frames[1].paint_us, 60);
            }
            other => panic!("unexpected response: {other:?}"),
        }
        let trace_json = match session.handle(DevToolsRequest::ExportTrace, "", "", "") {
            DevToolsResponse::Trace { trace_json } => trace_json,
            other => panic!("unexpected response: {other:?}"),
        };
        let events: Vec<ChromeTraceEvent> = serde_json::from_str(&trace_json).unwrap();
        assert_eq!(events.len(), 6);
        assert_eq!(events[0].name, "layout");
        assert_eq!(events[0].ph, "X");
        assert_eq!(events[2].name, "raster");
        assert_eq!(events[5].dur, 70);
        assert!(events.iter().all(|e| e.cat == "ameui.frame"));
        assert_eq!(
            session.handle(DevToolsRequest::Ping, "", "", ""),
            DevToolsResponse::Pong
        );
    }

    #[test]
    fn extreme_frame_timings_export_without_overflowing() {
        let mut config = DevToolsConfig::default_for_build();
        config.enabled = true;
        let mut session = DevToolsSession::new(config).unwrap();
        session.record_frame(u64::MAX, 10, 10);
        session.record_frame(u64::MAX, u64::MAX, u64::MAX);
        let trace_json = session.chrome_trace_json();
        let events: Vec<ChromeTraceEvent> = serde_json::from_str(&trace_json).unwrap();
        assert_eq!(events.len(), 6);
        assert_eq!(events[1].ts, u64::MAX);
        assert_eq!(events[2].ts, u64::MAX);
    }

    #[test]
    fn frame_history_is_bounded() {
        let mut config = DevToolsConfig::default_for_build();
        config.enabled = true;
        let mut session = DevToolsSession::new(config).unwrap();
        for _ in 0..(MAX_FRAME_HISTORY + 10) {
            session.record_frame(1, 1, 1);
        }
        match session.handle(DevToolsRequest::FrameTimeline, "", "", "") {
            DevToolsResponse::Error { .. } => {}
            // Unauthenticated sessions are rejected; authenticate first.
            _ => {}
        }
        let token = session.config().auth_token.clone();
        session.handle(DevToolsRequest::Auth { token }, "", "", "");
        match session.handle(DevToolsRequest::FrameTimeline, "", "", "") {
            DevToolsResponse::FrameTimeline { frames } => {
                assert_eq!(frames.len(), MAX_FRAME_HISTORY)
            }
            other => panic!("unexpected response: {other:?}"),
        }
    }
}
