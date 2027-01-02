//! Screen orientation lock contract (`UIInterfaceOrientationMask` / `setRequestedOrientation`) (#864).

#![warn(clippy::undocumented_unsafe_blocks)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScreenOrientation {
    #[default]
    Auto,
    Portrait,
    Landscape,
    LandscapeLeft,
    LandscapeRight,
}

impl ScreenOrientation {
    /// Returns `true` when orientation is locked rather than automatic.
    #[must_use]
    pub const fn is_locked(self) -> bool {
        !matches!(self, Self::Auto)
    }

    /// Returns `true` for any landscape lock variant.
    #[must_use]
    pub const fn is_landscape(self) -> bool {
        matches!(
            self,
            Self::Landscape | Self::LandscapeLeft | Self::LandscapeRight
        )
    }

    /// Returns `true` when locked to portrait orientation.
    #[must_use]
    pub const fn is_portrait(self) -> bool {
        matches!(self, Self::Portrait)
    }
}

pub trait OrientationBackend {
    fn set_orientation(&self, orientation: ScreenOrientation) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopOrientationBackend;

impl OrientationBackend for NoopOrientationBackend {
    fn set_orientation(&self, _orientation: ScreenOrientation) -> Result<(), String> {
        Ok(())
    }
}

pub fn set_preferred_orientation_with(
    orientation: ScreenOrientation,
    backend: &dyn OrientationBackend,
) -> Result<(), String> {
    backend.set_orientation(orientation)
}

type HostOrientationHandler =
    std::sync::Arc<dyn Fn(ScreenOrientation) -> Result<(), String> + Send + Sync>;

static HOST_ORIENTATION: std::sync::OnceLock<std::sync::Mutex<Option<HostOrientationHandler>>> =
    std::sync::OnceLock::new();

fn host_orientation_slot() -> &'static std::sync::Mutex<Option<HostOrientationHandler>> {
    HOST_ORIENTATION.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_orientation_handler() -> Option<HostOrientationHandler> {
    let slot = host_orientation_slot().lock().ok()?;
    slot.clone()
}

/// Registers a host orientation-lock handler (for example Android
/// `Activity.setRequestedOrientation` via JNI).
pub fn register_host_orientation_handler(
    handler: impl Fn(ScreenOrientation) -> Result<(), String> + Send + Sync + 'static,
) {
    if let Ok(mut slot) = host_orientation_slot().lock() {
        *slot = Some(std::sync::Arc::new(handler));
    }
}

/// Native orientation-lock backend.
///
/// - iOS: requests `UIWindowSceneGeometryPreferencesIOS` rotation on the key
///   window scene.
/// - Android: forwards to the host-registered `setRequestedOrientation` handler.
/// - Desktop: `Auto` is a no-op; explicit locks return an unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeOrientationBackend;

impl OrientationBackend for NativeOrientationBackend {
    fn set_orientation(&self, orientation: ScreenOrientation) -> Result<(), String> {
        #[cfg(target_os = "ios")]
        {
            return ios_set_orientation(orientation);
        }
        #[cfg(not(target_os = "ios"))]
        {
            if let Some(handler) = host_orientation_handler() {
                return handler(orientation);
            }
            #[cfg(target_os = "android")]
            {
                match android_set_orientation(orientation) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        if orientation == ScreenOrientation::Auto {
                            Ok(())
                        } else {
                            Err(error)
                        }
                    }
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                if orientation == ScreenOrientation::Auto {
                    Ok(())
                } else {
                    Err("orientation locking is not supported on this platform".to_string())
                }
            }
        }
    }
}

#[cfg(target_os = "android")]
fn android_requested_orientation(orientation: ScreenOrientation) -> i32 {
    // android.content.pm.ActivityInfo SCREEN_ORIENTATION_* constants.
    match orientation {
        ScreenOrientation::Auto => -1,     // SCREEN_ORIENTATION_UNSPECIFIED
        ScreenOrientation::Portrait => 1,  // SCREEN_ORIENTATION_PORTRAIT
        ScreenOrientation::Landscape => 6, // SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        ScreenOrientation::LandscapeLeft => 0, // SCREEN_ORIENTATION_LANDSCAPE
        ScreenOrientation::LandscapeRight => 8, // SCREEN_ORIENTATION_REVERSE_LANDSCAPE
    }
}

#[cfg(target_os = "android")]
fn android_set_orientation(orientation: ScreenOrientation) -> Result<(), String> {
    use jni::objects::JValue;
    use jni::{Env, jni_sig, jni_str};

    let requested = android_requested_orientation(orientation);
    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let Some((vm, act_ptr)) = crate::platform::android::jni_vm_and_activity(app) else {
        return Err("Android JVM or activity pointer is null".to_string());
    };
    struct JniErr(String);
    impl From<jni::errors::Error> for JniErr {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }
    vm.attach_current_thread(|env: &mut Env<'_>| -> Result<(), JniErr> {
        let result = (|| -> Result<(), JniErr> {
            let activity = crate::platform::android::activity_ref(env, act_ptr);
            env.call_method(
                &*activity,
                jni_str!("setRequestedOrientation"),
                jni_sig!("(I)V"),
                &[JValue::Int(requested)],
            )?;
            Ok(())
        })();
        if result.is_err() {
            let _ = crate::platform::clear_and_describe_exception(env);
        }
        result
    })
    .map_err(|error| format!("could not set Android requested orientation: {}", error.0))
}

/// Returns `Ok(())` only when the iOS 16+ geometry API is available at runtime.
#[cfg_attr(not(any(target_os = "ios", test)), allow(dead_code))]
pub(crate) fn require_ios_geometry_api(
    class_available: bool,
    selector_available: bool,
) -> Result<(), String> {
    if class_available && selector_available {
        Ok(())
    } else {
        Err(
            "orientation changes require iOS 16.0 or later (UIWindowSceneGeometryPreferencesIOS is unavailable)"
                .to_string(),
        )
    }
}

#[cfg(target_os = "ios")]
fn ios_set_orientation(orientation: ScreenOrientation) -> Result<(), String> {
    use objc2::runtime::{AnyClass, NSObjectProtocol};
    use objc2::{AnyThread, sel};
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::{
        UIApplication, UIInterfaceOrientationMask, UIWindowSceneGeometryPreferencesIOS,
    };

    let Some(marker) = MainThreadMarker::new() else {
        return Err("orientation changes must run on the main thread".to_string());
    };
    let app = UIApplication::sharedApplication(marker);
    let windows = app.windows();
    let scene = windows
        .iter()
        .find_map(|window| {
            // SAFETY: `windowScene` returns a weak AppKit/UIKit-owned reference.
            unsafe { window.windowScene() }
        })
        .ok_or_else(|| "no connected UIWindowScene is available".to_string())?;
    require_ios_geometry_api(
        AnyClass::get(c"UIWindowSceneGeometryPreferencesIOS").is_some(),
        scene.respondsToSelector(sel!(requestGeometryUpdateWithPreferences:errorHandler:)),
    )?;
    let mask = match orientation {
        ScreenOrientation::Auto => UIInterfaceOrientationMask::All,
        ScreenOrientation::Portrait => UIInterfaceOrientationMask::Portrait,
        ScreenOrientation::Landscape => UIInterfaceOrientationMask::Landscape,
        ScreenOrientation::LandscapeLeft => UIInterfaceOrientationMask::LandscapeLeft,
        ScreenOrientation::LandscapeRight => UIInterfaceOrientationMask::LandscapeRight,
    };
    // SAFETY: the geometry API is available (checked above) and runs on the main thread.
    unsafe {
        let prefs = UIWindowSceneGeometryPreferencesIOS::initWithInterfaceOrientations(
            UIWindowSceneGeometryPreferencesIOS::alloc(),
            mask,
        );
        scene.requestGeometryUpdateWithPreferences_errorHandler(&prefs, None);
    }
    Ok(())
}

/// Applies the preferred orientation using the default platform backend.
pub fn set_preferred_orientation(orientation: ScreenOrientation) -> Result<(), String> {
    set_preferred_orientation_with(orientation, &NativeOrientationBackend)
}

/// Tracks the last applied orientation lock to avoid redundant backend calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OrientationTracker {
    last_orientation: Option<ScreenOrientation>,
}

impl OrientationTracker {
    /// Returns the last successfully applied orientation, if any.
    #[must_use]
    pub const fn last_orientation(&self) -> Option<ScreenOrientation> {
        self.last_orientation
    }

    /// Dispatches `orientation` to `backend` only when it differs from the last applied value.
    pub fn apply(
        &mut self,
        orientation: ScreenOrientation,
        backend: &dyn OrientationBackend,
    ) -> Result<bool, String> {
        if self.last_orientation == Some(orientation) {
            return Ok(false);
        }
        backend.set_orientation(orientation)?;
        self.last_orientation = Some(orientation);
        Ok(true)
    }

    /// Clears the cached orientation so the next [`Self::apply`] dispatches unconditionally.
    pub fn reset(&mut self) {
        self.last_orientation = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Rec {
        orientation: Cell<ScreenOrientation>,
        calls: Cell<usize>,
    }
    impl OrientationBackend for Rec {
        fn set_orientation(&self, o: ScreenOrientation) -> Result<(), String> {
            self.orientation.set(o);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn sets_preferred_orientation() {
        let b = Rec {
            orientation: Cell::new(ScreenOrientation::Auto),
            calls: Cell::new(0),
        };
        set_preferred_orientation_with(ScreenOrientation::Landscape, &b).unwrap();
        assert_eq!(b.orientation.get(), ScreenOrientation::Landscape);
        assert!(ScreenOrientation::LandscapeLeft.is_landscape());
        assert!(ScreenOrientation::Portrait.is_portrait());
        assert!(!ScreenOrientation::Auto.is_locked());
    }

    #[test]
    fn tracker_deduplicates_orientation_updates() {
        let b = Rec {
            orientation: Cell::new(ScreenOrientation::Auto),
            calls: Cell::new(0),
        };
        let mut tracker = OrientationTracker::default();
        assert_eq!(tracker.apply(ScreenOrientation::Portrait, &b), Ok(true));
        assert_eq!(tracker.apply(ScreenOrientation::Portrait, &b), Ok(false));
        assert_eq!(tracker.apply(ScreenOrientation::Auto, &b), Ok(true));
        assert_eq!(tracker.last_orientation(), Some(ScreenOrientation::Auto));
        assert_eq!(b.calls.get(), 2);

        tracker.reset();
        assert_eq!(tracker.apply(ScreenOrientation::Auto, &b), Ok(true));
        assert_eq!(b.calls.get(), 3);
    }

    #[test]
    fn android_orientation_mapping_covers_every_variant() {
        #[cfg(target_os = "android")]
        {
            assert_eq!(android_requested_orientation(ScreenOrientation::Auto), -1);
            assert_eq!(
                android_requested_orientation(ScreenOrientation::Portrait),
                1
            );
            assert_eq!(
                android_requested_orientation(ScreenOrientation::Landscape),
                6
            );
            assert_eq!(
                android_requested_orientation(ScreenOrientation::LandscapeLeft),
                0
            );
            assert_eq!(
                android_requested_orientation(ScreenOrientation::LandscapeRight),
                8
            );
        }
    }

    #[test]
    fn ios_geometry_api_requires_class_and_selector() {
        assert!(require_ios_geometry_api(true, true).is_ok());
        let missing_class = require_ios_geometry_api(false, true).unwrap_err();
        assert!(missing_class.contains("iOS 16.0"));
        let missing_selector = require_ios_geometry_api(true, false).unwrap_err();
        assert!(missing_selector.contains("iOS 16.0"));
        assert!(require_ios_geometry_api(false, false).is_err());
    }

    #[test]
    fn native_orientation_uses_host_handler_and_falls_back_honestly() {
        use std::sync::Mutex;
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(not(target_os = "ios"))]
        {
            if let Ok(mut slot) = host_orientation_slot().lock() {
                *slot = None;
            }
            assert!(set_preferred_orientation(ScreenOrientation::Auto).is_ok());
            assert!(set_preferred_orientation(ScreenOrientation::Landscape).is_err());

            register_host_orientation_handler(|orientation| {
                if orientation == ScreenOrientation::Portrait {
                    Ok(())
                } else {
                    Err("lock rejected".to_string())
                }
            });
            assert!(set_preferred_orientation(ScreenOrientation::Portrait).is_ok());
            assert!(set_preferred_orientation(ScreenOrientation::Landscape).is_err());
            if let Ok(mut slot) = host_orientation_slot().lock() {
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
    fn host_handler_can_re_register_during_set_orientation_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(not(target_os = "ios"))]
        {
            register_host_orientation_handler(|_orientation| {
                register_host_orientation_handler(|_| Ok(()));
                Ok(())
            });
            assert!(set_preferred_orientation(ScreenOrientation::Portrait).is_ok());
            if let Ok(mut slot) = host_orientation_slot().lock() {
                *slot = None;
            }
        }
    }
}
