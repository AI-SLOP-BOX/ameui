//! Opt-in Android system integration contracts (#2638).
//!
//! Covers three Play-Store-sensitive capabilities that stay out of the core
//! runtime and are wired by an opt-in plugin (`ameui-android-system`):
//!
//! - `SYSTEM_ALERT_WINDOW` overlay windows (`flutter_overlay_window` equivalent)
//! - `CATEGORY_HOME` launcher host template templates
//! - `AccessibilityService` automation bridge (kept separate from the
//!   TalkBack reading bridge in [`super::android_talkback`])
//!
//! All backends fail closed when the required permission is not granted.

use std::sync::Arc;

#[cfg(target_os = "android")]
#[path = "android_mobile_bridges.rs"]
mod android_mobile_bridges;

/// Rectangular bounds for an overlay window in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct OverlayBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl OverlayBounds {
    /// Validates positive dimensions.
    pub fn validate(&self) -> Result<(), AndroidSystemError> {
        if self.width == 0 || self.height == 0 {
            return Err(AndroidSystemError::InvalidConfig(
                "overlay width and height must be greater than zero".to_string(),
            ));
        }
        Ok(())
    }
}

/// Errors reported by Android system integration backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AndroidSystemError {
    /// The integration is unavailable on this platform.
    Unsupported,
    /// `SYSTEM_ALERT_WINDOW` (or equivalent) permission is not granted.
    PermissionNotGranted,
    /// Invalid configuration value.
    InvalidConfig(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl AndroidSystemError {
    /// Returns `true` when the integration is unsupported.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when the required permission has not been granted.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionNotGranted)
    }
}

/// Host backend contract for `SYSTEM_ALERT_WINDOW` overlay windows.
pub trait OverlayWindowBackend: Send + Sync {
    /// Returns `true` when `Settings.canDrawOverlays` succeeds.
    fn can_draw_overlays(&self) -> bool;

    /// Opens the system overlay-permission settings screen.
    fn request_overlay_permission(&self) -> Result<(), AndroidSystemError>;

    /// Shows the overlay window with the given `bounds`.
    fn show_overlay(&self, bounds: OverlayBounds) -> Result<(), AndroidSystemError>;

    /// Repositions / resizes the visible overlay window.
    fn set_overlay_bounds(&self, bounds: OverlayBounds) -> Result<(), AndroidSystemError>;

    /// Hides the overlay window.
    fn hide_overlay(&self) -> Result<(), AndroidSystemError>;
}

type HostOverlayWindowBackend = Arc<dyn OverlayWindowBackend>;

static HOST_OVERLAY_WINDOW_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostOverlayWindowBackend>>,
> = std::sync::OnceLock::new();

fn host_overlay_window_slot() -> &'static std::sync::Mutex<Option<HostOverlayWindowBackend>> {
    HOST_OVERLAY_WINDOW_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_overlay_window_backend() -> Option<HostOverlayWindowBackend> {
    let slot = host_overlay_window_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host overlay window backend.
pub fn register_host_overlay_window_backend(backend: Option<Arc<dyn OverlayWindowBackend>>) {
    if let Ok(mut slot) = host_overlay_window_slot().lock() {
        *slot = backend;
    }
}

/// Native overlay backend forwarding to the host and failing closed without
/// the overlay permission.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeOverlayWindowBackend;

impl OverlayWindowBackend for NativeOverlayWindowBackend {
    fn can_draw_overlays(&self) -> bool {
        host_overlay_window_backend().is_some_and(|b| b.can_draw_overlays())
    }

    fn request_overlay_permission(&self) -> Result<(), AndroidSystemError> {
        host_overlay_window_backend().map_or(Err(AndroidSystemError::Unsupported), |b| {
            b.request_overlay_permission()
        })
    }

    fn show_overlay(&self, bounds: OverlayBounds) -> Result<(), AndroidSystemError> {
        bounds.validate()?;
        let backend = host_overlay_window_backend().ok_or(AndroidSystemError::Unsupported)?;
        if !backend.can_draw_overlays() {
            return Err(AndroidSystemError::PermissionNotGranted);
        }
        backend.show_overlay(bounds)
    }

    fn set_overlay_bounds(&self, bounds: OverlayBounds) -> Result<(), AndroidSystemError> {
        bounds.validate()?;
        let backend = host_overlay_window_backend().ok_or(AndroidSystemError::Unsupported)?;
        if !backend.can_draw_overlays() {
            return Err(AndroidSystemError::PermissionNotGranted);
        }
        backend.set_overlay_bounds(bounds)
    }

    fn hide_overlay(&self) -> Result<(), AndroidSystemError> {
        host_overlay_window_backend()
            .map_or(Err(AndroidSystemError::Unsupported), |b| b.hide_overlay())
    }
}

/// Default no-op overlay backend failing closed without permission.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopOverlayWindowBackend;

impl OverlayWindowBackend for NoopOverlayWindowBackend {
    fn can_draw_overlays(&self) -> bool {
        false
    }

    fn request_overlay_permission(&self) -> Result<(), AndroidSystemError> {
        Err(AndroidSystemError::Unsupported)
    }

    fn show_overlay(&self, bounds: OverlayBounds) -> Result<(), AndroidSystemError> {
        bounds.validate()?;
        Err(AndroidSystemError::PermissionNotGranted)
    }

    fn set_overlay_bounds(&self, bounds: OverlayBounds) -> Result<(), AndroidSystemError> {
        bounds.validate()?;
        Err(AndroidSystemError::PermissionNotGranted)
    }

    fn hide_overlay(&self) -> Result<(), AndroidSystemError> {
        Err(AndroidSystemError::Unsupported)
    }
}

/// Declarative description of a `CATEGORY_HOME` launcher host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherHostTemplate {
    /// Activity name declared as the launcher entry point.
    pub activity_name: String,
    /// Whether the launcher declares `CATEGORY_HOME` + `CATEGORY_DEFAULT`.
    pub category_home: bool,
    /// Whether the launcher handles the `HOME` key intent.
    pub handles_home_key: bool,
}

impl LauncherHostTemplate {
    /// Creates a standard home launcher template for `activity_name`.
    #[must_use]
    pub fn home(activity_name: impl Into<String>) -> Self {
        Self {
            activity_name: activity_name.into(),
            category_home: true,
            handles_home_key: true,
        }
    }

    /// Validates that the template is a well-formed home launcher.
    pub fn validate(&self) -> Result<(), AndroidSystemError> {
        if self.activity_name.trim().is_empty() {
            return Err(AndroidSystemError::InvalidConfig(
                "activity_name must not be empty".to_string(),
            ));
        }
        if !self.category_home {
            return Err(AndroidSystemError::InvalidConfig(
                "home launcher must declare CATEGORY_HOME".to_string(),
            ));
        }
        Ok(())
    }

    /// Returns the Android manifest intent-filter lines for this launcher.
    #[must_use]
    pub fn manifest_intent_filter(&self) -> Vec<String> {
        vec![
            "<action android:name=\"android.intent.action.MAIN\" />".to_string(),
            "<category android:name=\"android.intent.category.LAUNCHER\" />".to_string(),
            "<category android:name=\"android.intent.category.HOME\" />".to_string(),
            "<category android:name=\"android.intent.category.DEFAULT\" />".to_string(),
        ]
    }
}

/// Lifecycle callbacks a launcher host forwards to the runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LauncherLifecycle {
    Created,
    Started,
    Resumed,
    Paused,
    Stopped,
    Destroyed,
}

/// Accessibility actions exposed by the opt-in automation service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessibilityAction {
    /// Taps the screen at logical coordinates.
    Tap { x: i32, y: i32 },
    /// Swipes between two points over `duration_ms`.
    Swipe {
        from_x: i32,
        from_y: i32,
        to_x: i32,
        to_y: i32,
        duration_ms: u32,
    },
    /// Performs the global back action.
    GlobalBack,
}

/// Host backend contract for the opt-in `AccessibilityService` bridge.
pub trait AndroidAccessibilityBackend: Send + Sync {
    /// Returns `true` when the accessibility service is enabled in Settings.
    fn is_service_enabled(&self) -> bool;

    /// Performs an accessibility action (fails closed when disabled).
    fn perform_action(&self, action: &AccessibilityAction) -> Result<(), AndroidSystemError>;

    /// Returns the active window's package name, when available.
    fn active_package_name(&self) -> Option<String>;
}

type HostAndroidAccessibilityBackend = Arc<dyn AndroidAccessibilityBackend>;

static HOST_ANDROID_ACCESSIBILITY_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostAndroidAccessibilityBackend>>,
> = std::sync::OnceLock::new();

fn host_android_accessibility_slot()
-> &'static std::sync::Mutex<Option<HostAndroidAccessibilityBackend>> {
    HOST_ANDROID_ACCESSIBILITY_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_android_accessibility_backend() -> Option<HostAndroidAccessibilityBackend> {
    let slot = host_android_accessibility_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host accessibility automation backend.
pub fn register_host_android_accessibility_backend(
    backend: Option<Arc<dyn AndroidAccessibilityBackend>>,
) {
    if let Ok(mut slot) = host_android_accessibility_slot().lock() {
        *slot = backend;
    }
}

/// Native accessibility backend forwarding to the host and failing closed
/// when the service is not enabled.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeAndroidAccessibilityBackend;

impl AndroidAccessibilityBackend for NativeAndroidAccessibilityBackend {
    fn is_service_enabled(&self) -> bool {
        host_android_accessibility_backend().is_some_and(|b| b.is_service_enabled())
    }

    fn perform_action(&self, action: &AccessibilityAction) -> Result<(), AndroidSystemError> {
        let backend =
            host_android_accessibility_backend().ok_or(AndroidSystemError::Unsupported)?;
        if !backend.is_service_enabled() {
            return Err(AndroidSystemError::PermissionNotGranted);
        }
        backend.perform_action(action)
    }

    fn active_package_name(&self) -> Option<String> {
        host_android_accessibility_backend()
            .filter(|b| b.is_service_enabled())
            .and_then(|b| b.active_package_name())
    }
}

/// Default no-op accessibility backend failing closed.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAndroidAccessibilityBackend;

impl AndroidAccessibilityBackend for NoopAndroidAccessibilityBackend {
    fn is_service_enabled(&self) -> bool {
        false
    }

    fn perform_action(&self, _action: &AccessibilityAction) -> Result<(), AndroidSystemError> {
        Err(AndroidSystemError::PermissionNotGranted)
    }

    fn active_package_name(&self) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn overlay_bounds_validate() {
        assert!(
            OverlayBounds {
                x: 0,
                y: 0,
                width: 320,
                height: 200
            }
            .validate()
            .is_ok()
        );
        assert!(matches!(
            OverlayBounds {
                x: 0,
                y: 0,
                width: 0,
                height: 200
            }
            .validate(),
            Err(AndroidSystemError::InvalidConfig(_))
        ));
    }

    #[test]
    fn noop_overlay_fails_closed() {
        let noop = NoopOverlayWindowBackend;
        assert!(!noop.can_draw_overlays());
        let bounds = OverlayBounds {
            x: 0,
            y: 0,
            width: 100,
            height: 100,
        };
        assert!(
            noop.show_overlay(bounds)
                .unwrap_err()
                .is_permission_denied()
        );
        assert!(noop.request_overlay_permission().is_err());
        assert!(noop.hide_overlay().is_err());
    }

    #[test]
    fn overlay_permission_gate_blocks_when_ungranted() {
        struct Denied;
        impl OverlayWindowBackend for Denied {
            fn can_draw_overlays(&self) -> bool {
                false
            }
            fn request_overlay_permission(&self) -> Result<(), AndroidSystemError> {
                Ok(())
            }
            fn show_overlay(&self, _bounds: OverlayBounds) -> Result<(), AndroidSystemError> {
                panic!("must not be called without permission")
            }
            fn set_overlay_bounds(&self, _bounds: OverlayBounds) -> Result<(), AndroidSystemError> {
                panic!("must not be called without permission")
            }
            fn hide_overlay(&self) -> Result<(), AndroidSystemError> {
                Ok(())
            }
        }
        register_host_overlay_window_backend(Some(Arc::new(Denied)));
        let native = NativeOverlayWindowBackend;
        let bounds = OverlayBounds {
            x: 1,
            y: 2,
            width: 10,
            height: 20,
        };
        assert!(!native.can_draw_overlays());
        let err = native.show_overlay(bounds).unwrap_err();
        assert!(err.is_permission_denied());
        native.request_overlay_permission().unwrap();
        register_host_overlay_window_backend(None);
    }

    #[test]
    fn overlay_granted_host_forwards() {
        struct Granted;
        impl OverlayWindowBackend for Granted {
            fn can_draw_overlays(&self) -> bool {
                true
            }
            fn request_overlay_permission(&self) -> Result<(), AndroidSystemError> {
                Ok(())
            }
            fn show_overlay(&self, _bounds: OverlayBounds) -> Result<(), AndroidSystemError> {
                Ok(())
            }
            fn set_overlay_bounds(&self, _bounds: OverlayBounds) -> Result<(), AndroidSystemError> {
                Ok(())
            }
            fn hide_overlay(&self) -> Result<(), AndroidSystemError> {
                Ok(())
            }
        }
        register_host_overlay_window_backend(Some(Arc::new(Granted)));
        let native = NativeOverlayWindowBackend;
        let bounds = OverlayBounds {
            x: 0,
            y: 0,
            width: 50,
            height: 50,
        };
        assert!(native.can_draw_overlays());
        native.show_overlay(bounds).unwrap();
        native.set_overlay_bounds(bounds).unwrap();
        native.hide_overlay().unwrap();
        register_host_overlay_window_backend(None);
    }

    #[test]
    fn launcher_template() {
        let template = LauncherHostTemplate::home("MainActivity");
        assert!(template.validate().is_ok());
        assert!(
            template
                .manifest_intent_filter()
                .iter()
                .any(|line| line.contains("android.intent.category.HOME"))
        );
        let mut invalid = template.clone();
        invalid.category_home = false;
        assert!(invalid.validate().is_err());
        let empty = LauncherHostTemplate::home(" ");
        assert!(empty.validate().is_err());
    }

    #[test]
    fn accessibility_fails_closed_until_enabled() {
        struct Toggle(AtomicBool);
        impl AndroidAccessibilityBackend for Toggle {
            fn is_service_enabled(&self) -> bool {
                self.0.load(Ordering::SeqCst)
            }
            fn perform_action(
                &self,
                _action: &AccessibilityAction,
            ) -> Result<(), AndroidSystemError> {
                Ok(())
            }
            fn active_package_name(&self) -> Option<String> {
                Some("com.example".to_string())
            }
        }
        let toggle = Arc::new(Toggle(AtomicBool::new(false)));
        register_host_android_accessibility_backend(Some(toggle.clone()));
        let native = NativeAndroidAccessibilityBackend;
        assert!(!native.is_service_enabled());
        let err = native
            .perform_action(&AccessibilityAction::GlobalBack)
            .unwrap_err();
        assert!(err.is_permission_denied());
        assert_eq!(native.active_package_name(), None);
        toggle.0.store(true, Ordering::SeqCst);
        native
            .perform_action(&AccessibilityAction::GlobalBack)
            .unwrap();
        assert_eq!(native.active_package_name().as_deref(), Some("com.example"));
        register_host_android_accessibility_backend(None);
        assert!(!native.is_service_enabled());
        assert!(
            NoopAndroidAccessibilityBackend
                .perform_action(&AccessibilityAction::GlobalBack)
                .unwrap_err()
                .is_permission_denied()
        );
    }
}
