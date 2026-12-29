//! Audio output route change notification model (#935).
//!
//! Mirrors iOS `AVAudioSession.routeChangeNotification` and Android
//! `ACTION_AUDIO_BECOMING_NOISY` / `AudioDeviceCallback` so media players and
//! call apps can auto-pause when headphones or Bluetooth disconnect.

use std::sync::atomic::{AtomicU8, Ordering};

/// Active audio output route classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioOutputRoute {
    /// Built-in speaker or earpiece.
    #[default]
    Speaker,
    /// Wired headphones / headset jack / USB audio.
    WiredHeadphones,
    /// Bluetooth A2DP / HFP / LE Audio device.
    Bluetooth,
    /// External HDMI / DisplayPort / AirPlay / Cast sink.
    External,
}

impl AudioOutputRoute {
    /// Returns `true` for personal/private outputs (`WiredHeadphones` or `Bluetooth`).
    #[must_use]
    pub const fn is_private(self) -> bool {
        matches!(self, Self::WiredHeadphones | Self::Bluetooth)
    }
}

/// Structured change event emitted when the audio output route switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioRouteChange {
    pub previous: AudioOutputRoute,
    pub current: AudioOutputRoute,
}

impl AudioRouteChange {
    /// Returns `true` when the route actually changed.
    #[must_use]
    pub const fn did_change(self) -> bool {
        !matches!(
            (self.previous, self.current),
            (AudioOutputRoute::Speaker, AudioOutputRoute::Speaker)
                | (
                    AudioOutputRoute::WiredHeadphones,
                    AudioOutputRoute::WiredHeadphones
                )
                | (AudioOutputRoute::Bluetooth, AudioOutputRoute::Bluetooth)
                | (AudioOutputRoute::External, AudioOutputRoute::External)
        )
    }

    /// Returns `true` when audio switched from personal/private output
    /// (`WiredHeadphones` or `Bluetooth`) to `Speaker`, signaling apps to pause.
    pub const fn became_noisy(self) -> bool {
        self.previous.is_private() && matches!(self.current, AudioOutputRoute::Speaker)
    }
}

/// Stateful tracker that emits [`AudioRouteChange`] only when the route changes.
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioRouteTracker {
    current: AudioOutputRoute,
}

impl AudioRouteTracker {
    /// Creates a new tracker initialized with `initial`.
    #[must_use]
    pub const fn new(initial: AudioOutputRoute) -> Self {
        Self { current: initial }
    }

    /// Returns the last observed audio output route.
    #[must_use]
    pub const fn current(&self) -> AudioOutputRoute {
        self.current
    }

    /// Updates the route and returns a change event only if it transitioned.
    pub fn update(&mut self, next: AudioOutputRoute) -> Option<AudioRouteChange> {
        if self.current == next {
            return None;
        }
        let change = AudioRouteChange {
            previous: self.current,
            current: next,
        };
        self.current = next;
        Some(change)
    }

    /// Polls `backend` and returns a change event when the route differs.
    pub fn poll(&mut self, backend: &dyn AudioRouteBackend) -> Option<AudioRouteChange> {
        let next = backend.current_route()?;
        self.update(next)
    }

    /// Polls the native route reported by the host audio subsystem.
    pub fn poll_native(&mut self) -> Option<AudioRouteChange> {
        self.poll(&NativeAudioRouteBackend)
    }
}

const ROUTE_UNKNOWN: u8 = 0xFF;
const ROUTE_SPEAKER: u8 = 0;
const ROUTE_WIRED: u8 = 1;
const ROUTE_BLUETOOTH: u8 = 2;
const ROUTE_EXTERNAL: u8 = 3;

static HOST_AUDIO_ROUTE: AtomicU8 = AtomicU8::new(ROUTE_UNKNOWN);

/// Reports the current audio output route from a host lifecycle callback
/// (`AVAudioSession.routeChangeNotification`, `ACTION_AUDIO_BECOMING_NOISY`,
/// PipeWire/PulseAudio device callbacks, or CoreAudio default-device changes).
pub fn report_audio_output_route(route: AudioOutputRoute) {
    let raw = match route {
        AudioOutputRoute::Speaker => ROUTE_SPEAKER,
        AudioOutputRoute::WiredHeadphones => ROUTE_WIRED,
        AudioOutputRoute::Bluetooth => ROUTE_BLUETOOTH,
        AudioOutputRoute::External => ROUTE_EXTERNAL,
    };
    HOST_AUDIO_ROUTE.store(raw, Ordering::Release);
}

/// Host backend contract for querying the current audio output route.
pub trait AudioRouteBackend {
    /// Returns the current output route, or `None` when unsupported.
    fn current_route(&self) -> Option<AudioOutputRoute>;
}

/// Default no-op route backend for hosts with no route observer.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAudioRouteBackend;

impl AudioRouteBackend for NoopAudioRouteBackend {
    fn current_route(&self) -> Option<AudioOutputRoute> {
        None
    }
}

/// Native route backend backed by the host-reported route.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeAudioRouteBackend;

impl AudioRouteBackend for NativeAudioRouteBackend {
    fn current_route(&self) -> Option<AudioOutputRoute> {
        match HOST_AUDIO_ROUTE.load(Ordering::Acquire) {
            ROUTE_SPEAKER => Some(AudioOutputRoute::Speaker),
            ROUTE_WIRED => Some(AudioOutputRoute::WiredHeadphones),
            ROUTE_BLUETOOTH => Some(AudioOutputRoute::Bluetooth),
            ROUTE_EXTERNAL => Some(AudioOutputRoute::External),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_noisy_speaker_fallback_on_disconnect() {
        let bt_unplug = AudioRouteChange {
            previous: AudioOutputRoute::Bluetooth,
            current: AudioOutputRoute::Speaker,
        };
        assert!(bt_unplug.did_change());
        assert!(bt_unplug.became_noisy());

        let wired_unplug = AudioRouteChange {
            previous: AudioOutputRoute::WiredHeadphones,
            current: AudioOutputRoute::Speaker,
        };
        assert!(wired_unplug.became_noisy());

        let bt_connect = AudioRouteChange {
            previous: AudioOutputRoute::Speaker,
            current: AudioOutputRoute::Bluetooth,
        };
        assert!(!bt_connect.became_noisy());

        let mut tracker = AudioRouteTracker::new(AudioOutputRoute::Bluetooth);
        assert_eq!(tracker.update(AudioOutputRoute::Bluetooth), None);
        let ev = tracker
            .update(AudioOutputRoute::Speaker)
            .expect("should emit disconnect event");
        assert!(ev.became_noisy());
        assert_eq!(tracker.current(), AudioOutputRoute::Speaker);
    }

    #[test]
    fn polls_host_reported_routes_and_reports_unsupported() {
        use std::sync::Mutex;
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        HOST_AUDIO_ROUTE.store(ROUTE_UNKNOWN, Ordering::Release);
        assert_eq!(NoopAudioRouteBackend.current_route(), None);
        assert_eq!(NativeAudioRouteBackend.current_route(), None);

        let mut tracker = AudioRouteTracker::new(AudioOutputRoute::Speaker);
        assert_eq!(tracker.poll(&NoopAudioRouteBackend), None);
        assert_eq!(tracker.poll_native(), None);

        report_audio_output_route(AudioOutputRoute::Bluetooth);
        let ev = tracker.poll_native().expect("bluetooth route change");
        assert_eq!(ev.current, AudioOutputRoute::Bluetooth);
        assert!(!ev.became_noisy());
        assert_eq!(tracker.poll_native(), None);

        report_audio_output_route(AudioOutputRoute::Bluetooth);
        report_audio_output_route(AudioOutputRoute::WiredHeadphones);
        let ev = tracker.poll_native().expect("headphone reconnect");
        assert!(ev.did_change());
        report_audio_output_route(AudioOutputRoute::Speaker);
        let ev = tracker.poll_native().expect("headphone disconnect");
        assert!(ev.became_noisy());
        HOST_AUDIO_ROUTE.store(ROUTE_UNKNOWN, Ordering::Release);
    }
}
