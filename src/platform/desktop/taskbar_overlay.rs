//! Windows taskbar overlay icon state (`ITaskbarList3::SetOverlayIcon`) (#946).
//!
//! Stores validated small RGBA status badges with accessibility descriptions
//! so Windows hosts can mirror them onto the taskbar button. Non-Windows
//! targets treat this as a no-op via the OS-gated helper.

use std::collections::BTreeMap;
use std::sync::{LazyLock, RwLock};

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
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        (rgba.len() == expected).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    /// Returns the total number of pixels in this icon.
    #[must_use]
    pub fn pixel_count(&self) -> usize {
        (self.width as usize).saturating_mul(self.height as usize)
    }

    /// Returns `true` when the icon is square.
    #[must_use]
    pub const fn is_square(&self) -> bool {
        self.width == self.height
    }

    /// Returns `true` when dimensions are in the typical Windows taskbar badge range (`16x16`..=`32x32`).
    #[must_use]
    pub const fn is_recommended_size(&self) -> bool {
        self.is_square() && self.width >= 16 && self.width <= 32
    }

    /// Returns `true` when every pixel has alpha `0`.
    #[must_use]
    pub fn is_fully_transparent(&self) -> bool {
        self.rgba.chunks_exact(4).all(|px| px[3] == 0)
    }
}

/// Snapshot of the active taskbar overlay badge and accessible description.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OverlayIconState {
    pub icon: Option<OverlayIcon>,
    pub description: String,
}

impl OverlayIconState {
    /// Returns `true` when no overlay icon is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.icon.is_none()
    }
}

static OVERLAY_ICON_STATE: RwLock<OverlayIconState> = RwLock::new(OverlayIconState {
    icon: None,
    description: String::new(),
});

static WINDOW_OVERLAY_ICONS: LazyLock<RwLock<BTreeMap<String, OverlayIconState>>> =
    LazyLock::new(|| RwLock::new(BTreeMap::new()));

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

/// Updates the overlay icon state for a specific window key.
///
/// Blank/whitespace-only keys are ignored and return `false`. Passing `None`
/// removes the entry for that window.
pub fn set_window_overlay_icon(
    window_key: &str,
    icon: Option<OverlayIcon>,
    description: &str,
) -> bool {
    let key = window_key.trim();
    if key.is_empty() {
        return false;
    }
    let Ok(mut guard) = WINDOW_OVERLAY_ICONS.write() else {
        return false;
    };
    if let Some(icon) = icon {
        guard.insert(
            key.to_owned(),
            OverlayIconState {
                icon: Some(icon),
                description: description.trim().to_owned(),
            },
        );
    } else {
        guard.remove(key);
    }
    true
}

/// Returns the overlay icon state registered for `window_key`.
#[must_use]
pub fn window_overlay_icon_state(window_key: &str) -> OverlayIconState {
    WINDOW_OVERLAY_ICONS
        .read()
        .ok()
        .and_then(|guard| guard.get(window_key.trim()).cloned())
        .unwrap_or_default()
}

/// Clears the overlay icon entry for `window_key`.
pub fn clear_window_overlay_icon(window_key: &str) {
    if let Ok(mut guard) = WINDOW_OVERLAY_ICONS.write() {
        guard.remove(window_key.trim());
    }
}

/// Clears the global and every per-window overlay icon.
pub fn clear_all_overlay_icons() {
    set_overlay_icon(None, "");
    if let Ok(mut guard) = WINDOW_OVERLAY_ICONS.write() {
        guard.clear();
    }
}

/// Releases all overlay icon state during application shutdown.
pub fn shutdown_taskbar_overlays() {
    clear_all_overlay_icons();
}

/// Builds the Windows PowerShell script that sets an overlay icon on `hwnd`.
///
/// The script is pure and testable; execution is performed by the host when a
/// native window handle is available (`AMEUI_TASKBAR_HWND`).
#[must_use]
pub fn windows_overlay_ps_script(
    hwnd: u64,
    icon_path: &std::path::Path,
    description: &str,
) -> String {
    let icon_path = super::escape_powershell_single_quoted(&icon_path.to_string_lossy());
    let description = super::escape_powershell_single_quoted(description);
    format!(
        "Add-Type -AssemblyName System.Drawing; \
         Add-Type -TypeDefinition @\"\n\
         using System;\n\
         using System.Runtime.InteropServices;\n\
         [ComImport, Guid(\"ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf\"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]\n\
         interface ITaskbarList3 {{\n\
           void HrInit(); void AddTab(IntPtr h); void DeleteTab(IntPtr h); void ActivateTab(IntPtr h); void SetActiveAlt(IntPtr h);\n\
           void MarkFullscreenWindow(IntPtr h, [MarshalAs(UnmanagedType.Bool)] bool f);\n\
           void SetProgressValue(IntPtr h, ulong c, ulong t); void SetProgressState(IntPtr h, int s);\n\
           void RegisterTab(IntPtr t, IntPtr m); void UnregisterTab(IntPtr t); void SetTabOrder(IntPtr t, IntPtr a);\n\
           void SetTabActive(IntPtr t, IntPtr m, uint d); void ThumbBarAddButtons(IntPtr h, uint c, IntPtr b);\n\
           void ThumbBarUpdateButtons(IntPtr h, uint c, IntPtr b); void ThumbBarSetImageList(IntPtr h, IntPtr i);\n\
           void SetOverlayIcon(IntPtr h, IntPtr icon, [MarshalAs(UnmanagedType.LPWStr)] string desc);\n\
         }}\n\
         public static class Overlay {{\n\
           public static void Set(IntPtr hwnd, IntPtr icon, string desc) {{\n\
             var t = (ITaskbarList3)new TaskbarList(); t.HrInit(); t.SetOverlayIcon(hwnd, icon, desc);\n\
           }}\n\
           [ComImport, Guid(\"56FDF344-FD6D-11d0-958A-006097C9A090\")]\n\
           class TaskbarList {{}}\n\
         }}\n\
         \"@; \
         $icon = New-Object System.Drawing.Icon('{icon_path}'); \
         [Overlay]::Set([IntPtr]{hwnd}, $icon.Handle, '{description}'); \
         $icon.Dispose()"
    )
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
        assert_eq!(icon.pixel_count(), 1);
        assert!(icon.is_square());
        assert!(!icon.is_recommended_size());
        assert!(!icon.is_fully_transparent());

        let blank = OverlayIcon::from_rgba(16, 16, vec![0; 16 * 16 * 4]).expect("valid 16x16 icon");
        assert!(blank.is_recommended_size());
        assert!(blank.is_fully_transparent());

        set_overlay_icon(Some(icon.clone()), " 3 unread ");
        let state = overlay_icon_state();
        assert!(!state.is_empty());
        assert_eq!(state.icon, Some(icon));
        assert_eq!(state.description, "3 unread");

        set_overlay_icon(None, "ignored");
        let cleared = overlay_icon_state();
        assert!(cleared.is_empty());
        assert_eq!(cleared.icon, None);
        assert!(cleared.description.is_empty());
    }

    #[test]
    fn tracks_per_window_overlay_icons() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_window_overlay_icon("main");
        let icon = OverlayIcon::from_rgba(1, 1, vec![0, 255, 0, 255]).expect("valid icon");

        assert!(!set_window_overlay_icon("   ", Some(icon.clone()), "bad"));
        assert!(set_window_overlay_icon(
            "main",
            Some(icon.clone()),
            " Online "
        ));
        let fetched = window_overlay_icon_state("main");
        assert_eq!(fetched.icon, Some(icon));
        assert_eq!(fetched.description, "Online");

        clear_window_overlay_icon("main");
        assert!(window_overlay_icon_state("main").is_empty());
    }

    #[test]
    fn shutdown_clears_global_and_window_overlays() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let icon = OverlayIcon::from_rgba(16, 16, vec![255; 16 * 16 * 4]).unwrap();
        set_overlay_icon(Some(icon.clone()), "busy");
        set_window_overlay_icon("win-a", Some(icon), "working");
        assert!(!overlay_icon_state().is_empty());
        assert!(!window_overlay_icon_state("win-a").is_empty());

        shutdown_taskbar_overlays();
        assert!(overlay_icon_state().is_empty());
        assert!(window_overlay_icon_state("win-a").is_empty());

        let script = windows_overlay_ps_script(42, std::path::Path::new("C:\\a'b.ico"), "it's");
        assert!(script.contains("SetOverlayIcon"));
        assert!(script.contains("[IntPtr]42"));
        assert!(script.contains("'it''s'"));
        assert!(script.contains("C:\\a''b.ico"));

        let hostile = windows_overlay_ps_script(
            7,
            std::path::Path::new("C:\\a\u{2019}b.ico"),
            "say \"hi\"\u{2018}\nline",
        );
        assert!(hostile.contains("C:\\a''b.ico"));
        assert!(hostile.contains("'say \"hi\"'' line'"));
        assert!(!hostile.contains('\u{2019}'));
        assert!(!hostile.contains('\u{2018}'));
    }
}
