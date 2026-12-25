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

/// Toggles Dock icon visibility.
///
/// Returns `Some(policy)` if visibility changed, or `None` if unchanged.
pub fn set_dock_visibility(visible: bool) -> Option<DockActivationPolicy> {
    let mut guard = DOCK_VISIBLE.write().ok()?;
    if *guard == visible {
        return None;
    }
    *guard = visible;
    Some(if visible {
        DockActivationPolicy::Regular
    } else {
        DockActivationPolicy::Accessory
    })
}

/// Returns whether macOS Dock visibility toggling is supported on `os`.
pub const fn dock_visibility_supported_for_os(os: &str) -> bool {
    let b = os.as_bytes();
    b.len() == 5
        && b[0] == b'm'
        && b[1] == b'a'
        && b[2] == b'c'
        && b[3] == b'o'
        && b[4] == b's'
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
}
