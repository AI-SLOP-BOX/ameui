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

/// Maps an iOS `AVAudioSessionPort*` raw value to an [`AudioOutputRoute`].
#[must_use]
pub const fn route_from_apple_port(port: &str) -> AudioOutputRoute {
    match port.as_bytes() {
        b"Speaker" | b"Receiver" => AudioOutputRoute::Speaker,
        b"Headphones" | b"USBAudio" => AudioOutputRoute::WiredHeadphones,
        b"BluetoothA2DP" | b"BluetoothHFP" | b"BluetoothLE" => AudioOutputRoute::Bluetooth,
        b"HDMI" | b"AirPlay" => AudioOutputRoute::External,
        _ => AudioOutputRoute::Speaker,
    }
}

/// Android `AudioDeviceInfo.TYPE_*` constants used for output route mapping.
pub const ANDROID_TYPE_BUILTIN_EARPIECE: i32 = 1;
pub const ANDROID_TYPE_BUILTIN_SPEAKER: i32 = 2;
pub const ANDROID_TYPE_WIRED_HEADSET: i32 = 3;
pub const ANDROID_TYPE_WIRED_HEADPHONES: i32 = 4;
pub const ANDROID_TYPE_BLUETOOTH_SCO: i32 = 7;
pub const ANDROID_TYPE_BLUETOOTH_A2DP: i32 = 8;
pub const ANDROID_TYPE_HDMI: i32 = 9;
pub const ANDROID_TYPE_HDMI_ARC: i32 = 10;
pub const ANDROID_TYPE_USB_DEVICE: i32 = 11;
pub const ANDROID_TYPE_AUX_LINE: i32 = 19;
pub const ANDROID_TYPE_USB_HEADSET: i32 = 22;
pub const ANDROID_TYPE_BLE_HEADSET: i32 = 26;
pub const ANDROID_TYPE_BLE_SPEAKER: i32 = 27;

/// Maps an Android `AudioDeviceInfo.TYPE_*` constant to an [`AudioOutputRoute`].
#[must_use]
pub const fn route_from_android_device_type(device_type: i32) -> AudioOutputRoute {
    match device_type {
        ANDROID_TYPE_WIRED_HEADSET
        | ANDROID_TYPE_WIRED_HEADPHONES
        | ANDROID_TYPE_USB_DEVICE
        | ANDROID_TYPE_USB_HEADSET => AudioOutputRoute::WiredHeadphones,
        ANDROID_TYPE_BLUETOOTH_SCO
        | ANDROID_TYPE_BLUETOOTH_A2DP
        | ANDROID_TYPE_BLE_HEADSET
        | ANDROID_TYPE_BLE_SPEAKER => AudioOutputRoute::Bluetooth,
        ANDROID_TYPE_HDMI | ANDROID_TYPE_HDMI_ARC | ANDROID_TYPE_AUX_LINE => {
            AudioOutputRoute::External
        }
        _ => AudioOutputRoute::Speaker,
    }
}

fn route_to_u8(route: AudioOutputRoute) -> u8 {
    match route {
        AudioOutputRoute::Speaker => ROUTE_SPEAKER,
        AudioOutputRoute::WiredHeadphones => ROUTE_WIRED,
        AudioOutputRoute::Bluetooth => ROUTE_BLUETOOTH,
        AudioOutputRoute::External => ROUTE_EXTERNAL,
    }
}

fn route_from_u8(raw: u8) -> Option<AudioOutputRoute> {
    match raw {
        ROUTE_SPEAKER => Some(AudioOutputRoute::Speaker),
        ROUTE_WIRED => Some(AudioOutputRoute::WiredHeadphones),
        ROUTE_BLUETOOTH => Some(AudioOutputRoute::Bluetooth),
        ROUTE_EXTERNAL => Some(AudioOutputRoute::External),
        _ => None,
    }
}

/// Native route backend backed by the host-reported route or the platform
/// audio subsystem (`AVAudioSession` on iOS, `AudioManager.getDevices` on
/// Android).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeAudioRouteBackend;

impl AudioRouteBackend for NativeAudioRouteBackend {
    fn current_route(&self) -> Option<AudioOutputRoute> {
        if let Some(route) = platform_audio_route() {
            return Some(route);
        }
        route_from_u8(HOST_AUDIO_ROUTE.load(Ordering::Acquire))
    }
}

fn platform_audio_route() -> Option<AudioOutputRoute> {
    #[cfg(target_os = "ios")]
    {
        return ios_current_route();
    }
    #[cfg(target_os = "android")]
    {
        return android_current_route();
    }
    #[allow(unreachable_code)]
    None
}

#[cfg(target_os = "ios")]
fn ios_current_route() -> Option<AudioOutputRoute> {
    use crate::platform::apple_objc::{class, string_from_obj};
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    let session_class = class(c"AVAudioSession")?;
    // SAFETY: AVAudioSession is a process-wide singleton and `sharedInstance`
    // returns a borrowed instance treated as valid for this call.
    let session: *mut AnyObject = unsafe { msg_send![session_class, sharedInstance] };
    if session.is_null() {
        return None;
    }
    // SAFETY: `session` is a live AVAudioSession object.
    let route: *mut AnyObject = unsafe { msg_send![session, currentRoute] };
    if route.is_null() {
        return None;
    }
    // SAFETY: `route` is a live AVAudioSessionRouteDescription object.
    let outputs: *mut AnyObject = unsafe { msg_send![route, outputs] };
    if outputs.is_null() {
        return None;
    }
    // SAFETY: `outputs` is an NSArray of AVAudioSessionPortDescription objects.
    let count: usize = unsafe { msg_send![outputs, count] };
    for index in 0..count {
        // SAFETY: `index` is within the NSArray bounds from `count`.
        let output: *mut AnyObject = unsafe { msg_send![outputs, objectAtIndex: index] };
        if output.is_null() {
            continue;
        }
        // SAFETY: `output` is a live AVAudioSessionPortDescription object.
        let port_type: *mut AnyObject = unsafe { msg_send![output, portType] };
        let Some(name) = string_from_obj(port_type) else {
            continue;
        };
        if matches!(
            name.as_str(),
            "Speaker"
                | "Receiver"
                | "Headphones"
                | "USBAudio"
                | "BluetoothA2DP"
                | "BluetoothHFP"
                | "BluetoothLE"
                | "HDMI"
                | "AirPlay"
        ) {
            return Some(route_from_apple_port(&name));
        }
    }
    Some(AudioOutputRoute::Speaker)
}

#[cfg(target_os = "android")]
fn android_current_route() -> Option<AudioOutputRoute> {
    use jni::objects::JValue;
    use jni::{Env, jni_sig, jni_str};

    let app = crate::platform::android::android_app()?;
    let Some((vm, act_ptr)) = crate::platform::android::jni_vm_and_activity(app) else {
        return None;
    };
    vm.attach_current_thread(
        |env: &mut Env<'_>| -> Result<Option<AudioOutputRoute>, jni::errors::Error> {
            let result = (|| -> Result<Option<AudioOutputRoute>, jni::errors::Error> {
                let activity = crate::platform::android::activity_ref(env, act_ptr);
                let audio: jni::objects::JObject = env.new_string("audio")?.into();
                let manager = env
                    .call_method(
                        &*activity,
                        jni_str!("getSystemService"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                        &[JValue::Object(&audio)],
                    )?
                    .l()?;
                if manager.is_null() {
                    return Ok(None);
                }
                let devices = env
                    .call_method(
                        &manager,
                        jni_str!("getDevices"),
                        jni_sig!("(I)[Landroid/media/AudioDeviceInfo;"),
                        &[JValue::Int(2)], // AudioManager.GET_DEVICES_OUTPUTS
                    )?
                    .l()?;
                if devices.is_null() {
                    return Ok(None);
                }
                let array =
                    env.cast_local::<jni::objects::JObjectArray<jni::objects::JObject>>(devices)?;
                let len = array.len(env)?;
                for index in 0..len {
                    let device = array.get_element(env, index)?;
                    if device.is_null() {
                        continue;
                    }
                    let device_type = env
                        .call_method(&device, jni_str!("getType"), jni_sig!("()I"), &[])?
                        .i()?;
                    let route = route_from_android_device_type(device_type);
                    if route != AudioOutputRoute::Speaker {
                        return Ok(Some(route));
                    }
                }
                Ok(Some(AudioOutputRoute::Speaker))
            })();
            let _ = crate::platform::clear_and_describe_exception(env);
            result
        },
    )
    .ok()
    .flatten()
}

/// C-ABI bridge used by native audio route observers to report a route
/// (0 = speaker, 1 = wired headphones, 2 = bluetooth, 3 = external, -1 = unknown).
#[unsafe(no_mangle)]
pub extern "C" fn ame_audio_report_route(raw: i32) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if raw < 0 {
            HOST_AUDIO_ROUTE.store(ROUTE_UNKNOWN, Ordering::Release);
            return;
        }
        if let Some(route) = route_from_u8(raw.clamp(0, 3) as u8) {
            report_audio_output_route(route);
        }
    }));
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

#[cfg(test)]
mod native_route_tests {
    use super::*;

    #[test]
    fn maps_apple_audio_session_ports() {
        assert_eq!(route_from_apple_port("Speaker"), AudioOutputRoute::Speaker);
        assert_eq!(route_from_apple_port("Receiver"), AudioOutputRoute::Speaker);
        assert_eq!(
            route_from_apple_port("Headphones"),
            AudioOutputRoute::WiredHeadphones
        );
        assert_eq!(
            route_from_apple_port("USBAudio"),
            AudioOutputRoute::WiredHeadphones
        );
        assert_eq!(
            route_from_apple_port("BluetoothA2DP"),
            AudioOutputRoute::Bluetooth
        );
        assert_eq!(
            route_from_apple_port("BluetoothHFP"),
            AudioOutputRoute::Bluetooth
        );
        assert_eq!(
            route_from_apple_port("BluetoothLE"),
            AudioOutputRoute::Bluetooth
        );
        assert_eq!(route_from_apple_port("HDMI"), AudioOutputRoute::External);
        assert_eq!(route_from_apple_port("AirPlay"), AudioOutputRoute::External);
        assert_eq!(route_from_apple_port("Unknown"), AudioOutputRoute::Speaker);
    }

    #[test]
    fn maps_android_audio_device_types() {
        assert_eq!(
            route_from_android_device_type(ANDROID_TYPE_BUILTIN_SPEAKER),
            AudioOutputRoute::Speaker
        );
        assert_eq!(
            route_from_android_device_type(ANDROID_TYPE_BUILTIN_EARPIECE),
            AudioOutputRoute::Speaker
        );
        assert_eq!(
            route_from_android_device_type(ANDROID_TYPE_WIRED_HEADPHONES),
            AudioOutputRoute::WiredHeadphones
        );
        assert_eq!(
            route_from_android_device_type(ANDROID_TYPE_USB_HEADSET),
            AudioOutputRoute::WiredHeadphones
        );
        assert_eq!(
            route_from_android_device_type(ANDROID_TYPE_BLUETOOTH_A2DP),
            AudioOutputRoute::Bluetooth
        );
        assert_eq!(
            route_from_android_device_type(ANDROID_TYPE_BLE_HEADSET),
            AudioOutputRoute::Bluetooth
        );
        assert_eq!(
            route_from_android_device_type(ANDROID_TYPE_HDMI),
            AudioOutputRoute::External
        );
    }
}
