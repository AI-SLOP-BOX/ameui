//! Thin WebRTC media engine plugin contract (`ameui-webrtc` split) (#2647).
//!
//! This module defines only the signaling/lifecycle boundary so a heavy
//! WebRTC implementation (hardware H.264/VP8 encoders and OS network stacks)
//! can live in a separate plugin crate without bloating the core.
//!
//! Hardware acceleration policy:
//! - iOS / Android: platform hardware codecs via VideoToolbox / MediaCodec when
//!   the host plugin enables them.
//! - Desktop (macOS / Windows / Linux): VideoToolbox / Media Foundation /
//!   VA-API through the plugin; the core only passes configuration hints.
//! - Web: `RTCPeerConnection` in the browser host; no native codecs in core.
//!
//! The lifecycle intentionally stays disjoint from `video_player`, `camera`,
//! and `audio_session`: the plugin owns device capture and encoding, while the
//! app supplies and receives [`MediaStream`] handles.

/// Peer connection lifecycle state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PeerConnectionState {
    #[default]
    New,
    Connecting,
    Connected,
    Disconnected,
    Failed,
    Closed,
}

/// Codec preference passed to the media engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecPreference {
    Automatic,
    HardwarePreferred,
    SoftwareOnly,
}

/// Peer connection configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerConnectionConfig {
    pub ice_servers: Vec<String>,
    pub codec_preference: CodecPreference,
    pub audio_only: bool,
}

impl Default for PeerConnectionConfig {
    fn default() -> Self {
        Self {
            ice_servers: Vec::new(),
            codec_preference: CodecPreference::Automatic,
            audio_only: false,
        }
    }
}

/// Local/remote SDP offer or answer exchanged with the signaling transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionDescription {
    pub sdp: String,
    pub is_offer: bool,
}

/// Trickle ICE candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IceCandidate {
    pub candidate: String,
    pub mid: String,
}

/// Signaling channel between app and media engine.
pub trait SignalingTransport {
    fn send_description(&self, description: &SessionDescription) -> Result<(), String>;
    fn send_candidate(&self, candidate: &IceCandidate) -> Result<(), String>;
}

/// One negotiated media stream.
pub trait MediaStream {
    fn id(&self) -> &str;
    fn video_tracks(&self) -> usize;
    fn audio_tracks(&self) -> usize;
    fn close(&self);
}

/// Renders decoded video frames for a stream.
pub trait VideoRenderer {
    fn attach_stream(&self, stream_id: &str) -> Result<(), String>;
    fn set_enabled(&self, enabled: bool);
    fn close(&self);
}

/// Reliable/ordered data channel associated with a peer connection.
pub trait DataChannel {
    fn label(&self) -> &str;
    fn send(&self, payload: &[u8]) -> Result<(), String>;
    fn close(&self);
}

/// A peer connection owned by the WebRTC plugin.
pub trait PeerConnection {
    fn state(&self) -> PeerConnectionState;
    fn create_offer(&self) -> Result<SessionDescription, String>;
    fn create_answer(&self) -> Result<SessionDescription, String>;
    fn set_remote_description(&self, description: &SessionDescription) -> Result<(), String>;
    fn add_ice_candidate(&self, candidate: &IceCandidate) -> Result<(), String>;
    fn create_data_channel(&self, label: &str) -> Result<Box<dyn DataChannel>, String>;
    fn close(&self);
}

/// Plugin factory that creates peer connections with hardware policy applied.
pub trait WebRtcEngine {
    fn create_peer_connection(
        &self,
        config: &PeerConnectionConfig,
    ) -> Result<Box<dyn PeerConnection>, String>;
    fn supports_hardware_acceleration(&self) -> bool;
}

/// Validates a peer connection configuration before handing it to an engine.
pub fn validate_peer_connection_config(config: &PeerConnectionConfig) -> Result<(), String> {
    if config.ice_servers.len() > 16 {
        return Err("at most 16 ICE servers are supported".to_string());
    }
    for server in &config.ice_servers {
        if server.trim().is_empty() || server.len() > 512 || server.chars().any(char::is_control) {
            return Err("ICE server URL is invalid".to_string());
        }
    }
    Ok(())
}

/// Default no-op engine reporting an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWebRtcEngine;

impl WebRtcEngine for NoopWebRtcEngine {
    fn create_peer_connection(
        &self,
        config: &PeerConnectionConfig,
    ) -> Result<Box<dyn PeerConnection>, String> {
        validate_peer_connection_config(config)?;
        Err("WebRTC media engine plugin is not installed".to_string())
    }
    fn supports_hardware_acceleration(&self) -> bool {
        false
    }
}

/// In-process mock engine used by tests and host integration harnesses.
#[derive(Clone, Copy, Debug, Default)]
pub struct MockWebRtcEngine;

/// Mock peer connection tracking lifecycle transitions.
pub struct MockPeerConnection {
    offer_count: std::sync::atomic::AtomicUsize,
    closed: std::sync::atomic::AtomicBool,
    config: PeerConnectionConfig,
}

impl PeerConnection for MockPeerConnection {
    fn state(&self) -> PeerConnectionState {
        if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
            PeerConnectionState::Closed
        } else if self.offer_count.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            PeerConnectionState::Connecting
        } else {
            PeerConnectionState::New
        }
    }

    fn create_offer(&self) -> Result<SessionDescription, String> {
        self.offer_count
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(SessionDescription {
            sdp: format!("v=0 mock-offer audio_only={}", self.config.audio_only),
            is_offer: true,
        })
    }

    fn create_answer(&self) -> Result<SessionDescription, String> {
        Ok(SessionDescription {
            sdp: "v=0 mock-answer".to_string(),
            is_offer: false,
        })
    }

    fn set_remote_description(&self, description: &SessionDescription) -> Result<(), String> {
        if description.sdp.trim().is_empty() {
            return Err("remote SDP must not be empty".to_string());
        }
        Ok(())
    }

    fn add_ice_candidate(&self, candidate: &IceCandidate) -> Result<(), String> {
        if candidate.candidate.trim().is_empty() {
            return Err("ICE candidate must not be empty".to_string());
        }
        Ok(())
    }

    fn create_data_channel(&self, label: &str) -> Result<Box<dyn DataChannel>, String> {
        if label.trim().is_empty() || label.len() > 64 {
            return Err("data channel label must be 1-64 bytes".to_string());
        }
        Ok(Box::new(MockDataChannel {
            label: label.to_string(),
            closed: std::sync::atomic::AtomicBool::new(false),
        }))
    }

    fn close(&self) {
        self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Mock data channel recording sent payloads.
pub struct MockDataChannel {
    label: String,
    closed: std::sync::atomic::AtomicBool,
}

impl DataChannel for MockDataChannel {
    fn label(&self) -> &str {
        &self.label
    }
    fn send(&self, payload: &[u8]) -> Result<(), String> {
        if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("data channel is closed".to_string());
        }
        if payload.len() > 64 * 1024 {
            return Err("data channel payload exceeds 64 KiB".to_string());
        }
        Ok(())
    }
    fn close(&self) {
        self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl WebRtcEngine for MockWebRtcEngine {
    fn create_peer_connection(
        &self,
        config: &PeerConnectionConfig,
    ) -> Result<Box<dyn PeerConnection>, String> {
        validate_peer_connection_config(config)?;
        Ok(Box::new(MockPeerConnection {
            offer_count: std::sync::atomic::AtomicUsize::new(0),
            closed: std::sync::atomic::AtomicBool::new(false),
            config: config.clone(),
        }))
    }
    fn supports_hardware_acceleration(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_configs_and_noop_engine_is_honest() {
        assert!(validate_peer_connection_config(&PeerConnectionConfig::default()).is_ok());
        let bad = PeerConnectionConfig {
            ice_servers: vec!["bad\nserver".into()],
            ..Default::default()
        };
        assert!(validate_peer_connection_config(&bad).is_err());
        assert!(
            NoopWebRtcEngine
                .create_peer_connection(&PeerConnectionConfig::default())
                .is_err()
        );
        assert!(!NoopWebRtcEngine.supports_hardware_acceleration());
    }

    #[test]
    fn mock_engine_drives_connection_lifecycle() {
        let config = PeerConnectionConfig {
            ice_servers: vec!["stun:stun.example.com".into()],
            codec_preference: CodecPreference::HardwarePreferred,
            audio_only: false,
        };
        let engine = MockWebRtcEngine;
        let pc = engine.create_peer_connection(&config).unwrap();
        assert_eq!(pc.state(), PeerConnectionState::New);
        let offer = pc.create_offer().unwrap();
        assert!(offer.is_offer);
        assert_eq!(pc.state(), PeerConnectionState::Connecting);
        assert!(
            pc.set_remote_description(&SessionDescription {
                sdp: String::new(),
                is_offer: false
            })
            .is_err()
        );
        pc.add_ice_candidate(&IceCandidate {
            candidate: "candidate:1".into(),
            mid: "0".into(),
        })
        .unwrap();
        let channel = pc.create_data_channel("chat").unwrap();
        assert_eq!(channel.label(), "chat");
        channel.send(b"hello").unwrap();
        assert!(pc.create_data_channel("").is_err());
        channel.close();
        assert!(channel.send(b"x").is_err());
        pc.close();
        assert_eq!(pc.state(), PeerConnectionState::Closed);
    }
}
