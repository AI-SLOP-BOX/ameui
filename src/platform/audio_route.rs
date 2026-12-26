//! Audio output route change notification model (#935).
//!
//! Mirrors iOS `AVAudioSession.routeChangeNotification` and Android
//! `ACTION_AUDIO_BECOMING_NOISY` / `AudioDeviceCallback` so media players and
//! call apps can auto-pause when headphones or Bluetooth disconnect.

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
}
