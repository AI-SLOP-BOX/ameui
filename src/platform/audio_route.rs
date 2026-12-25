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

/// Structured change event emitted when the audio output route switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioRouteChange {
    pub previous: AudioOutputRoute,
    pub current: AudioOutputRoute,
}

impl AudioRouteChange {
    /// Returns `true` when audio switched from personal/private output
    /// (`WiredHeadphones` or `Bluetooth`) to `Speaker`, signaling apps to pause.
    pub const fn became_noisy(self) -> bool {
        matches!(
            (self.previous, self.current),
            (
                AudioOutputRoute::WiredHeadphones | AudioOutputRoute::Bluetooth,
                AudioOutputRoute::Speaker
            )
        )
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
    }
}
