//! Taskbar / window-switcher visibility flag (`skip_taskbar`) (#942).
//!
//! Tray popups, floating launchers, and desktop utility overlays can hide their
//! taskbar entry (mapping to Windows `WS_EX_TOOLWINDOW` / `ITaskbarList::DeleteTab`
//! and Linux `_NET_WM_STATE_SKIP_TASKBAR`).

use std::sync::RwLock;

static SKIP_TASKBAR: RwLock<bool> = RwLock::new(false);

/// Returns whether the primary window currently requests skipping the taskbar.
pub fn skip_taskbar() -> bool {
    SKIP_TASKBAR.read().map(|guard| *guard).unwrap_or(false)
}

/// Updates the `skip_taskbar` preference, returning `Some(new_value)` on change.
pub fn set_skip_taskbar(skip: bool) -> Option<bool> {
    let mut guard = SKIP_TASKBAR.write().ok()?;
    if *guard == skip {
        return None;
    }
    *guard = skip;
    Some(skip)
}

/// Returns whether taskbar skipping is conventionally supported on `os`.
pub const fn skip_taskbar_supported_for_os(os: &str) -> bool {
    let b = os.as_bytes();
    (b.len() == 7
        && b[0] == b'w'
        && b[1] == b'i'
        && b[2] == b'n'
        && b[3] == b'd'
        && b[4] == b'o'
        && b[5] == b'w'
        && b[6] == b's')
        || (b.len() == 5
            && b[0] == b'l'
            && b[1] == b'i'
            && b[2] == b'n'
            && b[3] == b'u'
            && b[4] == b'x')
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn updates_skip_taskbar_and_reports_os_support() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(skip_taskbar_supported_for_os("windows"));
        assert!(skip_taskbar_supported_for_os("linux"));
        assert!(!skip_taskbar_supported_for_os("macos"));

        let _ = set_skip_taskbar(false);
        assert!(!skip_taskbar());
        assert_eq!(set_skip_taskbar(false), None);
        assert_eq!(set_skip_taskbar(true), Some(true));
        assert!(skip_taskbar());
        assert_eq!(set_skip_taskbar(true), None);
        let _ = set_skip_taskbar(false);
    }
}
