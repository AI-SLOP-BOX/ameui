//! System status/navigation bar style contract (`UIStatusBarStyle` / `WindowInsetsControllerCompat`) (#865).

#![warn(clippy::undocumented_unsafe_blocks)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemBarStyle {
    #[default]
    Auto,
    LightContent,
    DarkContent,
    Hidden,
}

impl SystemBarStyle {
    /// Returns `true` when system bars are hidden.
    #[must_use]
    pub const fn is_hidden(self) -> bool {
        matches!(self, Self::Hidden)
    }

    /// Returns `true` when system bar appearance follows the platform default.
    #[must_use]
    pub const fn is_auto(self) -> bool {
        matches!(self, Self::Auto)
    }
}

pub trait SystemBarsBackend {
    fn set_style(&self, style: SystemBarStyle) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSystemBarsBackend;

impl SystemBarsBackend for NoopSystemBarsBackend {
    fn set_style(&self, _style: SystemBarStyle) -> Result<(), String> {
        Ok(())
    }
}

pub fn set_system_bars_with(
    style: SystemBarStyle,
    backend: &dyn SystemBarsBackend,
) -> Result<(), String> {
    backend.set_style(style)
}

type HostSystemBarsHandler =
    std::sync::Arc<dyn Fn(SystemBarStyle) -> Result<(), String> + Send + Sync>;

static HOST_SYSTEM_BARS: std::sync::OnceLock<std::sync::Mutex<Option<HostSystemBarsHandler>>> =
    std::sync::OnceLock::new();

fn host_system_bars_slot() -> &'static std::sync::Mutex<Option<HostSystemBarsHandler>> {
    HOST_SYSTEM_BARS.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_system_bars_handler() -> Option<HostSystemBarsHandler> {
    let slot = host_system_bars_slot().lock().ok()?;
    slot.clone()
}

/// Registers a host handler for system bar styling (for example Android
/// `WindowInsetsControllerCompat` + `Window` flags via JNI).
pub fn register_host_system_bars_handler(
    handler: impl Fn(SystemBarStyle) -> Result<(), String> + Send + Sync + 'static,
) {
    if let Ok(mut slot) = host_system_bars_slot().lock() {
        *slot = Some(std::sync::Arc::new(handler));
    }
}

/// Native system-bars backend.
///
/// - iOS: forwards to the host-registered handler when present, otherwise
///   calls the deprecated `UIApplication.setStatusBarHidden(_:animated:)` /
///   `setStatusBarStyle(_:animated:)` setters on the main thread. Hosts using
///   view-controller-based status bar appearance (the default) must register
///   a handler because those setters are no-ops there.
/// - Android: forwards to the host-registered handler when present, otherwise
///   applies `WindowInsetsController.setSystemBarsAppearance` through JNI from
///   the Android main thread; off-main-thread calls without a handler fail
///   instead of mutating view/window state from the wrong thread.
/// - Desktop: `Auto` is a no-op; explicit styles return an unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSystemBarsBackend;

impl SystemBarsBackend for NativeSystemBarsBackend {
    fn set_style(&self, style: SystemBarStyle) -> Result<(), String> {
        if let Some(handler) = host_system_bars_handler() {
            return handler(style);
        }
        #[cfg(target_os = "ios")]
        {
            return ios_set_style(style);
        }
        #[cfg(target_os = "android")]
        {
            return android_set_style(style);
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            if style.is_auto() {
                Ok(())
            } else {
                Err("system bar styles are not supported on this platform".to_string())
            }
        }
    }
}

/// Returns whether the Android JNI fallback may touch window views: it must
/// only run on the Android main (UI) thread.
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
pub(crate) fn require_android_main_thread(on_main_thread: bool) -> Result<(), String> {
    if on_main_thread {
        Ok(())
    } else {
        Err("system bar styling must run on the Android main thread; register a host system-bars handler with register_host_system_bars_handler that dispatches via Activity.runOnUiThread".to_string())
    }
}

#[cfg(target_os = "android")]
fn android_set_style(style: SystemBarStyle) -> Result<(), String> {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    // WindowInsetsController appearance flags (API 30+).
    const APPEARANCE_LIGHT_STATUS_BARS: i32 = 1 << 3;
    const APPEARANCE_LIGHT_NAVIGATION_BARS: i32 = 1 << 4;
    const BARS_MASK: i32 = APPEARANCE_LIGHT_STATUS_BARS | APPEARANCE_LIGHT_NAVIGATION_BARS;
    // WindowInsets.Type.statusBars() | WindowInsets.Type.navigationBars().
    const SYSTEM_BAR_TYPES: i32 = 1 | 2;
    // Legacy View.SYSTEM_UI_FLAG_* bits (API < 30).
    const LEGACY_LIGHT_STATUS_BAR: i32 = 0x2000;
    const LEGACY_LIGHT_NAVIGATION_BAR: i32 = 0x10;
    const LEGACY_LIGHT_MASK: i32 = LEGACY_LIGHT_STATUS_BAR | LEGACY_LIGHT_NAVIGATION_BAR;
    const LEGACY_HIDE_MASK: i32 = 0x4 | 0x2 | 0x1000;

    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return Err("Android JVM or activity pointer is null".to_string());
    }
    // SAFETY: the JVM pointer is owned by the live AndroidApp handle and remains valid for the call.
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };

    struct JniErr(String);
    impl From<jni::errors::Error> for JniErr {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }

    let apply = |env: &mut Env<'_>| -> Result<(), JniErr> {
        let on_main_thread =
            android_is_on_main_thread(env).map_err(|error| JniErr(error.to_string()))?;
        require_android_main_thread(on_main_thread).map_err(JniErr)?;
        // SAFETY: the activity jobject pointer comes from the live AndroidApp handle.
        let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
        let window = env
            .call_method(
                &*activity,
                jni_str!("getWindow"),
                jni_sig!("()Landroid/view/Window;"),
                &[],
            )?
            .l()?;
        if window.is_null() {
            return Err(JniErr("Android activity has no window".to_string()));
        }
        let sdk_int = env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )?
            .i()?;
        if sdk_int >= 30 {
            let controller = env
                .call_method(
                    &window,
                    jni_str!("getInsetsController"),
                    jni_sig!("()Landroid/view/WindowInsetsController;"),
                    &[],
                )?
                .l()?;
            if controller.is_null() {
                return Err(JniErr(
                    "Android window has no WindowInsetsController".to_string(),
                ));
            }
            if style.is_hidden() {
                env.call_method(
                    &controller,
                    jni_str!("hide"),
                    jni_sig!("(I)V"),
                    &[JValue::Int(SYSTEM_BAR_TYPES)],
                )?;
                return Ok(());
            }
            env.call_method(
                &controller,
                jni_str!("show"),
                jni_sig!("(I)V"),
                &[JValue::Int(SYSTEM_BAR_TYPES)],
            )?;
            let appearance = if style == SystemBarStyle::DarkContent {
                BARS_MASK
            } else {
                0
            };
            env.call_method(
                &controller,
                jni_str!("setSystemBarsAppearance"),
                jni_sig!("(II)V"),
                &[JValue::Int(appearance), JValue::Int(BARS_MASK)],
            )?;
            return Ok(());
        }
        let decor = env
            .call_method(
                &window,
                jni_str!("getDecorView"),
                jni_sig!("()Landroid/view/View;"),
                &[],
            )?
            .l()?;
        if decor.is_null() {
            return Err(JniErr("Android window has no decor view".to_string()));
        }
        let current = env
            .call_method(
                &decor,
                jni_str!("getSystemUiVisibility"),
                jni_sig!("()I"),
                &[],
            )?
            .i()?;
        let mut flags = current & !LEGACY_LIGHT_MASK & !LEGACY_HIDE_MASK;
        if style.is_hidden() {
            flags |= LEGACY_HIDE_MASK;
        } else if style == SystemBarStyle::DarkContent {
            flags |= LEGACY_LIGHT_MASK;
        }
        env.call_method(
            &decor,
            jni_str!("setSystemUiVisibility"),
            jni_sig!("(I)V"),
            &[JValue::Int(flags)],
        )?;
        Ok(())
    };

    vm.attach_current_thread(|env| {
        let result = apply(env);
        if result.is_err() {
            // Leave no pending Java exception on the attached event-loop thread.
            let _ = crate::platform::clear_and_describe_exception(env);
        }
        result
    })
    .map_err(|error| error.0)
}

#[cfg(target_os = "android")]
fn android_is_on_main_thread(env: &mut jni::Env<'_>) -> Result<bool, jni::errors::Error> {
    use jni::{jni_sig, jni_str};

    let main_looper = env
        .call_static_method(
            jni_str!("android/os/Looper"),
            jni_str!("getMainLooper"),
            jni_sig!("()Landroid/os/Looper;"),
            &[],
        )?
        .l()?;
    let current_looper = env
        .call_static_method(
            jni_str!("android/os/Looper"),
            jni_str!("myLooper"),
            jni_sig!("()Landroid/os/Looper;"),
            &[],
        )?
        .l()?;
    if main_looper.is_null() || current_looper.is_null() {
        return Ok(false);
    }
    env.is_same_object(&main_looper, &current_looper)
}

/// Maps the active AmeUI theme polarity to the system bar icon polarity.
///
/// Light themes need dark system bar icons (`DarkContent`); dark themes need
/// light icons (`LightContent`).
#[must_use]
pub const fn system_bar_style_for_theme(is_dark: bool) -> SystemBarStyle {
    if is_dark {
        SystemBarStyle::LightContent
    } else {
        SystemBarStyle::DarkContent
    }
}

/// Returns `true` when a platform or host backend can apply system bar styles.
pub fn system_bars_backend_available() -> bool {
    if cfg!(any(target_os = "android", target_os = "ios")) {
        return true;
    }
    host_system_bars_slot()
        .lock()
        .is_ok_and(|slot| slot.is_some())
}

static THEME_SYSTEM_BARS_TRACKER: std::sync::Mutex<SystemBarsTracker> =
    std::sync::Mutex::new(SystemBarsTracker { last_style: None });

/// Applies the system bar polarity matching the active AmeUI theme mode.
///
/// Repeated calls with the same polarity are no-ops, and unsupported platforms
/// return `Ok(())` without touching the backend.
pub fn sync_theme_system_bars(is_dark: bool) -> Result<(), String> {
    if !system_bars_backend_available() {
        return Ok(());
    }
    let mut tracker = THEME_SYSTEM_BARS_TRACKER
        .lock()
        .map_err(|_| "system bar theme tracker is poisoned".to_string())?;
    tracker
        .apply(
            system_bar_style_for_theme(is_dark),
            &NativeSystemBarsBackend,
        )
        .map(|_| ())
}

#[cfg(target_os = "ios")]
fn ios_set_style(style: SystemBarStyle) -> Result<(), String> {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::{UIApplication, UIStatusBarStyle};

    let Some(marker) = MainThreadMarker::new() else {
        return Err("system bar styling must run on the main thread".to_string());
    };
    let app = UIApplication::sharedApplication(marker);
    // SAFETY: UIKit status bar setters must be called on the main thread.
    unsafe {
        if style.is_hidden() {
            app.setStatusBarHidden_animated(true, true);
            return Ok(());
        }
        app.setStatusBarHidden_animated(false, true);
        let bar_style = match style {
            SystemBarStyle::LightContent => UIStatusBarStyle::LightContent,
            SystemBarStyle::DarkContent => UIStatusBarStyle::DarkContent,
            SystemBarStyle::Auto | SystemBarStyle::Hidden => UIStatusBarStyle::Default,
        };
        app.setStatusBarStyle_animated(bar_style, true);
    }
    Ok(())
}

/// Applies the system bar style using the default platform backend.
pub fn set_system_bars(style: SystemBarStyle) -> Result<(), String> {
    set_system_bars_with(style, &NativeSystemBarsBackend)
}

/// Tracks the last applied system bar style to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SystemBarsTracker {
    last_style: Option<SystemBarStyle>,
}

impl SystemBarsTracker {
    /// Returns the last successfully applied system bar style, if any.
    #[must_use]
    pub const fn last_style(&self) -> Option<SystemBarStyle> {
        self.last_style
    }

    /// Dispatches `style` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        style: SystemBarStyle,
        backend: &dyn SystemBarsBackend,
    ) -> Result<bool, String> {
        if self.last_style == Some(style) {
            return Ok(false);
        }
        backend.set_style(style)?;
        self.last_style = Some(style);
        Ok(true)
    }

    /// Clears the cached style so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_style = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Mutex;

    pub(super) static TEST_LOCK: Mutex<()> = Mutex::new(());

    struct Rec {
        style: Cell<SystemBarStyle>,
        calls: Cell<usize>,
    }
    impl SystemBarsBackend for Rec {
        fn set_style(&self, s: SystemBarStyle) -> Result<(), String> {
            self.style.set(s);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn theme_polarity_maps_to_opposite_system_bar_content() {
        assert_eq!(
            system_bar_style_for_theme(false),
            SystemBarStyle::DarkContent
        );
        assert_eq!(
            system_bar_style_for_theme(true),
            SystemBarStyle::LightContent
        );
    }

    #[test]
    fn updates_system_bar_style() {
        let b = Rec {
            style: Cell::new(SystemBarStyle::Auto),
            calls: Cell::new(0),
        };
        set_system_bars_with(SystemBarStyle::DarkContent, &b).unwrap();
        assert_eq!(b.style.get(), SystemBarStyle::DarkContent);
        assert!(SystemBarStyle::Hidden.is_hidden());
        assert!(SystemBarStyle::Auto.is_auto());
    }

    #[test]
    fn tracker_deduplicates_bar_style_updates() {
        let b = Rec {
            style: Cell::new(SystemBarStyle::Auto),
            calls: Cell::new(0),
        };
        let mut tracker = SystemBarsTracker::default();
        assert_eq!(tracker.apply(SystemBarStyle::LightContent, &b), Ok(true));
        assert_eq!(tracker.apply(SystemBarStyle::LightContent, &b), Ok(false));
        assert_eq!(tracker.last_style(), Some(SystemBarStyle::LightContent));
        assert_eq!(b.calls.get(), 1);
        tracker.reset();
        assert_eq!(tracker.apply(SystemBarStyle::LightContent, &b), Ok(true));
        assert_eq!(b.calls.get(), 2);
    }

    #[test]
    fn android_fallback_rejects_off_main_thread_calls() {
        assert!(require_android_main_thread(true).is_ok());
        let error = require_android_main_thread(false).unwrap_err();
        assert!(error.contains("Android main thread"));
        assert!(error.contains("register_host_system_bars_handler"));
    }

    #[test]
    fn native_backend_uses_host_handler_and_falls_back_honestly() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(not(target_os = "ios"))]
        {
            if let Ok(mut slot) = host_system_bars_slot().lock() {
                *slot = None;
            }
            assert!(set_system_bars(SystemBarStyle::Auto).is_ok());
            assert!(set_system_bars(SystemBarStyle::Hidden).is_err());

            register_host_system_bars_handler(|style| {
                if style == SystemBarStyle::Hidden {
                    Ok(())
                } else {
                    Err("unsupported style".to_string())
                }
            });
            assert!(set_system_bars(SystemBarStyle::Hidden).is_ok());
            assert!(set_system_bars(SystemBarStyle::DarkContent).is_err());
            if let Ok(mut slot) = host_system_bars_slot().lock() {
                *slot = None;
            }
        }
    }

    #[test]
    fn availability_covers_platform_backends_and_host_handler() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if cfg!(any(target_os = "android", target_os = "ios")) {
            assert!(
                system_bars_backend_available(),
                "mobile platforms apply system bar styles natively"
            );
            return;
        }
        if let Ok(mut slot) = host_system_bars_slot().lock() {
            *slot = None;
        }
        assert!(!system_bars_backend_available());
        register_host_system_bars_handler(|_| Ok(()));
        assert!(system_bars_backend_available());
        if let Ok(mut slot) = host_system_bars_slot().lock() {
            *slot = None;
        }
        assert!(!system_bars_backend_available());
    }
}

#[cfg(test)]
mod host_callback_tests {
    use super::*;

    #[test]
    fn host_handler_can_re_register_during_set_style_without_deadlock() {
        let _guard = super::tests::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        #[cfg(not(target_os = "ios"))]
        {
            register_host_system_bars_handler(|_style| {
                register_host_system_bars_handler(|_| Ok(()));
                Ok(())
            });
            assert!(set_system_bars(SystemBarStyle::DarkContent).is_ok());
            if let Ok(mut slot) = host_system_bars_slot().lock() {
                *slot = None;
            }
        }
    }
}
