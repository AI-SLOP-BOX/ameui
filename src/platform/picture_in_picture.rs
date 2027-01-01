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
            let _ = env.exception_clear();
            Ok(value)
        })();
        let _ = env.exception_clear();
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
                        let _ = env.exception_clear();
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
        let _ = env.exception_clear();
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
        let _ = env.exception_clear();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_auto_enter_requires_api_31() {
        assert!(!android_auto_enter_supported(30));
        assert!(android_auto_enter_supported(31));
        assert!(android_auto_enter_supported(34));
    }

    #[test]
    fn noop_pip_backend_reports_unsupported() {
        let backend = NoopPictureInPictureBackend;
        let ratio = PipAspectRatio::default();
        assert_eq!((ratio.width, ratio.height), (16, 9));
        assert!(ratio.is_valid());
        assert!(ratio.as_f32().unwrap() > 1.7);
        assert!(!backend.is_supported());
        assert_eq!(backend.state(), PipState::Inactive);
        assert!(!PipState::Inactive.is_active());
        assert!(PipState::Starting.is_transitioning());
        assert_eq!(backend.enter_pip(ratio), Err(PipError::Unsupported));
        assert_eq!(
            enter_pip_validated(
                &backend,
                PipAspectRatio {
                    width: 0,
                    height: 9,
                },
            ),
            Err(PipError::InvalidAspectRatio)
        );
        assert_eq!(backend.exit_pip(), Err(PipError::Unsupported));
    }
}

/// Picture-in-Picture backend selection policy (#2616).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PipMode {
    /// Platform default: OS-native PiP where available (macOS, Windows, iOS,
    /// Android) and the built-in floating window on Linux.
    #[default]
    Auto,
    /// Force the OS-native PiP API; unsupported hosts return
    /// [`PipError::Unsupported`].
    Native,
    /// Use an application-provided or host-registered backend, overriding the
    /// platform default even where native PiP exists.
    Custom,
}

/// Logical size constraint (`width` × `height` in logical pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipSize {
    pub width: u32,
    pub height: u32,
}

impl PipSize {
    /// Returns `true` when both dimensions are strictly positive.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// Action button exposed inside the PiP surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipAction {
    PlayPause,
    Mute,
    RestoreToWindow,
    Close,
    /// Application-defined action identifier.
    Custom(String),
}

/// Extended PiP options: aspect ratio, size constraints, and action buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PipOptions {
    pub aspect_ratio: PipAspectRatio,
    pub min_size: Option<PipSize>,
    pub max_size: Option<PipSize>,
    pub initial_size: Option<PipSize>,
    pub actions: Vec<PipAction>,
}

impl Default for PipOptions {
    fn default() -> Self {
        Self {
            aspect_ratio: PipAspectRatio::default(),
            min_size: Some(PipSize {
                width: 160,
                height: 90,
            }),
            max_size: None,
            initial_size: Some(PipSize {
                width: 320,
                height: 180,
            }),
            actions: vec![
                PipAction::PlayPause,
                PipAction::RestoreToWindow,
                PipAction::Close,
            ],
        }
    }
}

impl PipOptions {
    /// Validates the aspect ratio, sizes, and custom action identifiers.
    pub fn validate(&self) -> Result<(), PipError> {
        if !self.aspect_ratio.is_valid() {
            return Err(PipError::InvalidAspectRatio);
        }
        if self.min_size.is_some_and(|s| !s.is_valid())
            || self.max_size.is_some_and(|s| !s.is_valid())
            || self.initial_size.is_some_and(|s| !s.is_valid())
        {
            return Err(PipError::Backend(
                "PiP size constraints must be positive".to_string(),
            ));
        }
        if let (Some(min), Some(max)) = (self.min_size, self.max_size) {
            if min.width > max.width || min.height > max.height {
                return Err(PipError::Backend(
                    "PiP min_size exceeds max_size".to_string(),
                ));
            }
        }
        if self
            .actions
            .iter()
            .any(|action| matches!(action, PipAction::Custom(id) if id.trim().is_empty()))
        {
            return Err(PipError::Backend(
                "PiP custom action id must not be empty".to_string(),
            ));
        }
        Ok(())
    }
}

/// Events emitted by a PiP backend towards the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipEvent {
    StateChanged(PipState),
    PlayPause,
    MuteChanged(bool),
    RestoreRequested,
    CloseRequested,
    Action(String),
}

/// Application callback receiving PiP events.
pub type PipEventListener = std::sync::Arc<dyn Fn(PipEvent) + Send + Sync>;

/// Presentation chosen for Linux PiP windows (#2616).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipPresentation {
    /// Owned always-on-top borderless mini window (X11, or Wayland with a
    /// compositor that supports toplevel placement).
    NativeWindow,
    /// Client-side floating overlay drawn inside the main app surface.
    InAppOverlay,
}

/// Selects the Linux PiP presentation. X11 supports `_NET_WM_STATE_ABOVE` and
/// arbitrary placement, so it uses a native mini window. Wayland forbids
/// client-side placement/always-on-top, so it falls back to the in-app overlay
/// unless the compositor advertises toplevel positioning support.
#[must_use]
pub const fn linux_pip_presentation(
    is_wayland: bool,
    compositor_supports_toplevel_positioning: bool,
) -> PipPresentation {
    if !is_wayland || compositor_supports_toplevel_positioning {
        PipPresentation::NativeWindow
    } else {
        PipPresentation::InAppOverlay
    }
}

/// Which screen corner a floating PiP window is snapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PipCorner {
    TopLeft,
    TopRight,
    #[default]
    BottomRight,
    BottomLeft,
}

/// Pure geometry state for the built-in Linux floating PiP window: drag
/// movement, aspect-ratio-locked resizing, corner snapping, and the hover
/// control overlay toggle.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatingPipWindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub aspect_ratio: PipAspectRatio,
    pub corner: PipCorner,
    pub controls_visible: bool,
}

impl FloatingPipWindowState {
    /// Creates a floating window anchored to a corner of `screen_width` ×
    /// `screen_height` with the requested aspect ratio and base width.
    #[must_use]
    pub fn new(
        screen_width: f32,
        screen_height: f32,
        aspect_ratio: PipAspectRatio,
        width: f32,
        corner: PipCorner,
    ) -> Self {
        let ratio = aspect_ratio.as_f32().unwrap_or(16.0 / 9.0);
        let width = width.max(1.0);
        let height = (width / ratio).max(1.0);
        let mut state = Self {
            x: 0.0,
            y: 0.0,
            width,
            height,
            aspect_ratio,
            corner,
            controls_visible: false,
        };
        state.snap_to_corner(screen_width, screen_height, corner);
        state
    }

    /// Snaps the window to `corner` with a 16px screen margin.
    pub fn snap_to_corner(&mut self, screen_width: f32, screen_height: f32, corner: PipCorner) {
        const MARGIN: f32 = 16.0;
        self.corner = corner;
        self.x = match corner {
            PipCorner::TopLeft | PipCorner::BottomLeft => MARGIN,
            PipCorner::TopRight | PipCorner::BottomRight => {
                (screen_width - self.width - MARGIN).max(0.0)
            }
        };
        self.y = match corner {
            PipCorner::TopLeft | PipCorner::TopRight => MARGIN,
            PipCorner::BottomLeft | PipCorner::BottomRight => {
                (screen_height - self.height - MARGIN).max(0.0)
            }
        };
    }

    /// Moves the window by a drag delta, clamped inside the screen.
    pub fn drag_by(&mut self, dx: f32, dy: f32, screen_width: f32, screen_height: f32) {
        self.x = (self.x + dx).clamp(0.0, (screen_width - self.width).max(0.0));
        self.y = (self.y + dy).clamp(0.0, (screen_height - self.height).max(0.0));
    }

    /// Resizes while preserving the configured aspect ratio, clamped to the
    /// optional min/max sizes and the screen.
    pub fn resize(&mut self, width: f32, screen_width: f32, screen_height: f32) {
        let ratio = self.aspect_ratio.as_f32().unwrap_or(16.0 / 9.0);
        let width = width
            .clamp(1.0, (screen_width).max(1.0))
            .min((screen_height * ratio).max(1.0));
        self.width = width;
        self.height = (width / ratio).max(1.0);
        self.x = self.x.clamp(0.0, (screen_width - self.width).max(0.0));
        self.y = self.y.clamp(0.0, (screen_height - self.height).max(0.0));
    }

    /// Sets hover overlay visibility.
    pub fn set_hover(&mut self, hovered: bool) {
        self.controls_visible = hovered;
    }

    /// Returns `true` when the point lies on the hover control strip.
    #[must_use]
    pub fn controls_hit_test(&self, rel_y: f32) -> bool {
        self.controls_visible && (0.0..=40.0).contains(&rel_y)
    }
}

/// Built-in Linux floating PiP backend: always-on-top, borderless,
/// aspect-ratio-locked window capturing play/pause, restore, and close
/// actions.
#[derive(Debug, Default)]
pub struct FloatingPipBackend {
    inner: std::sync::Mutex<FloatingPipBackendInner>,
}

struct FloatingPipBackendInner {
    state: PipState,
    options: PipOptions,
    listener: Option<PipEventListener>,
}

impl std::fmt::Debug for FloatingPipBackendInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FloatingPipBackendInner")
            .field("state", &self.state)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl Default for FloatingPipBackendInner {
    fn default() -> Self {
        Self {
            state: PipState::Inactive,
            options: PipOptions::default(),
            listener: None,
        }
    }
}

impl FloatingPipBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl PictureInPictureBackend for FloatingPipBackend {
    fn is_supported(&self) -> bool {
        true
    }

    fn enter_pip(&self, aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
        if !aspect_ratio.is_valid() {
            return Err(PipError::InvalidAspectRatio);
        }
        self.enter_pip_with_options(&PipOptions {
            aspect_ratio,
            ..PipOptions::default()
        })
    }

    fn enter_pip_with_options(&self, options: &PipOptions) -> Result<(), PipError> {
        options.validate()?;
        let listener = {
            let Ok(mut inner) = self.inner.lock() else {
                return Err(PipError::Backend("PiP lock poisoned".to_string()));
            };
            if inner.state.is_active() {
                return Err(PipError::Backend("PiP is already active".to_string()));
            }
            inner.options = options.clone();
            inner.state = PipState::Active;
            inner.listener.clone()
        };
        if let Some(listener) = listener {
            listener(PipEvent::StateChanged(PipState::Active));
        }
        Ok(())
    }

    fn exit_pip(&self) -> Result<(), PipError> {
        let listener = {
            let Ok(mut inner) = self.inner.lock() else {
                return Err(PipError::Backend("PiP lock poisoned".to_string()));
            };
            if !inner.state.is_active() {
                return Err(PipError::Backend("PiP is not active".to_string()));
            }
            inner.state = PipState::Inactive;
            inner.listener.clone()
        };
        if let Some(listener) = listener {
            listener(PipEvent::StateChanged(PipState::Inactive));
        }
        Ok(())
    }

    fn state(&self) -> PipState {
        self.inner
            .lock()
            .map(|i| i.state)
            .unwrap_or(PipState::Inactive)
    }

    fn set_event_listener(&self, listener: Option<PipEventListener>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.listener = listener;
        }
    }

    fn dispatch_action(&self, action: PipAction) -> Result<(), PipError> {
        let listener = {
            let Ok(inner) = self.inner.lock() else {
                return Err(PipError::Backend("PiP lock poisoned".to_string()));
            };
            if !inner.state.is_active() {
                return Err(PipError::Backend("PiP is not active".to_string()));
            }
            if !inner.options.actions.contains(&action) {
                return Err(PipError::Backend(
                    "action is not enabled in PipOptions".to_string(),
                ));
            }
            inner.listener.clone()
        };
        let event = match action {
            PipAction::PlayPause => PipEvent::PlayPause,
            PipAction::Mute => PipEvent::MuteChanged(true),
            PipAction::RestoreToWindow => PipEvent::RestoreRequested,
            PipAction::Close => PipEvent::CloseRequested,
            PipAction::Custom(id) => PipEvent::Action(id),
        };
        if let Some(listener) = listener {
            listener(event);
        }
        Ok(())
    }
}

/// Resolves the PiP backend for `mode` (#2616).
///
/// - [`PipMode::Native`] always picks the OS-native host backend; when no host
///   adapter is registered (including Linux) the backend reports
///   [`PipError::Unsupported`].
/// - [`PipMode::Custom`] prefers the app-supplied backend, falling back to the
///   host-native backend when none is supplied.
/// - [`PipMode::Auto`] uses the built-in floating window on Linux and the
///   native host backend elsewhere.
#[must_use]
pub fn resolve_pip_backend(
    mode: PipMode,
    custom: Option<std::sync::Arc<dyn PictureInPictureBackend>>,
    linux_floating: Option<std::sync::Arc<dyn PictureInPictureBackend>>,
) -> std::sync::Arc<dyn PictureInPictureBackend> {
    match mode {
        PipMode::Custom => {
            custom.unwrap_or_else(|| std::sync::Arc::new(NativePictureInPictureBackend))
        }
        PipMode::Native => std::sync::Arc::new(NativePictureInPictureBackend),
        PipMode::Auto => {
            if cfg!(target_os = "linux") {
                linux_floating.unwrap_or_else(|| std::sync::Arc::new(FloatingPipBackend::new()))
            } else {
                std::sync::Arc::new(NativePictureInPictureBackend)
            }
        }
    }
}

#[cfg(test)]
mod pip_mode_tests {
    use super::*;

    #[test]
    fn options_validation_and_defaults() {
        let options = PipOptions::default();
        assert!(options.validate().is_ok());
        assert_eq!(options.actions.len(), 3);
        let mut bad = options.clone();
        bad.min_size = Some(PipSize {
            width: 0,
            height: 0,
        });
        assert!(bad.validate().is_err());
        let mut bad_ratio = options;
        bad_ratio.aspect_ratio = PipAspectRatio {
            width: 0,
            height: 9,
        };
        assert_eq!(bad_ratio.validate(), Err(PipError::InvalidAspectRatio));
    }

    #[test]
    fn floating_backend_lifecycle_and_events() {
        let backend = FloatingPipBackend::new();
        assert!(backend.is_supported());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        backend.set_event_listener(Some(std::sync::Arc::new(move |event| {
            sink.lock().unwrap().push(event);
        })));
        backend.enter_pip(PipAspectRatio::default()).unwrap();
        assert_eq!(backend.state(), PipState::Active);
        assert!(backend.enter_pip(PipAspectRatio::default()).is_err());
        backend.dispatch_action(PipAction::PlayPause).unwrap();
        backend.dispatch_action(PipAction::Close).unwrap();
        assert!(
            backend
                .dispatch_action(PipAction::Custom("x".into()))
                .is_err()
        );
        backend.exit_pip().unwrap();
        assert_eq!(backend.state(), PipState::Inactive);
        let seen = seen.lock().unwrap();
        assert_eq!(
            *seen,
            vec![
                PipEvent::StateChanged(PipState::Active),
                PipEvent::PlayPause,
                PipEvent::CloseRequested,
                PipEvent::StateChanged(PipState::Inactive),
            ]
        );
    }

    #[test]
    fn floating_backend_listeners_can_reenter_without_deadlock() {
        let backend = std::sync::Arc::new(FloatingPipBackend::new());
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&events);
        let handle = std::sync::Arc::clone(&backend);
        let exited = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        backend.set_event_listener(Some(std::sync::Arc::new(move |event| {
            sink.lock().unwrap().push(event.clone());
            if event == PipEvent::StateChanged(PipState::Active)
                && !exited.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                assert_eq!(handle.state(), PipState::Active);
                handle.exit_pip().unwrap();
            } else if event == PipEvent::CloseRequested {
                assert_eq!(handle.state(), PipState::Active);
            }
        })));
        backend.enter_pip(PipAspectRatio::default()).unwrap();
        assert_eq!(backend.state(), PipState::Inactive);
        backend.enter_pip(PipAspectRatio::default()).unwrap();
        backend.dispatch_action(PipAction::Close).unwrap();
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                PipEvent::StateChanged(PipState::Active),
                PipEvent::StateChanged(PipState::Inactive),
                PipEvent::StateChanged(PipState::Active),
                PipEvent::CloseRequested,
            ]
        );
    }

    #[test]
    fn linux_presentation_fallback_policy() {
        assert_eq!(
            linux_pip_presentation(false, false),
            PipPresentation::NativeWindow
        );
        assert_eq!(
            linux_pip_presentation(true, false),
            PipPresentation::InAppOverlay
        );
        assert_eq!(
            linux_pip_presentation(true, true),
            PipPresentation::NativeWindow
        );
    }

    #[test]
    fn floating_window_snaps_drags_and_resizes() {
        let mut state = FloatingPipWindowState::new(
            1000.0,
            800.0,
            PipAspectRatio {
                width: 16,
                height: 9,
            },
            320.0,
            PipCorner::BottomRight,
        );
        assert_eq!((state.x, state.y), (664.0, 604.0));
        state.drag_by(-100.0, -100.0, 1000.0, 800.0);
        assert_eq!((state.x, state.y), (564.0, 504.0));
        state.resize(640.0, 1000.0, 800.0);
        assert!((state.height - 360.0).abs() < 0.01);
        state.set_hover(true);
        assert!(state.controls_hit_test(10.0));
        assert!(!state.controls_hit_test(80.0));
        state.snap_to_corner(1000.0, 800.0, PipCorner::TopLeft);
        assert_eq!((state.x, state.y), (16.0, 16.0));
    }

    #[test]
    fn resolve_backend_modes() {
        let native = resolve_pip_backend(PipMode::Native, None, None);
        assert!(!native.is_supported());
        let custom = std::sync::Arc::new(FloatingPipBackend::new());
        let chosen = resolve_pip_backend(PipMode::Custom, Some(custom.clone()), None);
        assert!(chosen.is_supported());
        let auto = resolve_pip_backend(PipMode::Auto, None, None);
        assert_eq!(auto.is_supported(), cfg!(target_os = "linux"));
    }
}

/// C-ABI bridge used by the Swift PiP controller to report delegate callbacks.
#[unsafe(no_mangle)]
pub extern "C" fn ame_pip_report_state(raw: i32) {
    report_pip_state(pip_state_from_u8(raw.clamp(0, 3) as u8));
}

/// C-ABI bridge used by the Swift PiP controller to push lifecycle state.
#[unsafe(no_mangle)]
pub extern "C" fn ame_pip_state_is_active() -> bool {
    pip_state().is_active()
}

#[cfg(test)]
mod native_state_tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn enter_pip_rejects_invalid_aspect_ratio_before_platform() {
        let native = NativePictureInPictureBackend;
        assert_eq!(
            native.enter_pip(PipAspectRatio {
                width: 0,
                height: 9
            }),
            Err(PipError::InvalidAspectRatio)
        );
    }

    #[test]
    fn state_listener_fires_once_per_transition_and_auto_enter_toggles() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        report_pip_state(PipState::Inactive);
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        set_pip_state_listener(Some(Arc::new(move |state| {
            sink.lock().unwrap().push(state);
        })));
        report_pip_state(PipState::Starting);
        report_pip_state(PipState::Starting);
        report_pip_state(PipState::Active);
        assert_eq!(
            *events.lock().unwrap(),
            vec![PipState::Starting, PipState::Active]
        );
        assert!(native_state_active_for_test());
        report_pip_state(PipState::Inactive);
        set_pip_state_listener(None);
        set_auto_enter_enabled(true);
        assert!(auto_enter_enabled());
        set_auto_enter_enabled(false);
        assert!(!auto_enter_enabled());
    }

    fn native_state_active_for_test() -> bool {
        pip_state().is_active()
    }

    #[test]
    fn android_aspect_ratio_is_clamped_and_reduced() {
        assert_eq!(clamp_android_aspect_ratio(16, 9), Some((16, 9)));
        assert_eq!(clamp_android_aspect_ratio(0, 9), None);
        assert_eq!(clamp_android_aspect_ratio(1080, 1920), Some((9, 16)));
        assert_eq!(clamp_android_aspect_ratio(100, 1000), Some((100, 239)));
        assert_eq!(clamp_android_aspect_ratio(1000, 100), Some((239, 100)));
    }

    #[test]
    fn host_backend_can_re_register_during_callbacks_without_deadlock() {
        struct Reentrant;
        impl PictureInPictureBackend for Reentrant {
            fn is_supported(&self) -> bool {
                register_host_picture_in_picture_backend(None);
                true
            }
            fn enter_pip(&self, _aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
                register_host_picture_in_picture_backend(None);
                Ok(())
            }
            fn exit_pip(&self) -> Result<(), PipError> {
                register_host_picture_in_picture_backend(None);
                Ok(())
            }
            fn state(&self) -> PipState {
                register_host_picture_in_picture_backend(None);
                PipState::Active
            }
            fn enter_pip_with_options(&self, _options: &PipOptions) -> Result<(), PipError> {
                register_host_picture_in_picture_backend(None);
                Ok(())
            }
            fn set_event_listener(&self, _listener: Option<PipEventListener>) {
                register_host_picture_in_picture_backend(None);
            }
            fn dispatch_action(&self, _action: PipAction) -> Result<(), PipError> {
                register_host_picture_in_picture_backend(None);
                Ok(())
            }
        }
        let native = NativePictureInPictureBackend;
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        assert!(native.is_supported());
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native
            .enter_pip(PipAspectRatio {
                width: 16,
                height: 9,
            })
            .unwrap();
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native.exit_pip().unwrap();
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        assert_eq!(native.state(), PipState::Active);
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native
            .enter_pip_with_options(&PipOptions::default())
            .unwrap();
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native.set_event_listener(None);
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native.dispatch_action(PipAction::PlayPause).unwrap();
        register_host_picture_in_picture_backend(None);
    }
}
