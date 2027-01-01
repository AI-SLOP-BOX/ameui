//! Opt-in Picture-in-Picture (PiP) API contract.
//!
//! Models iOS/macOS `AVPictureInPictureController` and Android
//! `PictureInPictureParams` enter/exit requests and lifecycle state tracking.
//!
//! Integration notes:
//! - iOS: the host app must declare `UIBackgroundModes: audio` in `Info.plist`
//!   so PiP video keeps playing while the app is backgrounded. The Swift
//!   reference controller lives in `swift/Mobile/AmePiPController.swift`.
//! - Android: the activity must set `android:supportsPictureInPicture="true"`
//!   and handle `android:configChanges="screenSize|smallestScreenSize|screenLayout|orientation"`.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Current PiP lifecycle state reported by the host platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PipState {
    #[default]
    Inactive,
    Starting,
    Active,
    Stopping,
}

impl PipState {
    /// Returns `true` when PiP mode is active.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }

    /// Returns `true` when PiP is entering or exiting.
    #[must_use]
    pub const fn is_transitioning(self) -> bool {
        matches!(self, Self::Starting | Self::Stopping)
    }
}

/// Aspect ratio hint for a Picture-in-Picture window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipAspectRatio {
    pub width: u32,
    pub height: u32,
}

impl PipAspectRatio {
    /// Returns `true` when both `width` and `height` are strictly positive.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.width > 0 && self.height > 0
    }

    /// Returns `width / height` as `f32` when valid.
    #[must_use]
    pub fn as_f32(self) -> Option<f32> {
        self.is_valid()
            .then_some(self.width as f32 / self.height as f32)
    }
}

impl Default for PipAspectRatio {
    fn default() -> Self {
        Self {
            width: 16,
            height: 9,
        }
    }
}

/// Errors reported when entering or exiting PiP mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipError {
    /// PiP is not supported on the current host or configuration.
    Unsupported,
    /// Invalid aspect ratio (zero width or height).
    InvalidAspectRatio,
    /// Host backend returned an error description.
    Backend(String),
}

/// Callback invoked when the PiP lifecycle state changes.
pub type PipStateListener = Arc<dyn Fn(PipState) + Send + Sync>;

/// Host backend contract for Picture-in-Picture control.
pub trait PictureInPictureBackend: Send + Sync {
    /// Returns whether PiP is supported on the current host.
    fn is_supported(&self) -> bool;

    /// Requests entering PiP mode with the given `aspect_ratio`.
    fn enter_pip(&self, aspect_ratio: PipAspectRatio) -> Result<(), PipError>;

    /// Requests exiting PiP mode.
    fn exit_pip(&self) -> Result<(), PipError>;

    /// Returns the current PiP lifecycle state.
    fn state(&self) -> PipState;

    /// Requests entering PiP mode with extended options (size constraints and
    /// action buttons). The default validates `options` and forwards the
    /// aspect ratio to [`Self::enter_pip`].
    fn enter_pip_with_options(&self, options: &PipOptions) -> Result<(), PipError> {
        options.validate()?;
        self.enter_pip(options.aspect_ratio)
    }

    /// Registers the application callback receiving PiP events.
    fn set_event_listener(&self, _listener: Option<PipEventListener>) {}

    /// Forwards a user-triggered action button press to the backend.
    fn dispatch_action(&self, _action: PipAction) -> Result<(), PipError> {
        Err(PipError::Unsupported)
    }
}

static AUTO_ENTER_ON_BACKGROUND: AtomicBool = AtomicBool::new(false);
static REPORTED_PIP_STATE: AtomicU8 = AtomicU8::new(0);
static PIP_STATE_LISTENER: OnceLock<Mutex<Option<PipStateListener>>> = OnceLock::new();

fn pip_state_listener_slot() -> &'static Mutex<Option<PipStateListener>> {
    PIP_STATE_LISTENER.get_or_init(|| Mutex::new(None))
}

fn pip_state_to_u8(state: PipState) -> u8 {
    match state {
        PipState::Inactive => 0,
        PipState::Starting => 1,
        PipState::Active => 2,
        PipState::Stopping => 3,
    }
}

fn pip_state_from_u8(raw: u8) -> PipState {
    match raw {
        1 => PipState::Starting,
        2 => PipState::Active,
        3 => PipState::Stopping,
        _ => PipState::Inactive,
    }
}

/// Enables or disables automatic PiP entry when the app moves to the
/// background. On Android this maps to `PictureInPictureParams.Builder
/// .setAutoEnterEnabled` on API 31+.
pub fn set_auto_enter_enabled(enabled: bool) {
    AUTO_ENTER_ON_BACKGROUND.store(enabled, Ordering::Release);
    #[cfg(target_os = "android")]
    {
        android_set_auto_enter(enabled);
    }
}

/// Returns whether automatic PiP entry on background is enabled.
#[must_use]
pub fn auto_enter_enabled() -> bool {
    AUTO_ENTER_ON_BACKGROUND.load(Ordering::Acquire)
}

/// Installs (or clears) the process-wide PiP state change listener.
pub fn set_pip_state_listener(listener: Option<PipStateListener>) {
    if let Ok(mut slot) = pip_state_listener_slot().lock() {
        *slot = listener;
    }
}

/// Returns the most recently reported PiP state.
#[must_use]
pub fn pip_state() -> PipState {
    pip_state_from_u8(REPORTED_PIP_STATE.load(Ordering::Acquire))
}

/// Updates the reported PiP state and notifies the state listener.
///
/// Native Swift/Kotlin adapters call this from delegate callbacks
/// (`willStart` / `didStart` / `willStop` / `didStop`,
/// `onPictureInPictureModeChanged`).
pub fn report_pip_state(state: PipState) {
    let previous =
        pip_state_from_u8(REPORTED_PIP_STATE.swap(pip_state_to_u8(state), Ordering::AcqRel));
    if previous == state {
        return;
    }
    let listener = pip_state_listener_slot()
        .lock()
        .ok()
        .and_then(|slot| slot.clone());
    if let Some(listener) = listener {
        listener(state);
    }
}

/// Clamps a `width / height` ratio into Android's valid PiP range
/// (`1 / 2.39 ..= 2.39`) and returns it as a reduced rational.
#[must_use]
pub fn clamp_android_aspect_ratio(width: u32, height: u32) -> Option<(i32, i32)> {
    if width == 0 || height == 0 {
        return None;
    }
    // 2.39 expressed as the rational 239 / 100 for exact integer comparison.
    let (mut num, mut den) = (width as i64, height as i64);
    if num * 100 > den * 239 {
        (num, den) = (239, 100);
    } else if den * 100 > num * 239 {
        (num, den) = (100, 239);
    }
    let gcd = {
        let (mut a, mut b) = (num, den);
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a.max(1)
    };
    num /= gcd;
    den /= gcd;
    Some((num as i32, den as i32))
}

type HostPictureInPictureBackend = std::sync::Arc<dyn PictureInPictureBackend>;

static HOST_PICTURE_IN_PICTURE_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostPictureInPictureBackend>>,
> = std::sync::OnceLock::new();

fn host_picture_in_picture_slot() -> &'static std::sync::Mutex<Option<HostPictureInPictureBackend>>
{
    HOST_PICTURE_IN_PICTURE_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_picture_in_picture_backend() -> Option<HostPictureInPictureBackend> {
    let slot = host_picture_in_picture_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host Picture-in-Picture backend (for example an
/// iOS/macOS `AVPictureInPictureController` or Android `PictureInPictureParams`
/// shim). Registering `None` clears the host backend, causing
/// [`NativePictureInPictureBackend`] to report unsupported / inactive.
pub fn register_host_picture_in_picture_backend(
    backend: Option<std::sync::Arc<dyn PictureInPictureBackend>>,
) {
    if let Ok(mut slot) = host_picture_in_picture_slot().lock() {
        *slot = backend;
    }
}

/// Native Picture-in-Picture backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards support query, enter/exit, and state.
/// - No adapter registered: reports unsupported and [`PipState::Inactive`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativePictureInPictureBackend;

impl PictureInPictureBackend for NativePictureInPictureBackend {
    fn is_supported(&self) -> bool {
        if let Some(backend) = host_picture_in_picture_backend() {
            return backend.is_supported();
        }
        platform_pip_supported()
    }

    fn enter_pip(&self, aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
        if !aspect_ratio.is_valid() {
            return Err(PipError::InvalidAspectRatio);
        }
        if let Some(backend) = host_picture_in_picture_backend() {
            return backend.enter_pip(aspect_ratio);
        }
        platform_pip_enter(aspect_ratio)
    }

    fn exit_pip(&self) -> Result<(), PipError> {
        if let Some(backend) = host_picture_in_picture_backend() {
            return backend.exit_pip();
        }
        platform_pip_exit()
    }

    fn state(&self) -> PipState {
        if let Some(backend) = host_picture_in_picture_backend() {
            return backend.state();
        }
        pip_state()
    }

    fn enter_pip_with_options(&self, options: &PipOptions) -> Result<(), PipError> {
        options.validate()?;
        let Some(backend) = host_picture_in_picture_backend() else {
            return self.enter_pip(options.aspect_ratio);
        };
        backend.enter_pip_with_options(options)
    }

    fn set_event_listener(&self, listener: Option<PipEventListener>) {
        if let Some(backend) = host_picture_in_picture_backend() {
            backend.set_event_listener(listener);
        }
    }

    fn dispatch_action(&self, action: PipAction) -> Result<(), PipError> {
        host_picture_in_picture_backend()
            .ok_or(PipError::Unsupported)?
            .dispatch_action(action)
    }
}

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn ame_ios_pip_is_supported() -> bool;
    fn ame_ios_pip_enter(width: u32, height: u32) -> bool;
    fn ame_ios_pip_exit() -> bool;
    fn ame_ios_pip_set_auto_enter(enabled: bool);
}

fn platform_pip_supported() -> bool {
    #[cfg(target_os = "ios")]
    {
        // SAFETY: implemented by the Swift helper linked into the iOS host app.
        return unsafe { ame_ios_pip_is_supported() };
    }
    #[cfg(target_os = "android")]
    {
        return android_pip_supported();
    }
    #[allow(unreachable_code)]
    false
}

fn platform_pip_enter(aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
    #[cfg(target_os = "ios")]
    {
        // SAFETY: implemented by the Swift helper linked into the iOS host app.
        if unsafe { ame_ios_pip_enter(aspect_ratio.width, aspect_ratio.height) } {
            report_pip_state(PipState::Starting);
            return Ok(());
        }
        return Err(PipError::Unsupported);
    }
    #[cfg(target_os = "android")]
    {
        return android_enter_pip(aspect_ratio);
    }
    #[allow(unreachable_code)]
    {
        let _ = aspect_ratio;
        Err(PipError::Unsupported)
    }
}

fn platform_pip_exit() -> Result<(), PipError> {
    #[cfg(target_os = "ios")]
    {
        // SAFETY: implemented by the Swift helper linked into the iOS host app.
        if unsafe { ame_ios_pip_exit() } {
            report_pip_state(PipState::Stopping);
            return Ok(());
        }
        return Err(PipError::Unsupported);
    }
    #[cfg(target_os = "android")]
    {
        return android_exit_pip();
    }
    #[allow(unreachable_code)]
    Err(PipError::Unsupported)
}

/// Returns whether `PictureInPictureParams.Builder.setAutoEnterEnabled` is
/// available on the given Android API level.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) const fn android_auto_enter_supported(sdk_int: i32) -> bool {
    sdk_int >= 31
}

#[cfg(target_os = "android")]
fn android_call_boolean(method: &str, args: &[jni::objects::JValue<'_>]) -> Option<bool> {
    use jni::objects::JObject;
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let app = crate::platform::android::android_app()?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return None;
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    vm.attach_current_thread(|env: &mut Env<'_>| -> Result<bool, JniErr> {
        let result = (|| -> Result<bool, JniErr> {
            let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let value = match method {
                "supported" => {
                    let pm = env
                        .call_method(
                            &*activity,
                            jni_str!("getPackageManager"),
                            jni_sig!("()Landroid/content/pm/PackageManager;"),
                            &[],
                        )?
                        .l()?;
                    let feature: JObject = env
                        .new_string("android.software.picture_in_picture")?
                        .into();
                    env.call_method(
                        &pm,
                        jni_str!("hasSystemFeature"),
                        jni_sig!("(Ljava/lang/String;)Z"),
                        &[jni::objects::JValue::Object(&feature)],
                    )?
                    .z()?
                }
                "enter" => env
                    .call_method(
                        &*activity,
                        jni_str!("enterPictureInPictureMode"),
                        jni_sig!("(Landroid/app/PictureInPictureParams;)Z"),
                        args,
                    )?
                    .z()?,
                _ => false,
            };
            let _ = crate::platform::clear_and_describe_exception(env);
            Ok(value)
        })();
        let _ = crate::platform::clear_and_describe_exception(env);
        result
    })
    .ok()
}

#[cfg(target_os = "android")]
fn android_pip_supported() -> bool {
    android_call_boolean("supported", &[]).unwrap_or(false)
}

#[cfg(target_os = "android")]
fn android_enter_pip(aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let Some((num, den)) = clamp_android_aspect_ratio(aspect_ratio.width, aspect_ratio.height)
    else {
        return Err(PipError::InvalidAspectRatio);
    };
    let app = crate::platform::android::android_app().ok_or(PipError::Unsupported)?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return Err(PipError::Unsupported);
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    let auto_enter = auto_enter_enabled();
    let outcome = vm.attach_current_thread(|env: &mut Env<'_>| -> Result<bool, JniErr> {
        let result = (|| -> Result<bool, JniErr> {
            let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let ratio = env.new_object(
                jni_str!("android/util/Rational"),
                jni_sig!("(II)V"),
                &[JValue::Int(num), JValue::Int(den)],
            )?;
            let builder = env.new_object(
                jni_str!("android/app/PictureInPictureParams$Builder"),
                jni_sig!("()V"),
                &[],
            )?;
            env.call_method(
                &builder,
                jni_str!("setAspectRatio"),
                jni_sig!("(Landroid/util/Rational;)Landroid/app/PictureInPictureParams$Builder;"),
                &[JValue::Object(&ratio)],
            )?;
            if auto_enter {
                let sdk = env
                    .get_static_field(
                        jni_str!("android/os/Build$VERSION"),
                        jni_str!("SDK_INT"),
                        jni_sig!("I"),
                    )?
                    .i()?;
                if android_auto_enter_supported(sdk) {
                    let set_auto = env.call_method(
                        &builder,
                        jni_str!("setAutoEnterEnabled"),
                        jni_sig!("(Z)Landroid/app/PictureInPictureParams$Builder;"),
                        &[JValue::Bool(auto_enter)],
                    );
                    if set_auto.is_err() {
                        let _ = crate::platform::clear_and_describe_exception(env);
                    }
                }
            }
            let params = env
                .call_method(
                    &builder,
                    jni_str!("build"),
                    jni_sig!("()Landroid/app/PictureInPictureParams;"),
                    &[],
                )?
                .l()?;
            let entered = env
                .call_method(
                    &*activity,
                    jni_str!("enterPictureInPictureMode"),
                    jni_sig!("(Landroid/app/PictureInPictureParams;)Z"),
                    &[JValue::Object(&params)],
                )?
                .z()?;
            Ok(entered)
        })();
        let _ = crate::platform::clear_and_describe_exception(env);
        result
    });
    match outcome {
        Ok(true) => {
            report_pip_state(PipState::Starting);
            Ok(())
        }
        _ => Err(PipError::Backend(
            "failed to enter Picture-in-Picture mode".to_string(),
        )),
    }
}

#[cfg(target_os = "android")]
fn android_exit_pip() -> Result<(), PipError> {
    // Android exposes no public Activity method to leave Picture-in-Picture
    // programmatically; the system close action is the supported path.
    Err(PipError::Unsupported)
}

#[cfg(target_os = "android")]
fn android_set_auto_enter(enabled: bool) {
    use jni::objects::JValue;
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let Some(app) = crate::platform::android::android_app() else {
        return;
    };
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return;
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    let _ = vm.attach_current_thread(|env: &mut Env<'_>| -> Result<(), JniErr> {
        let _ = (|| -> Result<(), JniErr> {
            let sdk = env
                .get_static_field(
                    jni_str!("android/os/Build$VERSION"),
                    jni_str!("SDK_INT"),
                    jni_sig!("I"),
                )?
                .i()?;
            if !android_auto_enter_supported(sdk) {
                return Ok(());
            }
            let activity =
                ManuallyDrop::new(unsafe { jni::objects::JObject::from_raw(env, act_ptr) });
            let builder = env.new_object(
                jni_str!("android/app/PictureInPictureParams$Builder"),
                jni_sig!("()V"),
                &[],
            )?;
            env.call_method(
                &builder,
                jni_str!("setAutoEnterEnabled"),
                jni_sig!("(Z)Landroid/app/PictureInPictureParams$Builder;"),
                &[JValue::Bool(enabled)],
            )?;
            let params = env
                .call_method(
                    &builder,
                    jni_str!("build"),
                    jni_sig!("()Landroid/app/PictureInPictureParams;"),
                    &[],
                )?
                .l()?;
            env.call_method(
                &*activity,
                jni_str!("setPictureInPictureParams"),
                jni_sig!("(Landroid/app/PictureInPictureParams;)V"),
                &[JValue::Object(&params)],
            )?;
            Ok(())
        })();
        let _ = crate::platform::clear_and_describe_exception(env);
        Ok(())
    });
}

/// Validates `aspect_ratio` before forwarding `enter_pip` to `backend`.
pub fn enter_pip_validated(
    backend: &dyn PictureInPictureBackend,
    aspect_ratio: PipAspectRatio,
) -> Result<(), PipError> {
    if !aspect_ratio.is_valid() {
        return Err(PipError::InvalidAspectRatio);
    }
    backend.enter_pip(aspect_ratio)
}

/// Default no-op backend for platforms without PiP support.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPictureInPictureBackend;

impl PictureInPictureBackend for NoopPictureInPictureBackend {
    fn is_supported(&self) -> bool {
        false
    }

    fn enter_pip(&self, _aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
        Err(PipError::Unsupported)
    }

    fn exit_pip(&self) -> Result<(), PipError> {
        Err(PipError::Unsupported)
    }

    fn state(&self) -> PipState {
        PipState::Inactive
    }
}

#[path = "picture_in_picture/part01.rs"]
mod part01;
#[allow(unused_imports)]
pub(crate) use part01::*;
#[path = "picture_in_picture/part02.rs"]
mod part02;
pub use part02::*;
#[path = "picture_in_picture/part03.rs"]
mod part03;
pub use part03::*;
