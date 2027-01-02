//! Native iOS framework bindings (#2599, #2600, #2601).
//!
//! Uses dynamic Objective-C dispatch through `objc2` so the crate keeps a
//! single iOS dependency set without pulling additional binding crates. Every
//! entry point is compiled only for `target_os = "ios"`.

use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::MainThreadMarker;

fn class(name: &std::ffi::CStr) -> Option<&'static AnyClass> {
    AnyClass::get(name)
}

fn responds_to(obj: *mut AnyObject, selector: objc2::runtime::Sel) -> bool {
    // SAFETY: Objective-C message send uses the validated receiver and selector types.
    let responds: Bool = unsafe { msg_send![obj, respondsToSelector: selector] };
    responds.as_bool()
}

pub(crate) mod sensors {
    //! `CoreMotion` accelerometer/gyroscope/magnetometer backend.

    use super::*;
    use crate::platform::device_sensors::{SensorError, SensorKind, SensorReading};
    use std::sync::Mutex;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CmAcceleration {
        x: f64,
        y: f64,
        z: f64,
    }

    unsafe impl objc2::encode::Encode for CmAcceleration {
        const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
            "CMAcceleration",
            &[f64::ENCODING, f64::ENCODING, f64::ENCODING],
        );
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CmRotationRate {
        x: f64,
        y: f64,
        z: f64,
    }

    unsafe impl objc2::encode::Encode for CmRotationRate {
        const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
            "CMRotationRate",
            &[f64::ENCODING, f64::ENCODING, f64::ENCODING],
        );
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CmMagneticField {
        x: f64,
        y: f64,
        z: f64,
    }

    unsafe impl objc2::encode::Encode for CmMagneticField {
        const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct(
            "CMMagneticField",
            &[f64::ENCODING, f64::ENCODING, f64::ENCODING],
        );
    }

    static READINGS: Mutex<Vec<(SensorKind, SensorReading)>> = Mutex::new(Vec::new());
    static MANAGER: Mutex<Option<usize>> = Mutex::new(None);

    fn cm_acceleration(data: *mut AnyObject) -> CmAcceleration {
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe { msg_send![data, acceleration] }
    }

    fn cm_rotation_rate(data: *mut AnyObject) -> CmRotationRate {
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe { msg_send![data, rotationRate] }
    }

    fn cm_magnetic_field(data: *mut AnyObject) -> CmMagneticField {
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe { msg_send![data, magneticField] }
    }

    fn store(kind: SensorKind, reading: SensorReading) {
        if !reading.is_finite() {
            return;
        }
        if let Ok(mut readings) = READINGS.lock() {
            readings.retain(|(existing, _)| *existing != kind);
            readings.push((kind, reading));
        }
    }

    fn manager_ptr() -> Option<*mut AnyObject> {
        let Ok(mut guard) = MANAGER.lock() else {
            return None;
        };
        if let Some(ptr) = *guard {
            return Some(ptr as *mut AnyObject);
        }
        let cls = class(c"CMMotionManager")?;
        // SAFETY: CMMotionManager is allocated/initialized on the calling thread.
        let manager: *mut AnyObject = unsafe { msg_send![cls, new] };
        if manager.is_null() {
            return None;
        }
        *guard = Some(manager as usize);
        Some(manager)
    }

    const UPDATE_INTERVAL_SECS: f64 = 1.0 / 60.0;

    /// Starts CoreMotion updates for `kind`. Ambient light has no public iOS
    /// lux API, so it deterministically returns `Unsupported`.
    pub(crate) fn subscribe(kind: SensorKind) -> Result<(), SensorError> {
        if matches!(kind, SensorKind::AmbientLight) {
            return Err(SensorError::Unsupported);
        }
        let Some(manager) = manager_ptr() else {
            return Err(SensorError::Unsupported);
        };
        let Some(queue_cls) = class(c"NSOperationQueue") else {
            return Err(SensorError::Backend(
                "NSOperationQueue unavailable".to_owned(),
            ));
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let queue: *mut AnyObject = unsafe { msg_send![queue_cls, mainQueue] };
        if queue.is_null() {
            return Err(SensorError::Backend("main queue unavailable".to_owned()));
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            match kind {
                SensorKind::Accelerometer => {
                    let available: Bool = msg_send![manager, isAccelerometerAvailable];
                    if !available.as_bool() {
                        return Err(SensorError::Unsupported);
                    }
                    let _: () =
                        msg_send![manager, setAccelerometerUpdateInterval: UPDATE_INTERVAL_SECS];
                    let block = block2::RcBlock::new(|data: *mut AnyObject| {
                        if !data.is_null() {
                            let a = cm_acceleration(data);
                            store(
                                SensorKind::Accelerometer,
                                SensorReading::Vec3 {
                                    x: a.x as f32,
                                    y: a.y as f32,
                                    z: a.z as f32,
                                },
                            );
                        }
                    });
                    let _: () = msg_send![
                        manager,
                        startAccelerometerUpdatesToQueue: queue,
                        withHandler: &*block
                    ];
                }
                SensorKind::Gyroscope => {
                    let available: Bool = msg_send![manager, isGyroAvailable];
                    if !available.as_bool() {
                        return Err(SensorError::Unsupported);
                    }
                    let _: () = msg_send![manager, setGyroUpdateInterval: UPDATE_INTERVAL_SECS];
                    let block = block2::RcBlock::new(|data: *mut AnyObject| {
                        if !data.is_null() {
                            let r = cm_rotation_rate(data);
                            store(
                                SensorKind::Gyroscope,
                                SensorReading::Vec3 {
                                    x: r.x as f32,
                                    y: r.y as f32,
                                    z: r.z as f32,
                                },
                            );
                        }
                    });
                    let _: () = msg_send![
                        manager,
                        startGyroUpdatesToQueue: queue,
                        withHandler: &*block
                    ];
                }
                SensorKind::Magnetometer => {
                    let available: Bool = msg_send![manager, isMagnetometerAvailable];
                    if !available.as_bool() {
                        return Err(SensorError::Unsupported);
                    }
                    let _: () = msg_send![
                        manager,
                        setMagnetometerUpdateInterval: UPDATE_INTERVAL_SECS
                    ];
                    let block = block2::RcBlock::new(|data: *mut AnyObject| {
                        if !data.is_null() {
                            let m = cm_magnetic_field(data);
                            store(
                                SensorKind::Magnetometer,
                                SensorReading::Vec3 {
                                    x: m.x as f32,
                                    y: m.y as f32,
                                    z: m.z as f32,
                                },
                            );
                        }
                    });
                    let _: () = msg_send![
                        manager,
                        startMagnetometerUpdatesToQueue: queue,
                        withHandler: &*block
                    ];
                }
                SensorKind::AmbientLight => return Err(SensorError::Unsupported),
            }
        }
        Ok(())
    }

    /// Stops CoreMotion updates for `kind` (used for pause and unsubscribe).
    pub(crate) fn pause(kind: SensorKind) -> Result<(), SensorError> {
        if matches!(kind, SensorKind::AmbientLight) {
            return Err(SensorError::Unsupported);
        }
        let Some(manager) = manager_ptr() else {
            return Err(SensorError::Unsupported);
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            match kind {
                SensorKind::Accelerometer => msg_send![manager, stopAccelerometerUpdates],
                SensorKind::Gyroscope => msg_send![manager, stopGyroUpdates],
                SensorKind::Magnetometer => msg_send![manager, stopMagnetometerUpdates],
                SensorKind::AmbientLight => {}
            }
        }
        Ok(())
    }

    /// Restarts CoreMotion updates after a pause.
    pub(crate) fn resume(kind: SensorKind) -> Result<(), SensorError> {
        subscribe(kind)
    }

    /// Returns the most recent finite reading for `kind`.
    pub(crate) fn latest(kind: SensorKind) -> Option<SensorReading> {
        READINGS
            .lock()
            .ok()?
            .iter()
            .find(|(existing, _)| *existing == kind)
            .map(|(_, reading)| *reading)
            .filter(SensorReading::is_finite)
    }
}

pub(crate) mod speech {
    //! `SFSpeechRecognizer` + `AVAudioEngine` streaming recognition.

    use super::*;
    use crate::platform::PermissionStatus;
    use crate::platform::speech_recognition::{SpeechError, SpeechEvent};
    use objc2::rc::Retained;
    use std::sync::Mutex;
    use std::sync::mpsc;
    use std::time::Duration;

    static EVENTS: Mutex<Vec<SpeechEvent>> = Mutex::new(Vec::new());
    static SESSION: Mutex<Option<Session>> = Mutex::new(None);

    struct Session {
        engine: usize,
        request: usize,
        task: usize,
    }

    fn stop_session(session: Session) {
        // SAFETY: the Objective-C pointer is a +1 reference that Rust now owns.
        let engine = unsafe { Retained::from_raw(session.engine as *mut AnyObject) };
        let request = unsafe { Retained::from_raw(session.request as *mut AnyObject) };
        let task = unsafe { Retained::from_raw(session.task as *mut AnyObject) };
        if let Some(engine) = &engine {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let _: () = unsafe { msg_send![&**engine, stop] };
            let input: *mut AnyObject = unsafe { msg_send![&**engine, inputNode] };
            if !input.is_null() {
                let _: () = unsafe { msg_send![input, removeTapOnBus: 0u32] };
            }
        }
        if let Some(request) = &request {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let _: () = unsafe { msg_send![&**request, endAudio] };
        }
        if let Some(task) = &task {
            let _: () = unsafe { msg_send![&**task, cancel] };
        }
        if let Some(session_cls) = class(c"AVAudioSession") {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let audio_session: *mut AnyObject = unsafe { msg_send![session_cls, sharedInstance] };
            if !audio_session.is_null() {
                let mut error: *mut AnyObject = std::ptr::null_mut();
                let _: Bool =
                    // SAFETY: Objective-C message send uses the validated receiver and selector types.
                    unsafe { msg_send![audio_session, setActive: Bool::NO, error: &mut error] };
            }
        }
    }

    fn push_event(event: SpeechEvent) {
        if let Ok(mut queue) = EVENTS.lock() {
            queue.push(event);
        }
    }

    fn speech_status() -> i64 {
        let Some(cls) = class(c"SFSpeechRecognizer") else {
            return 0;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe { msg_send![cls, authorizationStatus] }
    }

    fn microphone_status() -> i64 {
        let Some(cls) = class(c"AVAudioSession") else {
            return 0;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let session: *mut AnyObject = msg_send![cls, sharedInstance];
            if session.is_null() {
                0
            } else {
                msg_send![session, recordPermission]
            }
        }
    }

    const RECORD_PERMISSION_GRANTED: i64 = 0x6772_6E74;
    const RECORD_PERMISSION_DENIED: i64 = 0x6465_6E79;

    fn permission_status_from_raw(speech: i64, mic: i64) -> PermissionStatus {
        match (speech, mic) {
            (3, RECORD_PERMISSION_GRANTED) => PermissionStatus::Granted,
            (1 | 2, _) | (_, RECORD_PERMISSION_DENIED) => PermissionStatus::Denied,
            _ => PermissionStatus::NotDetermined,
        }
    }

    /// Maps `SFSpeechRecognizerAuthorizationStatus` + microphone permission.
    pub(crate) fn permission_status() -> PermissionStatus {
        permission_status_from_raw(speech_status(), microphone_status())
    }

    #[cfg(test)]
    mod tests {
        use super::{
            RECORD_PERMISSION_DENIED, RECORD_PERMISSION_GRANTED, permission_status_from_raw,
        };
        use crate::platform::PermissionStatus;

        #[test]
        fn permission_status_uses_record_permission_fourcc() {
            assert_eq!(
                permission_status_from_raw(3, RECORD_PERMISSION_GRANTED),
                PermissionStatus::Granted
            );
            assert_eq!(
                permission_status_from_raw(3, RECORD_PERMISSION_DENIED),
                PermissionStatus::Denied
            );
            assert_eq!(
                permission_status_from_raw(3, 0x756E_6474),
                PermissionStatus::NotDetermined
            );
        }
    }

    /// Requests speech-recognition and microphone permission, blocking briefly
    /// for the OS callbacks when called off the main thread.
    pub(crate) fn request_permission() -> PermissionStatus {
        let (tx, rx) = mpsc::channel::<()>();
        let tx = std::sync::Arc::new(Mutex::new(tx));
        let mut pending = 0usize;
        if let Some(cls) = class(c"SFSpeechRecognizer") {
            let tx = std::sync::Arc::clone(&tx);
            let block = block2::RcBlock::new(move |_status: i64| {
                if let Ok(sender) = tx.lock() {
                    let _ = sender.send(());
                }
            });
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let _: () = msg_send![cls, requestAuthorization: &*block];
            }
            pending += 1;
        }
        if let Some(cls) = class(c"AVAudioSession") {
            let tx = std::sync::Arc::clone(&tx);
            let block = block2::RcBlock::new(move |_granted: Bool| {
                if let Ok(sender) = tx.lock() {
                    let _ = sender.send(());
                }
            });
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let session: *mut AnyObject = msg_send![cls, sharedInstance];
                if !session.is_null() {
                    let _: () = msg_send![session, requestRecordPermission: &*block];
                    pending += 1;
                }
            }
        }
        if MainThreadMarker::new().is_none() {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while pending > 0 {
                let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now())
                else {
                    break;
                };
                if rx.recv_timeout(remaining).is_err() {
                    break;
                }
                pending -= 1;
            }
        }
        permission_status()
    }

    fn make_locale(identifier: &str) -> *mut AnyObject {
        let Some(cls) = class(c"NSLocale") else {
            return std::ptr::null_mut();
        };
        let ns = objc2_foundation::NSString::from_str(identifier);
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe { msg_send![cls, localeWithLocaleIdentifier: &*ns] }
    }

    /// Starts a streaming recognition session.
    pub(crate) fn start(locale: Option<&str>) -> Result<(), SpeechError> {
        if !permission_status().is_granted() {
            return Err(SpeechError::PermissionDenied);
        }
        let _ = stop();
        let Some(recognizer_cls) = class(c"SFSpeechRecognizer") else {
            return Err(SpeechError::Unsupported);
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let recognizer: Retained<AnyObject> = unsafe {
            let alloc: *mut AnyObject = msg_send![recognizer_cls, alloc];
            let raw: *mut AnyObject = match locale.filter(|value| !value.trim().is_empty()) {
                Some(identifier) => {
                    let ns_locale = make_locale(identifier);
                    if ns_locale.is_null() {
                        msg_send![alloc, init]
                    } else {
                        msg_send![alloc, initWithLocale: ns_locale]
                    }
                }
                None => msg_send![alloc, init],
            };
            Retained::from_raw(raw).ok_or(SpeechError::Backend(
                "SFSpeechRecognizer unavailable".to_owned(),
            ))?
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let available: Bool = unsafe { msg_send![&*recognizer, isAvailable] };
        if !available.as_bool() {
            return Err(SpeechError::Backend(
                "speech recognizer is not available".to_owned(),
            ));
        }
        let Some(request_cls) = class(c"SFSpeechAudioBufferRecognitionRequest") else {
            return Err(SpeechError::Unsupported);
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let request: Retained<AnyObject> = unsafe {
            let raw: *mut AnyObject = msg_send![request_cls, new];
            Retained::from_raw(raw)
                .ok_or(SpeechError::Backend("cannot create speech request".to_owned()))?
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = msg_send![&*request, setShouldReportPartialResults: Bool::YES];
        }
        let handler = block2::RcBlock::new(|result: *mut AnyObject, error: *mut AnyObject| {
            if !error.is_null() {
                push_event(SpeechEvent::Error("speech recognition failed".to_owned()));
                return;
            }
            if result.is_null() {
                return;
            }
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe {
                let transcription: *mut AnyObject = msg_send![result, bestTranscription];
                if transcription.is_null() {
                    return;
                }
                let formatted: *mut AnyObject = msg_send![transcription, formattedString];
                if formatted.is_null() {
                    return;
                }
                let text = (*(formatted as *const objc2_foundation::NSString)).to_string();
                let is_final: Bool = msg_send![result, isFinal];
                if is_final.as_bool() {
                    push_event(SpeechEvent::FinalTranscript(text));
                } else {
                    push_event(SpeechEvent::PartialTranscript(text));
                }
            }
        });
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let task: Retained<AnyObject> = unsafe {
            let raw: *mut AnyObject = msg_send![
                &*recognizer,
                recognitionTaskWithRequest: &*request,
                resultHandler: &*handler
            ];
            Retained::retain(raw)
                .ok_or(SpeechError::Backend("cannot start speech task".to_owned()))?
        };
        let Some(engine_cls) = class(c"AVAudioEngine") else {
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let _: () = unsafe { msg_send![&*task, cancel] };
            return Err(SpeechError::Unsupported);
        };
        let engine: Retained<AnyObject> = unsafe {
            let raw: *mut AnyObject = msg_send![engine_cls, new];
            match Retained::from_raw(raw) {
                Some(engine) => engine,
                None => {
                    let _: () = msg_send![&*task, cancel];
                    return Err(SpeechError::Backend(
                        "cannot create audio engine".to_owned(),
                    ));
                }
            }
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            if let Some(session_cls) = class(c"AVAudioSession") {
                let session: *mut AnyObject = msg_send![session_cls, sharedInstance];
                if !session.is_null() {
                    let category =
                        objc2_foundation::NSString::from_str("AVAudioSessionCategoryPlayAndRecord");
                    let mut error: *mut AnyObject = std::ptr::null_mut();
                    let _: Bool = msg_send![session, setCategory: &*category, error: &mut error];
                    let _: Bool = msg_send![session, setActive: Bool::YES, error: &mut error];
                }
            }
            let input: *mut AnyObject = msg_send![&*engine, inputNode];
            if input.is_null() {
                let _: () = msg_send![&*task, cancel];
                return Err(SpeechError::Backend(
                    "audio input node unavailable".to_owned(),
                ));
            }
            let format: *mut AnyObject = msg_send![input, outputFormatForBus: 0u32];
            // Keep the request alive for as long as the audio tap exists, so an
            // in-flight callback cannot observe a freed request object.
            let request_for_tap = Retained::clone(&request);
            let tap = block2::RcBlock::new(move |buffer: *mut AnyObject, _when: *mut AnyObject| {
                if !buffer.is_null() {
                    let _: () = msg_send![&*request_for_tap, appendAudioPCMBuffer: buffer];
                }
            });
            let _: () = msg_send![
                input,
                installTapOnBus: 0u32,
                bufferSize: 1024u32,
                format: format,
                block: &*tap
            ];
            let _: () = msg_send![&*engine, prepare];
            let mut error: *mut AnyObject = std::ptr::null_mut();
            let started: Bool = msg_send![&*engine, startAndReturnError: &mut error];
            if !started.as_bool() {
                let _: () = msg_send![input, removeTapOnBus: 0u32];
                let _: () = msg_send![&*task, cancel];
                return Err(SpeechError::Backend(
                    "audio engine failed to start".to_owned(),
                ));
            }
        }
        let session = Session {
            engine: Retained::into_raw(engine) as usize,
            request: Retained::into_raw(request) as usize,
            task: Retained::into_raw(task) as usize,
        };
        let mut guard = SESSION
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(old) = guard.take() {
            drop(guard);
            stop_session(old);
            guard = SESSION
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        *guard = Some(session);
        Ok(())
    }

    /// Stops the active recognition session and releases audio resources.
    pub(crate) fn stop() -> Result<(), SpeechError> {
        let session = SESSION
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let Some(session) = session else {
            return Err(SpeechError::Backend("no active session".to_owned()));
        };
        stop_session(session);
        Ok(())
    }

    /// Pops the next queued recognition event.
    pub(crate) fn poll_event() -> Option<SpeechEvent> {
        let mut queue = EVENTS.lock().ok()?;
        if queue.is_empty() {
            None
        } else {
            Some(queue.remove(0))
        }
    }
}

pub(crate) mod review {
    //! `SKStoreReviewController` in-app review prompt.

    use super::*;

    fn foreground_window_scene() -> *mut AnyObject {
        let Some(app_cls) = class(c"UIApplication") else {
            return std::ptr::null_mut();
        };
        let Some(scene_cls) = class(c"UIWindowScene") else {
            return std::ptr::null_mut();
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let app: *mut AnyObject = msg_send![app_cls, sharedApplication];
            if app.is_null() {
                return std::ptr::null_mut();
            }
            let scenes: *mut AnyObject = msg_send![app, connectedScenes];
            if scenes.is_null() {
                return std::ptr::null_mut();
            }
            let enumerator: *mut AnyObject = msg_send![scenes, objectEnumerator];
            if enumerator.is_null() {
                return std::ptr::null_mut();
            }
            loop {
                let scene: *mut AnyObject = msg_send![enumerator, nextObject];
                if scene.is_null() {
                    return std::ptr::null_mut();
                }
                let is_scene: Bool = msg_send![scene, isKindOfClass: scene_cls as *const AnyClass as *const AnyObject];
                if !is_scene.as_bool() {
                    continue;
                }
                let state: i64 = msg_send![scene, activationState];
                // UISceneActivationStateForegroundActive == 0
                if state == 0 {
                    return scene;
                }
            }
        }
    }

    /// Requests an in-app review prompt. Returns `false` when not on the main
    /// thread or when StoreKit is unavailable.
    pub(crate) fn request_review() -> bool {
        if MainThreadMarker::new().is_none() {
            return false;
        }
        let Some(cls) = class(c"SKStoreReviewController") else {
            return false;
        };
        let scene = foreground_window_scene();
        let scene_selector = objc2::sel!(requestReviewInScene:);
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        unsafe {
            if !scene.is_null() {
                let cls_obj: *mut AnyObject = cls as *const AnyClass as *mut AnyObject;
                if responds_to(cls_obj, scene_selector) {
                    let _: () = msg_send![cls, requestReviewInScene: scene];
                    return true;
                }
            }
            let legacy_selector = objc2::sel!(requestReview);
            let cls_obj: *mut AnyObject = cls as *const AnyClass as *mut AnyObject;
            if responds_to(cls_obj, legacy_selector) {
                let _: () = msg_send![cls, requestReview];
                return true;
            }
        }
        false
    }
}
