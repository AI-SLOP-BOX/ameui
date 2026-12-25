//! Windows taskbar overlay icon state (`ITaskbarList3::SetOverlayIcon`) (#946).
//!
//! Stores validated small RGBA status badges with accessibility descriptions
//! so Windows hosts can mirror them onto the taskbar button. Non-Windows
//! targets treat this as a no-op via the OS-gated helper.

use std::sync::RwLock;

/// Validated RGBA overlay badge image for a taskbar icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayIcon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl OverlayIcon {
    /// Construct an overlay icon if dimensions are non-zero and `rgba` has the
    /// exact expected byte length (`width * height * 4`).
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let expected = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        (rgba.len() == expected).then_some(Self {
            width,
            height,
            rgba,
        })
    }
}

/// Snapshot of the active taskbar overlay badge and accessible description.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OverlayIconState {
    pub icon: Option<OverlayIcon>,
    pub description: String,
}

static OVERLAY_ICON_STATE: RwLock<OverlayIconState> = RwLock::new(OverlayIconState {
    icon: None,
    description: String::new(),
});

/// Updates the taskbar overlay icon state (clearing description when `icon` is `None`).
pub fn set_overlay_icon(icon: Option<OverlayIcon>, description: &str) {
    if let Ok(mut guard) = OVERLAY_ICON_STATE.write() {
        if let Some(icon) = icon {
            guard.icon = Some(icon);
            guard.description = description.trim().to_owned();
        } else {
            guard.icon = None;
            guard.description.clear();
        }
    }
}

/// Returns the current taskbar overlay icon state.
pub fn overlay_icon_state() -> OverlayIconState {
    OVERLAY_ICON_STATE
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Returns whether taskbar overlay icons are supported on `os`.
pub const fn overlay_icon_supported_for_os(os: &str) -> bool {
    let b = os.as_bytes();
    b.len() == 7
        && b[0] == b'w'
        && b[1] == b'i'
        && b[2] == b'n'
        && b[3] == b'd'
        && b[4] == b'o'
        && b[5] == b'w'
        && b[6] == b's'
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn validates_overlay_icon_and_updates_state() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(overlay_icon_supported_for_os("windows"));
        assert!(!overlay_icon_supported_for_os("macos"));
        assert!(OverlayIcon::from_rgba(0, 16, vec![]).is_none());
        assert!(OverlayIcon::from_rgba(2, 2, vec![0; 15]).is_none());

        let icon = OverlayIcon::from_rgba(1, 1, vec![255, 0, 0, 255]).expect("valid 1x1 icon");
        set_overlay_icon(Some(icon.clone()), " 3 unread ");
        let state = overlay_icon_state();
        assert_eq!(state.icon, Some(icon));
        assert_eq!(state.description, "3 unread");

        set_overlay_icon(None, "ignored");
        let cleared = overlay_icon_state();
        assert_eq!(cleared.icon, None);
        assert!(cleared.description.is_empty());
    }
}
