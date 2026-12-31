//! Optional OS text-to-speech contract (`AVSpeechSynthesizer` / `TextToSpeech` / `speechSynthesis`) (#887).

/// Playback options for a single text-to-speech utterance.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeechOptions {
    /// Optional BCP-47 voice language tag (e.g. `"ja-JP"`, `"en-US"`).
    pub language: Option<String>,
    /// Relative speech rate (`1.0` is normal speed).
    pub rate: f32,
    /// Relative pitch multiplier (`1.0` is default pitch).
    pub pitch: f32,
    /// Relative output volume in `0.0..=1.0`.
    pub volume: f32,
}

impl Default for SpeechOptions {
    fn default() -> Self {
        Self {
            language: None,
            rate: 1.0,
            pitch: 1.0,
            volume: 1.0,
        }
    }
}

impl SpeechOptions {
    /// Returns a copy with `volume`, `rate`, and `pitch` clamped to safe bounds.
    pub fn clamped(&self) -> Self {
        Self {
            language: self.language.clone(),
            rate: if self.rate.is_nan() {
                1.0
            } else {
                self.rate.clamp(0.1, 4.0)
            },
            pitch: if self.pitch.is_nan() {
                1.0
            } else {
                self.pitch.clamp(0.5, 2.0)
            },
            volume: if self.volume.is_nan() {
                1.0
            } else {
                self.volume.clamp(0.0, 1.0)
            },
        }
    }

    /// Sets the BCP-47 voice language tag, clearing it when blank.
    #[must_use]
    pub fn with_language(mut self, language: impl Into<String>) -> Self {
        let lang = language.into();
        self.language = if lang.trim().is_empty() {
            None
        } else {
            Some(lang)
        };
        self
    }

    /// Returns `true` when an explicit non-blank language tag is configured.
    #[must_use]
    pub fn has_language(&self) -> bool {
        self.language
            .as_deref()
            .is_some_and(|l| !l.trim().is_empty())
    }

    /// Returns `true` when the normalized volume is muted (`0.0`).
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.clamped().volume <= 0.0
    }
}

/// Host backend contract for speaking text and stopping active speech output.
pub trait TextToSpeechBackend {
    /// Enqueues or starts speaking `text` using `options`.
    fn speak(&self, text: &str, options: &SpeechOptions) -> Result<(), String>;

    /// Stops any active or queued speech output.
    fn stop(&self) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTextToSpeechBackend;

impl TextToSpeechBackend for NoopTextToSpeechBackend {
    fn speak(&self, _text: &str, _options: &SpeechOptions) -> Result<(), String> {
        Err("text_to_speech is not connected on this platform".to_string())
    }

    fn stop(&self) -> Result<(), String> {
        Ok(())
    }
}

/// Native OS text-to-speech backend.
///
/// - iOS: `AVSpeechSynthesizer` with a lazily initialized synthesizer on the
///   main thread.
/// - Android: `android.speech.tts.TextToSpeech` via JNI.
/// - Other platforms: reports an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeTextToSpeechBackend;

/// Maps a relative speech rate (`1.0` normal) to `AVSpeechUtterance` rate
/// (default `0.5`).
#[allow(dead_code)]
fn ios_speech_rate(relative: f32) -> f32 {
    relative * 0.5
}

impl TextToSpeechBackend for NativeTextToSpeechBackend {
    fn speak(&self, text: &str, options: &SpeechOptions) -> Result<(), String> {
        #[cfg(target_os = "ios")]
        {
            ios_speak(text, options)
        }
        #[cfg(target_os = "android")]
        {
            android_speak(text, options)
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            let _ = (text, options);
            Err("text_to_speech is not connected on this platform".to_string())
        }
    }

    fn stop(&self) -> Result<(), String> {
        #[cfg(target_os = "ios")]
        {
            ios_stop_speaking()
        }
        #[cfg(target_os = "android")]
        {
            android_stop_speaking()
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            Ok(())
        }
    }
}

#[cfg(target_os = "ios")]
static IOS_SYNTHESIZER: std::sync::OnceLock<std::sync::Mutex<Option<usize>>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "ios")]
fn ios_synthesizer_pointer() -> Result<*mut objc2::runtime::AnyObject, String> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {}
    let slot = IOS_SYNTHESIZER.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = slot
        .lock()
        .map_err(|_| "AVSpeechSynthesizer lock poisoned".to_string())?;
    if let Some(ptr) = *guard {
        return Ok(ptr as *mut AnyObject);
    }
    let cls = AnyClass::get("AVSpeechSynthesizer")
        .ok_or_else(|| "AVSpeechSynthesizer class unavailable".to_string())?;
    // SAFETY: AVSpeechSynthesizer is a main-thread AVFoundation class.
    let synth: *mut AnyObject = unsafe { msg_send![cls, new] };
    if synth.is_null() {
        return Err("AVSpeechSynthesizer initialization failed".to_string());
    }
    *guard = Some(synth as usize);
    Ok(synth)
}

#[cfg(target_os = "ios")]
fn ios_speak(text: &str, options: &SpeechOptions) -> Result<(), String> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2_foundation::{MainThreadMarker, NSString};
    if MainThreadMarker::new().is_none() {
        return Err("AVSpeechSynthesizer must be used on the main thread".to_string());
    }
    let synth = ios_synthesizer_pointer()?;
    let utterance_cls = AnyClass::get("AVSpeechUtterance")
        .ok_or_else(|| "AVSpeechUtterance class unavailable".to_string())?;
    // SAFETY: All calls are main-thread AVFoundation selector calls with
    // documented signatures.
    unsafe {
        let ns_text = NSString::from_str(text);
        let utterance: *mut AnyObject =
            msg_send![utterance_cls, speechUtteranceWithString: &*ns_text];
        if utterance.is_null() {
            return Err("AVSpeechUtterance creation failed".to_string());
        }
        let _: () = msg_send![utterance, setRate: ios_speech_rate(options.rate)];
        let _: () = msg_send![utterance, setPitchMultiplier: options.pitch];
        let _: () = msg_send![utterance, setVolume: options.volume];
        if let Some(language) = options.language.as_deref() {
            if let Some(voice_cls) = AnyClass::get("AVSpeechSynthesisVoice") {
                let ns_lang = NSString::from_str(language);
                let voice: *mut AnyObject = msg_send![voice_cls, voiceWithLanguage: &*ns_lang];
                if !voice.is_null() {
                    let _: () = msg_send![utterance, setVoice: voice];
                }
            }
        }
        let _: () = msg_send![synth, speakUtterance: utterance];
    }
    Ok(())
}

#[cfg(target_os = "ios")]
fn ios_stop_speaking() -> Result<(), String> {
    use objc2::msg_send;
    use objc2_foundation::MainThreadMarker;
    if MainThreadMarker::new().is_none() {
        return Err("AVSpeechSynthesizer must be used on the main thread".to_string());
    }
    let slot = IOS_SYNTHESIZER.get_or_init(|| std::sync::Mutex::new(None));
    let guard = slot
        .lock()
        .map_err(|_| "AVSpeechSynthesizer lock poisoned".to_string())?;
    let Some(ptr) = *guard else {
        return Ok(());
    };
    // SAFETY: AVSpeechBoundaryImmediate == 0; the pointer was created by us.
    unsafe {
        let _: () =
            msg_send![ptr as *mut objc2::runtime::AnyObject, stopSpeakingAtBoundary: 0isize];
    }
    Ok(())
}

#[cfg(target_os = "android")]
static ANDROID_TTS: std::sync::OnceLock<std::sync::Mutex<Option<usize>>> =
    std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn android_with_text_to_speech<T>(
    f: impl FnOnce(&mut jni::Env<'_>, &jni::objects::JObject<'_>) -> Result<T, String>,
) -> Result<T, String> {
    use jni::objects::{JObject, JValue};
    use jni::{JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return Err("Android JVM or activity pointer is null".to_string());
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr(String);
    impl From<jni::errors::Error> for JniErr {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }
    vm.attach_current_thread(|env| -> Result<T, JniErr> {
        let result = (|| -> Result<T, JniErr> {
            let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let slot = ANDROID_TTS.get_or_init(|| std::sync::Mutex::new(None));
            let existing = slot
                .lock()
                .map_err(|_| JniErr("TextToSpeech lock poisoned".to_string()))?
                .clone();
            if let Some(raw) = existing {
                let tts = ManuallyDrop::new(unsafe {
                    JObject::from_raw(env, raw as jni::sys::jobject)
                });
                return f(env, &tts).map_err(JniErr);
            }
            let tts = env
                .new_object(
                    jni_str!("android/speech/tts/TextToSpeech"),
                    jni_sig!(
                        "(Landroid/content/Context;Landroid/speech/tts/TextToSpeech$OnInitListener;)V"
                    ),
                    &[JValue::Object(&*activity), JValue::Object(&JObject::null())],
                )
                .map_err(|error| JniErr(error.to_string()))?;
            let global = env
                .new_global_ref(&tts)
                .map_err(|error| JniErr(error.to_string()))?;
            let raw = global.as_obj().as_raw() as usize;
            std::mem::forget(global);
            *slot
                .lock()
                .map_err(|_| JniErr("TextToSpeech lock poisoned".to_string()))? = Some(raw);
            f(env, &tts).map_err(JniErr)
        })();
        if result.is_err() {
            env.exception_clear();
        }
        result
    })
    .map_err(|error| error.0)
}

#[cfg(target_os = "android")]
fn android_speak(text: &str, options: &SpeechOptions) -> Result<(), String> {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    android_with_text_to_speech(|env, tts| {
        if let Some(language) = options.language.as_deref() {
            let lang = env.new_string(language).map_err(|e| e.to_string())?;
            let locale = env
                .call_static_method(
                    jni_str!("java/util/Locale"),
                    jni_str!("forLanguageTag"),
                    jni_sig!("(Ljava/lang/String;)Ljava/util/Locale;"),
                    &[JValue::Object(&lang)],
                )
                .map_err(|e| e.to_string())?
                .l()
                .map_err(|e| e.to_string())?;
            if !locale.is_null() {
                env.call_method(
                    tts,
                    jni_str!("setLanguage"),
                    jni_sig!("(Ljava/util/Locale;)I"),
                    &[JValue::Object(&locale)],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        env.call_method(
            tts,
            jni_str!("setSpeechRate"),
            jni_sig!("(F)I"),
            &[JValue::Float(options.rate)],
        )
        .map_err(|e| e.to_string())?;
        env.call_method(
            tts,
            jni_str!("setPitch"),
            jni_sig!("(F)I"),
            &[JValue::Float(options.pitch)],
        )
        .map_err(|e| e.to_string())?;
        let utterance = env.new_string(text).map_err(|e| e.to_string())?;
        let bundle = env
            .new_object(jni_str!("android/os/Bundle"), jni_sig!("()V"), &[])
            .map_err(|e| e.to_string())?;
        // TextToSpeech.QUEUE_FLUSH == 0; SUCCESS == 0.
        let result = env
            .call_method(
                tts,
                jni_str!("speak"),
                jni_sig!("(Ljava/lang/CharSequence;ILandroid/os/Bundle;)I"),
                &[
                    JValue::Object(&utterance),
                    JValue::Int(0),
                    JValue::Object(&bundle),
                ],
            )
            .map_err(|e| e.to_string())?
            .i()
            .map_err(|e| e.to_string())?;
        if result != 0 {
            return Err("Android TextToSpeech rejected speech (engine unavailable)".to_string());
        }
        Ok(())
    })
}

#[cfg(target_os = "android")]
fn android_stop_speaking() -> Result<(), String> {
    use jni::{jni_sig, jni_str};
    android_with_text_to_speech(|env, tts| {
        env.call_method(tts, jni_str!("stop"), jni_sig!("()I"), &[])
            .map_err(|e| e.to_string())?;
        Ok(())
    })
}

/// Speaks `text` via `backend` after normalizing `options`.
pub fn speak_with(
    text: &str,
    options: &SpeechOptions,
    backend: &dyn TextToSpeechBackend,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("speech text must not be empty".to_string());
    }
    backend.speak(text, &options.clamped())
}

/// Stops active speech via `backend`.
pub fn stop_speaking_with(backend: &dyn TextToSpeechBackend) -> Result<(), String> {
    backend.stop()
}

/// Speaks `text` using the default platform TTS backend.
pub fn speak(text: &str, options: &SpeechOptions) -> Result<(), String> {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    {
        speak_with(text, options, &NativeTextToSpeechBackend)
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        speak_with(text, options, &NoopTextToSpeechBackend)
    }
}

/// Stops active speech using the default platform TTS backend.
pub fn stop_speaking() -> Result<(), String> {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    {
        stop_speaking_with(&NativeTextToSpeechBackend)
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        stop_speaking_with(&NoopTextToSpeechBackend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingTts(RefCell<Vec<(String, SpeechOptions)>>);

    impl TextToSpeechBackend for RecordingTts {
        fn speak(&self, text: &str, options: &SpeechOptions) -> Result<(), String> {
            self.0
                .borrow_mut()
                .push((text.to_string(), options.clone()));
            Ok(())
        }

        fn stop(&self) -> Result<(), String> {
            self.0.borrow_mut().clear();
            Ok(())
        }
    }

    #[test]
    fn validates_text_clamps_options_and_stops() {
        assert!(speak("hello", &SpeechOptions::default()).is_err());
        assert!(stop_speaking().is_ok());

        let backend = RecordingTts(RefCell::new(Vec::new()));
        assert!(speak_with("   ", &SpeechOptions::default(), &backend).is_err());

        let opts = SpeechOptions {
            language: Some("ja-JP".to_string()),
            rate: 9.0,
            pitch: 0.1,
            volume: 2.5,
        };
        speak_with("こんにちは", &opts, &backend).unwrap();
        let entries = backend.0.borrow();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].1.rate, 4.0);
        assert_eq!(entries[0].1.pitch, 0.5);
        assert_eq!(entries[0].1.volume, 1.0);
        drop(entries);

        stop_speaking_with(&backend).unwrap();
        assert!(backend.0.borrow().is_empty());
    }

    #[test]
    fn helpers_handle_language_mute_and_nan_options() {
        let opts = SpeechOptions::default().with_language("en-US");
        assert!(opts.has_language());
        assert!(!opts.is_muted());

        let blank = opts.with_language("  ");
        assert!(!blank.has_language());
        assert_eq!(blank.language, None);

        let muted = SpeechOptions {
            volume: -0.5,
            ..SpeechOptions::default()
        };
        assert!(muted.is_muted());

        let nan_opts = SpeechOptions {
            language: None,
            rate: f32::NAN,
            pitch: f32::NAN,
            volume: f32::NAN,
        }
        .clamped();
        assert_eq!(nan_opts.rate, 1.0);
        assert_eq!(nan_opts.pitch, 1.0);
        assert_eq!(nan_opts.volume, 1.0);
    }

    #[test]
    fn maps_ios_speech_rate_and_native_fallback() {
        assert_eq!(ios_speech_rate(1.0), 0.5);
        assert_eq!(ios_speech_rate(2.0), 1.0);
        let native = NativeTextToSpeechBackend;
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            assert!(native.speak("hello", &SpeechOptions::default()).is_err());
            assert!(native.stop().is_ok());
        }
        let _ = native;
    }
}
