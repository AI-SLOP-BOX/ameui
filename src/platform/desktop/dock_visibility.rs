//! macOS Dock visibility toggle (`NSApplicationActivationPolicyAccessory`) (#943).
//!
//! Menu-bar / tray-only apps on macOS can hide their Dock icon when no main
//! window is visible and restore it when opening preferences or documents.

use std::sync::RwLock;

/// Activation policy mapped from Dock visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DockActivationPolicy {
    /// Normal app shown in Dock and Cmd+Tab switcher (`Regular`).
    #[default]
    Regular,
    /// Tray/menu-bar app hidden from Dock (`Accessory`).
    Accessory,
}

impl DockActivationPolicy {
    /// Computes the desired activation policy from the number of visible windows.
    ///
    /// When `show_in_dock_when_idle` is `false` and no windows are visible, the
    /// policy switches to [`Self::Accessory`] for tray-only behavior.
    #[must_use]
    pub const fn for_visible_windows(
        visible_window_count: usize,
        show_in_dock_when_idle: bool,
    ) -> Self {
        if visible_window_count > 0 || show_in_dock_when_idle {
            Self::Regular
        } else {
            Self::Accessory
        }
    }

    /// Returns the corresponding macOS AppKit `NSApplicationActivationPolicy` symbol name.
    #[must_use]
    pub const fn macos_policy_name(self) -> &'static str {
        match self {
            Self::Regular => "NSApplicationActivationPolicyRegular",
            Self::Accessory => "NSApplicationActivationPolicyAccessory",
        }
    }
}

static DOCK_VISIBLE: RwLock<bool> = RwLock::new(true);

/// Returns whether the Dock icon is currently requested to be visible.
pub fn is_dock_visible() -> bool {
    DOCK_VISIBLE.read().map(|guard| *guard).unwrap_or(true)
}

/// Returns the activation policy corresponding to the current Dock visibility.
pub fn dock_activation_policy() -> DockActivationPolicy {
    if is_dock_visible() {
        DockActivationPolicy::Regular
    } else {
        DockActivationPolicy::Accessory
    }
}

/// Applies `policy` to the running macOS application, returning `Ok(())` when
/// the host is not macOS or is not on the AppKit main thread.
pub fn apply_dock_activation_policy(policy: DockActivationPolicy) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        use objc2_foundation::MainThreadMarker;
        let Some(mtm) = MainThreadMarker::new() else {
            return Ok(());
        };
        let app = NSApplication::sharedApplication(mtm);
        let native = match policy {
            DockActivationPolicy::Regular => NSApplicationActivationPolicy::Regular,
            DockActivationPolicy::Accessory => NSApplicationActivationPolicy::Accessory,
        };
        app.setActivationPolicy(native);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = policy;
        Err("Dock activation policy is only available on macOS".to_string())
    }
}

/// Native Dock activation-policy backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDockVisibilityBackend;

impl NativeDockVisibilityBackend {
    /// Applies Dock visibility through AppKit.
    pub fn set_visible(&self, visible: bool) -> Result<DockActivationPolicy, String> {
        let policy = if visible {
            DockActivationPolicy::Regular
        } else {
            DockActivationPolicy::Accessory
        };
        apply_dock_activation_policy(policy)?;
        if let Ok(mut guard) = DOCK_VISIBLE.write() {
            *guard = visible;
        }
        Ok(policy)
    }
}

/// Toggles Dock icon visibility.
///
/// Returns `Some(policy)` if visibility changed, or `None` if unchanged.
pub fn set_dock_visibility(visible: bool) -> Option<DockActivationPolicy> {
    let mut guard = DOCK_VISIBLE.write().ok()?;
    if *guard == visible {
        return None;
    }
    *guard = visible;
    let policy = if visible {
        DockActivationPolicy::Regular
    } else {
        DockActivationPolicy::Accessory
    };
    #[cfg(target_os = "macos")]
    {
        let _ = apply_dock_activation_policy(policy);
    }
    Some(policy)
}

/// Restores the default visible Dock state without touching AppKit.
pub fn reset_dock_visibility() {
    if let Ok(mut guard) = DOCK_VISIBLE.write() {
        *guard = true;
    }
}

/// Clears Dock visibility overrides during application shutdown.
pub fn shutdown_dock_visibility() -> Result<(), String> {
    if !is_dock_visible() {
        set_dock_visibility(true);
    }
    #[cfg(target_os = "macos")]
    {
        apply_dock_activation_policy(DockActivationPolicy::Regular)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

/// Synchronizes global Dock visibility with the current visible window count.
///
/// Returns `Some(policy)` if the activation policy transitioned, or `None`
/// if it was already in the requested state.
pub fn sync_dock_visibility_for_visible_windows(
    visible_window_count: usize,
    show_in_dock_when_idle: bool,
) -> Option<DockActivationPolicy> {
    let policy =
        DockActivationPolicy::for_visible_windows(visible_window_count, show_in_dock_when_idle);
    set_dock_visibility(matches!(policy, DockActivationPolicy::Regular))
}

/// Returns whether macOS Dock visibility toggling is supported on `os`.
pub const fn dock_visibility_supported_for_os(os: &str) -> bool {
    let b = os.as_bytes();
    b.len() == 5 && b[0] == b'm' && b[1] == b'a' && b[2] == b'c' && b[3] == b'o' && b[4] == b's'
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn toggles_dock_visibility_and_reports_activation_policy() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(dock_visibility_supported_for_os("macos"));
        assert!(!dock_visibility_supported_for_os("linux"));

        let _ = set_dock_visibility(true);
        assert!(is_dock_visible());
        assert_eq!(dock_activation_policy(), DockActivationPolicy::Regular);
        assert_eq!(set_dock_visibility(true), None);

        assert_eq!(
            set_dock_visibility(false),
            Some(DockActivationPolicy::Accessory)
        );
        assert!(!is_dock_visible());
        assert_eq!(dock_activation_policy(), DockActivationPolicy::Accessory);
        assert_eq!(set_dock_visibility(false), None);

        assert_eq!(
            set_dock_visibility(true),
            Some(DockActivationPolicy::Regular)
        );
    }

    #[test]
    fn macos_policy_names_match_appkit_constants() {
        assert_eq!(
            DockActivationPolicy::Regular.macos_policy_name(),
            "NSApplicationActivationPolicyRegular"
        );
        assert_eq!(
            DockActivationPolicy::Accessory.macos_policy_name(),
            "NSApplicationActivationPolicyAccessory"
        );
    }

    #[test]
    fn syncs_policy_for_visible_window_transitions() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = set_dock_visibility(true);

        assert_eq!(
            DockActivationPolicy::for_visible_windows(0, false),
            DockActivationPolicy::Accessory
        );
        assert_eq!(
            DockActivationPolicy::for_visible_windows(0, true),
            DockActivationPolicy::Regular
        );
        assert_eq!(
            DockActivationPolicy::for_visible_windows(1, false),
            DockActivationPolicy::Regular
        );

        assert_eq!(sync_dock_visibility_for_visible_windows(0, true), None);
        assert_eq!(dock_activation_policy(), DockActivationPolicy::Regular);

        assert_eq!(
            sync_dock_visibility_for_visible_windows(0, false),
            Some(DockActivationPolicy::Accessory)
        );
        assert_eq!(sync_dock_visibility_for_visible_windows(0, false), None);
        assert_eq!(dock_activation_policy(), DockActivationPolicy::Accessory);

        assert_eq!(
            sync_dock_visibility_for_visible_windows(2, false),
            Some(DockActivationPolicy::Regular)
        );
        assert_eq!(sync_dock_visibility_for_visible_windows(1, false), None);
        assert_eq!(dock_activation_policy(), DockActivationPolicy::Regular);
    }

    #[test]
    fn native_backend_and_shutdown_reset_state() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_dock_visibility();
        assert!(is_dock_visible());

        let backend = NativeDockVisibilityBackend;
        #[cfg(target_os = "macos")]
        assert_eq!(
            backend.set_visible(false).unwrap(),
            DockActivationPolicy::Accessory
        );
        #[cfg(not(target_os = "macos"))]
        assert!(backend.set_visible(false).is_err());

        let _ = set_dock_visibility(false);
        assert!(!is_dock_visible());
        shutdown_dock_visibility().unwrap();
        assert!(is_dock_visible());
        assert_eq!(dock_activation_policy(), DockActivationPolicy::Regular);
        reset_dock_visibility();
    }
}
