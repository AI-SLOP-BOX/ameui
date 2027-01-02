//! Audio session / audio focus contract (`AVAudioSession` / `AudioFocus`) (#867).

#![warn(clippy::undocumented_unsafe_blocks)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioSessionCategory {
    #[default]
    Ambient,
    Playback,
    PlayAndRecord,
}

impl AudioSessionCategory {
    /// Returns `true` when this category activates microphone recording input.
    #[must_use]
    pub const fn allows_recording(self) -> bool {
        matches!(self, Self::PlayAndRecord)
    }

    /// Canonical lowercase identifier for diagnostics and serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ambient => "ambient",
            Self::Playback => "playback",
            Self::PlayAndRecord => "play_and_record",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFocusEvent {
    Gained,
    Lost,
    LostTransient,
    Duck,
}

impl AudioFocusEvent {
    /// Returns `true` when active playback should pause.
    #[must_use]
    pub const fn should_pause(self) -> bool {
        matches!(self, Self::Lost | Self::LostTransient)
    }

    /// Returns `true` when active playback should lower its volume temporarily.
    #[must_use]
    pub const fn should_duck(self) -> bool {
        matches!(self, Self::Duck)
    }
}

pub trait AudioSessionBackend {
    fn set_category(&self, category: AudioSessionCategory) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAudioSessionBackend;

impl AudioSessionBackend for NoopAudioSessionBackend {
    fn set_category(&self, _category: AudioSessionCategory) -> Result<(), String> {
        Ok(())
    }
}

pub fn set_audio_session_category_with(
    category: AudioSessionCategory,
    backend: &dyn AudioSessionBackend,
) -> Result<(), String> {
    backend.set_category(category)
}

/// Native audio-session backend.
///
/// - iOS: configures `AVAudioSession.sharedInstance` category and activates it.
/// - Desktop/Android: forwards to a host-registered handler when present
///   (AAudio/audio focus is owned by the host audio engine); otherwise no-op.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeAudioSessionBackend;

impl AudioSessionBackend for NativeAudioSessionBackend {
    fn set_category(&self, category: AudioSessionCategory) -> Result<(), String> {
        #[cfg(target_os = "ios")]
        {
            return ios_set_category(category);
        }
        #[cfg(not(target_os = "ios"))]
        {
            if let Some(result) = dispatch_host_audio_session(category) {
                return result;
            }
            Ok(())
        }
    }
}

type HostAudioSessionHandler =
    std::sync::Arc<dyn Fn(AudioSessionCategory) -> Result<(), String> + Send + Sync>;

static HOST_AUDIO_SESSION: std::sync::OnceLock<std::sync::Mutex<Option<HostAudioSessionHandler>>> =
    std::sync::OnceLock::new();

fn host_audio_session_slot() -> &'static std::sync::Mutex<Option<HostAudioSessionHandler>> {
    HOST_AUDIO_SESSION.get_or_init(|| std::sync::Mutex::new(None))
}

#[cfg(not(target_os = "ios"))]
fn host_audio_session_handler() -> Option<HostAudioSessionHandler> {
    let slot = host_audio_session_slot().lock().ok()?;
    slot.clone()
}

/// Registers a host audio-focus handler (for example Android `AudioManager`).
pub fn register_host_audio_session_handler(
    handler: impl Fn(AudioSessionCategory) -> Result<(), String> + Send + Sync + 'static,
) {
    if let Ok(mut slot) = host_audio_session_slot().lock() {
        *slot = Some(std::sync::Arc::new(handler));
    }
}

#[cfg(not(target_os = "ios"))]
fn dispatch_host_audio_session(category: AudioSessionCategory) -> Option<Result<(), String>> {
    host_audio_session_handler().map(|handler| handler(category))
}

#[cfg(target_os = "ios")]
fn ios_set_category(category: AudioSessionCategory) -> Result<(), String> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSString;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}

    let name = match category {
        AudioSessionCategory::Ambient => "AVAudioSessionCategoryAmbient",
        AudioSessionCategory::Playback => "AVAudioSessionCategoryPlayback",
        AudioSessionCategory::PlayAndRecord => "AVAudioSessionCategoryPlayAndRecord",
    };
    let Some(cls) = AnyClass::get(c"AVAudioSession") else {
        return Err("AVAudioSession class unavailable".to_string());
    };
    // SAFETY: AVAudioSession is a process-wide singleton; the selector
    // signatures match the AVFoundation headers.
    unsafe {
        let session: *mut AnyObject = msg_send![cls, sharedInstance];
        if session.is_null() {
            return Err("AVAudioSession.sharedInstance unavailable".to_string());
        }
        let category_string = NSString::from_str(name);
        let mut error: *mut AnyObject = std::ptr::null_mut();
        let ok: Bool = msg_send![session, setCategory: &*category_string, error: &mut error];
        if !ok.as_bool() {
            return Err("AVAudioSession setCategory failed".to_string());
        }
        let mut error: *mut AnyObject = std::ptr::null_mut();
        let active: Bool = msg_send![session, setActive: Bool::YES, error: &mut error];
        if !active.as_bool() {
            return Err("AVAudioSession setActive failed".to_string());
        }
    }
    Ok(())
}

/// Sets the audio session category using the default platform backend.
pub fn set_audio_session_category(category: AudioSessionCategory) -> Result<(), String> {
    set_audio_session_category_with(category, &NativeAudioSessionBackend)
}

/// OS-level audio interruption lifecycle event (`AVAudioSessionInterruption`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioInterruption {
    Began,
    Ended,
}

/// Tracks interruption begin/end transitions and what playback should do.
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioInterruptionTracker {
    interrupted: bool,
}

impl AudioInterruptionTracker {
    /// Creates a tracker starting in the non-interrupted state.
    #[must_use]
    pub const fn new() -> Self {
        Self { interrupted: false }
    }

    /// Returns `true` while an interruption is active.
    #[must_use]
    pub const fn is_interrupted(&self) -> bool {
        self.interrupted
    }

    /// Applies an interruption event and returns whether playback should resume.
    /// Returns `None` for duplicate/out-of-order events.
    pub fn handle(&mut self, event: AudioInterruption) -> Option<bool> {
        match (event, self.interrupted) {
            (AudioInterruption::Began, false) => {
                self.interrupted = true;
                Some(false)
            }
            (AudioInterruption::Ended, true) => {
                self.interrupted = false;
                Some(true)
            }
            _ => None,
        }
    }
}

/// Resets interruption state when the audio route changes or focus is lost.
impl AudioFocusEvent {
    /// Maps a focus loss to an interruption event suitable for the tracker.
    #[must_use]
    pub const fn as_interruption(self) -> Option<AudioInterruption> {
        match self {
            Self::Lost | Self::LostTransient => Some(AudioInterruption::Began),
            Self::Gained => Some(AudioInterruption::Ended),
            Self::Duck => None,
        }
    }
}

/// Tracks the last applied audio session category to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioSessionTracker {
    last_category: Option<AudioSessionCategory>,
}

impl AudioSessionTracker {
    /// Returns the last successfully applied session category, if any.
    #[must_use]
    pub const fn last_category(&self) -> Option<AudioSessionCategory> {
        self.last_category
    }

    /// Dispatches `category` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        category: AudioSessionCategory,
        backend: &dyn AudioSessionBackend,
    ) -> Result<bool, String> {
        if self.last_category == Some(category) {
            return Ok(false);
        }
        backend.set_category(category)?;
        self.last_category = Some(category);
        Ok(true)
    }

    /// Clears the cached category so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_category = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Rec {
        last: Cell<AudioSessionCategory>,
        calls: Cell<usize>,
    }

    impl AudioSessionBackend for Rec {
        fn set_category(&self, c: AudioSessionCategory) -> Result<(), String> {
            self.last.set(c);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn sets_audio_session_category() {
        let b = Rec {
            last: Cell::new(AudioSessionCategory::Ambient),
            calls: Cell::new(0),
        };
        set_audio_session_category_with(AudioSessionCategory::Playback, &b).unwrap();
        assert_eq!(b.last.get(), AudioSessionCategory::Playback);
        assert_eq!(AudioSessionCategory::Playback.as_str(), "playback");
        assert!(!AudioSessionCategory::Playback.allows_recording());
        assert!(AudioSessionCategory::PlayAndRecord.allows_recording());

        assert!(AudioFocusEvent::Lost.should_pause());
        assert!(AudioFocusEvent::LostTransient.should_pause());
        assert!(!AudioFocusEvent::Gained.should_pause());
        assert!(AudioFocusEvent::Duck.should_duck());
    }

    #[test]
    fn tracker_deduplicates_category_updates() {
        let b = Rec {
            last: Cell::new(AudioSessionCategory::Ambient),
            calls: Cell::new(0),
        };
        let mut tracker = AudioSessionTracker::default();
        assert_eq!(tracker.apply(AudioSessionCategory::Playback, &b), Ok(true));
        assert_eq!(tracker.apply(AudioSessionCategory::Playback, &b), Ok(false));
        assert_eq!(
            tracker.apply(AudioSessionCategory::PlayAndRecord, &b),
            Ok(true)
        );
        assert_eq!(
            tracker.last_category(),
            Some(AudioSessionCategory::PlayAndRecord)
        );
        assert_eq!(b.calls.get(), 2);

        tracker.reset();
        assert_eq!(
            tracker.apply(AudioSessionCategory::PlayAndRecord, &b),
            Ok(true)
        );
        assert_eq!(b.calls.get(), 3);
    }

    #[test]
    fn tracks_interruptions_and_dispatches_native_fallback() {
        let mut interruption = AudioInterruptionTracker::new();
        assert!(!interruption.is_interrupted());
        assert_eq!(interruption.handle(AudioInterruption::Ended), None);
        assert_eq!(interruption.handle(AudioInterruption::Began), Some(false));
        assert!(interruption.is_interrupted());
        assert_eq!(interruption.handle(AudioInterruption::Began), None);
        assert_eq!(interruption.handle(AudioInterruption::Ended), Some(true));
        assert!(!interruption.is_interrupted());
        assert_eq!(
            AudioFocusEvent::Lost.as_interruption(),
            Some(AudioInterruption::Began)
        );
        assert_eq!(
            AudioFocusEvent::Gained.as_interruption(),
            Some(AudioInterruption::Ended)
        );
        assert_eq!(AudioFocusEvent::Duck.as_interruption(), None);
    }

    #[test]
    fn native_audio_session_honors_host_handler() {
        use std::sync::Mutex;
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(not(target_os = "ios"))]
        {
            register_host_audio_session_handler(|category| {
                if category == AudioSessionCategory::PlayAndRecord {
                    Ok(())
                } else {
                    Err("focus denied".to_string())
                }
            });
            assert!(set_audio_session_category(AudioSessionCategory::PlayAndRecord).is_ok());
            assert!(set_audio_session_category(AudioSessionCategory::Playback).is_err());
            if let Ok(mut slot) = host_audio_session_slot().lock() {
                *slot = None;
            }
        }
    }
}

#[cfg(test)]
mod host_callback_tests {
    use super::*;

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn host_handler_can_re_register_during_set_category_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(not(target_os = "ios"))]
        {
            register_host_audio_session_handler(|_category| {
                register_host_audio_session_handler(|_| Ok(()));
                Ok(())
            });
            assert!(set_audio_session_category(AudioSessionCategory::Playback).is_ok());
            if let Ok(mut slot) = host_audio_session_slot().lock() {
                *slot = None;
            }
        }
    }
}
