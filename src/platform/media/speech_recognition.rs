//! Opt-in speech-to-text / dictation API hook.
//!
//! Models iOS/macOS `SFSpeechRecognizer`, Android `SpeechRecognizer`, and
//! Windows `Windows.Media.SpeechRecognition` streaming transcripts.
//!
//! - iOS: native `SFSpeechRecognizer` + `AVAudioEngine` streaming (no host
//!   bridge required); requires `NSSpeechRecognitionUsageDescription` and
//!   `NSMicrophoneUsageDescription` in `Info.plist`.
//! - Android: register the reference `SpeechRecognizer` adapter
//!   (`kotlin/mobile/ame/AmeSpeechRecognition.kt`) with
//!   [`set_speech_recognition_host_backend`]; requires `RECORD_AUDIO` in
//!   `AndroidManifest.xml` and must create/start recognition on the UI thread.
//!
//! Host bridges take precedence when registered. Without one, unsupported
//! targets return [`SpeechError::Unsupported`], while supported targets return
//! [`SpeechError::Backend`] naming the missing bridge.

use std::sync::{Arc, RwLock};

use super::PermissionStatus;

/// Streaming recognition event emitted by a speech recognizer backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpeechEvent {
    PartialTranscript(String),
    FinalTranscript(String),
    Error(String),
}

impl SpeechEvent {
    /// Returns `true` when the event holds a finalized transcript.
    #[must_use]
    pub const fn is_final(&self) -> bool {
        matches!(self, Self::FinalTranscript(_))
    }

    /// Returns `true` when the event represents a recognition error.
    #[must_use]
    pub const fn is_error(&self) -> bool {
        matches!(self, Self::Error(_))
    }
}

/// Errors reported by a speech recognition backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpeechError {
    /// Speech recognition is unavailable on the current platform.
    Unsupported,
    /// Microphone or speech-recognition permission was denied.
    PermissionDenied,
    /// Host backend returned an error description.
    Backend(String),
}

impl SpeechError {
    /// Returns `true` when speech recognition is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when microphone or speech permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for streaming speech-to-text recognition.
pub trait SpeechRecognitionBackend {
    /// Starts listening for speech in the optional BCP-47 `locale`.
    fn start(&self, locale: Option<&str>) -> Result<(), SpeechError>;

    /// Stops an active recognition session.
    fn stop(&self) -> Result<(), SpeechError>;

    /// Polls the next queued recognition event, if any.
    fn poll_event(&self) -> Option<SpeechEvent>;

    /// Returns the current microphone/speech permission status.
    fn permission_status(&self) -> PermissionStatus {
        PermissionStatus::NotDetermined
    }

    /// Requests microphone/speech permission from the OS.
    fn request_permission(&self) -> PermissionStatus {
        PermissionStatus::Denied
    }
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSpeechRecognitionBackend;

impl SpeechRecognitionBackend for NoopSpeechRecognitionBackend {
    fn start(&self, _locale: Option<&str>) -> Result<(), SpeechError> {
        Err(SpeechError::Unsupported)
    }

    fn stop(&self) -> Result<(), SpeechError> {
        Err(SpeechError::Unsupported)
    }

    fn poll_event(&self) -> Option<SpeechEvent> {
        None
    }
}

type HostSpeechBackend = Arc<dyn SpeechRecognitionBackend + Send + Sync>;

static SPEECH_HOST_BACKEND: RwLock<Option<HostSpeechBackend>> = RwLock::new(None);

/// Registers a platform host speech-recognition bridge.
pub fn set_speech_recognition_host_backend(backend: HostSpeechBackend) {
    if let Ok(mut guard) = SPEECH_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered host speech-recognition bridge.
pub fn clear_speech_recognition_host_backend() {
    if let Ok(mut guard) = SPEECH_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered host speech-recognition bridge, if any.
#[must_use]
pub fn speech_recognition_host_backend() -> Option<HostSpeechBackend> {
    SPEECH_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns `true` when the target ships a native speech recognition framework.
#[must_use]
pub const fn speech_recognition_platform_supported() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "android",
        target_os = "windows"
    ))
}

/// Native speech recognition backend delegating to a registered host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSpeechRecognitionBackend;

impl SpeechRecognitionBackend for NativeSpeechRecognitionBackend {
    fn start(&self, locale: Option<&str>) -> Result<(), SpeechError> {
        if let Some(host) = speech_recognition_host_backend() {
            return host.start(locale);
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::speech::start(locale);
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = locale;
            if speech_recognition_platform_supported() {
                Err(SpeechError::Backend(
                    "speech recognition host bridge is not registered".to_owned(),
                ))
            } else {
                Err(SpeechError::Unsupported)
            }
        }
    }

    fn stop(&self) -> Result<(), SpeechError> {
        if let Some(host) = speech_recognition_host_backend() {
            return host.stop();
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::speech::stop();
        }
        #[cfg(not(target_os = "ios"))]
        {
            if speech_recognition_platform_supported() {
                Err(SpeechError::Backend(
                    "speech recognition host bridge is not registered".to_owned(),
                ))
            } else {
                Err(SpeechError::Unsupported)
            }
        }
    }

    fn poll_event(&self) -> Option<SpeechEvent> {
        if let Some(event) = speech_recognition_host_backend().and_then(|host| host.poll_event()) {
            return Some(event);
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::speech::poll_event();
        }
        #[cfg(not(target_os = "ios"))]
        {
            None
        }
    }

    fn permission_status(&self) -> PermissionStatus {
        if let Some(host) = speech_recognition_host_backend() {
            return host.permission_status();
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::speech::permission_status();
        }
        #[cfg(not(target_os = "ios"))]
        {
            PermissionStatus::NotDetermined
        }
    }

    fn request_permission(&self) -> PermissionStatus {
        if let Some(host) = speech_recognition_host_backend() {
            return host.request_permission();
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::speech::request_permission();
        }
        #[cfg(not(target_os = "ios"))]
        {
            PermissionStatus::Denied
        }
    }
}

/// Starts recognition on the platform backend, prompting for permission first.
pub fn start_native_speech_recognition(locale: Option<&str>) -> Result<(), SpeechError> {
    let backend = NativeSpeechRecognitionBackend;
    if !backend.permission_status().is_granted() {
        let status = match backend.permission_status() {
            PermissionStatus::NotDetermined => backend.request_permission(),
            status => status,
        };
        if !status.is_granted() {
            return Err(SpeechError::PermissionDenied);
        }
    }
    backend.start(locale)
}

/// Stops recognition on the platform backend.
pub fn stop_native_speech_recognition() -> Result<(), SpeechError> {
    NativeSpeechRecognitionBackend.stop()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static HOST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn noop_speech_backend_returns_unsupported() {
        let backend = NoopSpeechRecognitionBackend;
        assert!(backend.start(Some("ja-JP")).unwrap_err().is_unsupported());
        assert!(SpeechError::PermissionDenied.is_permission_denied());
        assert!(SpeechEvent::FinalTranscript("ok".into()).is_final());
        assert!(SpeechEvent::Error("boom".into()).is_error());
        assert_eq!(backend.stop(), Err(SpeechError::Unsupported));
        assert_eq!(backend.poll_event(), None);
    }

    struct MockSpeech {
        permission: Mutex<PermissionStatus>,
        session_active: Mutex<bool>,
        started_locales: Mutex<Vec<Option<String>>>,
        events: Mutex<Vec<SpeechEvent>>,
        start_error: Mutex<Option<SpeechError>>,
    }

    impl MockSpeech {
        fn new(permission: PermissionStatus) -> Self {
            Self {
                permission: Mutex::new(permission),
                session_active: Mutex::new(false),
                started_locales: Mutex::new(Vec::new()),
                events: Mutex::new(Vec::new()),
                start_error: Mutex::new(None),
            }
        }

        fn push_events(&self, events: &[SpeechEvent]) {
            self.events.lock().unwrap().extend_from_slice(events);
        }
    }

    impl SpeechRecognitionBackend for MockSpeech {
        fn start(&self, locale: Option<&str>) -> Result<(), SpeechError> {
            if let Some(err) = self.start_error.lock().unwrap().take() {
                return Err(err);
            }
            if !self.permission.lock().unwrap().is_granted() {
                return Err(SpeechError::PermissionDenied);
            }
            *self.session_active.lock().unwrap() = true;
            self.started_locales
                .lock()
                .unwrap()
                .push(locale.map(str::to_owned));
            Ok(())
        }

        fn stop(&self) -> Result<(), SpeechError> {
            if !*self.session_active.lock().unwrap() {
                return Err(SpeechError::Backend("no active session".to_owned()));
            }
            *self.session_active.lock().unwrap() = false;
            Ok(())
        }

        fn poll_event(&self) -> Option<SpeechEvent> {
            let mut events = self.events.lock().unwrap();
            if events.is_empty() {
                None
            } else {
                Some(events.remove(0))
            }
        }

        fn permission_status(&self) -> PermissionStatus {
            *self.permission.lock().unwrap()
        }

        fn request_permission(&self) -> PermissionStatus {
            *self.permission.lock().unwrap()
        }
    }

    #[test]
    fn mock_speech_backend_streams_partial_and_final_transcripts() {
        let mock = MockSpeech::new(PermissionStatus::Granted);
        mock.start(Some("en-US")).unwrap();
        assert_eq!(
            mock.started_locales.lock().unwrap().as_slice(),
            &[Some("en-US".to_owned())]
        );
        assert!(mock.stop().is_ok());
        assert!(mock.stop().is_err());

        mock.push_events(&[
            SpeechEvent::PartialTranscript("hel".to_owned()),
            SpeechEvent::PartialTranscript("hello".to_owned()),
            SpeechEvent::FinalTranscript("hello world".to_owned()),
            SpeechEvent::Error("timeout".to_owned()),
        ]);
        assert_eq!(
            mock.poll_event(),
            Some(SpeechEvent::PartialTranscript("hel".to_owned()))
        );
        assert_eq!(
            mock.poll_event(),
            Some(SpeechEvent::PartialTranscript("hello".to_owned()))
        );
        assert!(mock.poll_event().is_some_and(|event| event.is_final()));
        assert!(mock.poll_event().is_some_and(|event| event.is_error()));
        assert_eq!(mock.poll_event(), None);
    }

    #[test]
    fn denied_permission_blocks_start_without_opening_microphone() {
        let mock = MockSpeech::new(PermissionStatus::Denied);
        assert_eq!(
            mock.start(Some("ja-JP")),
            Err(SpeechError::PermissionDenied)
        );
        assert!(!*mock.session_active.lock().unwrap());
        assert!(mock.started_locales.lock().unwrap().is_empty());
        assert_eq!(mock.permission_status(), PermissionStatus::Denied);
    }

    #[test]
    fn host_bridge_routes_permission_prompt_and_transcripts() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_speech_recognition_host_backend();

        let mock = Arc::new(MockSpeech::new(PermissionStatus::NotDetermined));
        set_speech_recognition_host_backend(Arc::clone(&mock) as HostSpeechBackend);

        let native = NativeSpeechRecognitionBackend;
        assert_eq!(native.permission_status(), PermissionStatus::NotDetermined);
        assert_eq!(native.request_permission(), PermissionStatus::NotDetermined);
        assert_eq!(
            start_native_speech_recognition(Some("ja-JP")),
            Err(SpeechError::PermissionDenied)
        );

        *mock.permission.lock().unwrap() = PermissionStatus::Granted;
        start_native_speech_recognition(Some("ja-JP")).unwrap();
        assert_eq!(
            mock.started_locales.lock().unwrap().as_slice(),
            &[Some("ja-JP".to_owned())]
        );
        mock.push_events(&[SpeechEvent::FinalTranscript("こんにちは".to_owned())]);
        assert_eq!(
            native.poll_event(),
            Some(SpeechEvent::FinalTranscript("こんにちは".to_owned()))
        );
        stop_native_speech_recognition().unwrap();

        clear_speech_recognition_host_backend();
        let err = native.start(None).unwrap_err();
        assert!(err.is_unsupported() || matches!(err, SpeechError::Backend(_)));
        assert_eq!(native.poll_event(), None);
    }

    #[test]
    fn backend_errors_are_reported_and_leave_session_inactive() {
        let mock = MockSpeech::new(PermissionStatus::Granted);
        *mock.start_error.lock().unwrap() =
            Some(SpeechError::Backend("recognizer unavailable".to_owned()));
        assert_eq!(
            mock.start(None),
            Err(SpeechError::Backend("recognizer unavailable".to_owned()))
        );
        assert!(!*mock.session_active.lock().unwrap());
        assert!(!SpeechError::Backend("boom".to_owned()).is_permission_denied());
    }
}
