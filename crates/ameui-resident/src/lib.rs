//! Cross-platform resident utility bridge (`nonactivating` popups, caret/cursor
//! anchoring, display freeze capture, local OCR, and background paste-back).

use std::fmt;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{LinuxSessionKind, LinuxX11ResidentBackend, detect_session_kind};
#[cfg(target_os = "macos")]
pub use macos::MacOsResidentBackend;
#[cfg(target_os = "windows")]
pub use windows::WindowsResidentBackend;

/// COM vtable slot indices for the UI Automation interfaces used by the
/// Windows resident backend. Kept together so the raw vtable arithmetic is
/// documented and testable on any host.
#[cfg(any(target_os = "windows", test))]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) mod com_slots {
    /// `IUnknown::QueryInterface`
    pub(crate) const IUNKNOWN_QUERY_INTERFACE: usize = 0;
    /// `IUnknown::Release`
    pub(crate) const IUNKNOWN_RELEASE: usize = 2;
    /// `IUIAutomation::GetFocusedElement`
    pub(crate) const IUIAUTOMATION_GET_FOCUSED_ELEMENT: usize = 8;
    /// `IUIAutomationElement::GetCurrentPattern`
    pub(crate) const IUIAUTOMATION_ELEMENT_GET_CURRENT_PATTERN: usize = 16;
    /// `IUIAutomationTextPattern` declares six methods after `IUnknown`.
    pub(crate) const IUIAUTOMATION_TEXT_PATTERN_METHODS: usize = 6;
    /// `IUIAutomationTextPattern2::GetCaretRange` is the first method added
    /// on top of `IUIAutomationTextPattern`.
    pub(crate) const IUIAUTOMATION_TEXT_PATTERN2_GET_CARET_RANGE: usize =
        3 + IUIAUTOMATION_TEXT_PATTERN_METHODS;
    /// `IUIAutomationTextRange::GetBoundingRectangles`
    pub(crate) const IUIAUTOMATION_TEXT_RANGE_GET_BOUNDING_RECTANGLES: usize = 10;
}

/// Deep-linkable OS settings pane for resident permission/onboarding flows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemSettingsPane {
    ScreenCapture,
    Accessibility,
    Microphone,
    Camera,
    Privacy,
    Custom(String),
}

#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows", target_os = "linux")),
    allow(dead_code)
)]
pub(crate) fn validate_custom_settings_uri(
    uri: &str,
    allowed_scheme: &str,
) -> Result<(), BridgeError> {
    let has_control_or_space = uri.chars().any(|c| c.is_control() || c.is_whitespace());
    let has_allowed_scheme = uri.split_once(':').is_some_and(|(scheme, rest)| {
        scheme.eq_ignore_ascii_case(allowed_scheme) && !rest.is_empty()
    });
    if has_control_or_space || !has_allowed_scheme {
        return Err(BridgeError::Failed(format!(
            "unsupported settings URI (expected `{allowed_scheme}:`): `{uri}`"
        )));
    }
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn windows_settings_uri(pane: &SystemSettingsPane) -> Result<String, BridgeError> {
    let uri = match pane {
        SystemSettingsPane::ScreenCapture => {
            "ms-settings:privacy-graphicscaptureprogrammatic".to_owned()
        }
        SystemSettingsPane::Accessibility => "ms-settings:easeofaccess".to_owned(),
        SystemSettingsPane::Microphone => "ms-settings:privacy-microphone".to_owned(),
        SystemSettingsPane::Camera => "ms-settings:privacy-webcam".to_owned(),
        SystemSettingsPane::Privacy => "ms-settings:privacy".to_owned(),
        SystemSettingsPane::Custom(uri) => {
            validate_custom_settings_uri(uri, "ms-settings")?;
            uri.clone()
        }
    };
    Ok(uri)
}

/// Metadata & screen bounds for an external OS window tracked by an overlay.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackedWindow {
    pub title: String,
    pub app_id: String,
    pub pid: u32,
    pub bounds: ScreenRect,
}

/// Abstract clipboard read/write adapter for temporary paste-and-restore flows.
pub trait ClipboardStore {
    fn get_text(&mut self) -> Result<Option<String>, BridgeError>;
    fn set_text(&mut self, text: &str) -> Result<(), BridgeError>;
}

/// Temporarily replaces the clipboard with `text`, invokes `paste_to_previous_app()`,
/// waits `restore_delay` so the target app can read the clipboard asynchronously,
/// and restores the previous clipboard text if one existed.
pub fn paste_text_preserving_clipboard<C: ClipboardStore>(
    backend: &dyn ResidentSystemBackend,
    clipboard: &mut C,
    text: &str,
    restore_delay: std::time::Duration,
) -> Result<(), BridgeError> {
    let previous = clipboard.get_text()?;
    clipboard.set_text(text)?;
    let paste_res = backend.paste_to_previous_app();
    if !restore_delay.is_zero() {
        std::thread::sleep(restore_delay);
    }
    if let Some(prev) = previous {
        let _ = clipboard.set_text(&prev);
    }
    paste_res
}

/// Logical or physical screen-space rectangle used for caret/cursor anchoring
/// and OCR region selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ScreenRect {
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub fn right(&self) -> f64 {
        self.x + self.width.max(0.0)
    }

    #[must_use]
    pub fn bottom(&self) -> f64 {
        self.y + self.height.max(0.0)
    }

    #[must_use]
    pub fn center(&self) -> (f64, f64) {
        (
            self.x + self.width.max(0.0) * 0.5,
            self.y + self.height.max(0.0) * 0.5,
        )
    }

    #[must_use]
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
}

/// Computes an anchored popup rectangle inside `work_area`.
///
/// Prefers placing the popup just below `caret` (flipping above `caret` when
/// bottom space is insufficient), and falls back to `cursor` when no system
/// caret rectangle is available.
#[must_use]
pub fn resolve_popup_anchor(
    caret: Option<ScreenRect>,
    cursor: (f64, f64),
    popup_size: (f64, f64),
    work_area: ScreenRect,
) -> ScreenRect {
    const GAP: f64 = 6.0;
    const CURSOR_OFFSET_Y: f64 = 12.0;

    let popup_w = popup_size.0.max(0.0);
    let popup_h = popup_size.1.max(0.0);

    let (raw_x, raw_y) = match caret {
        Some(c) => {
            let below_y = c.bottom() + GAP;
            let above_y = c.y - GAP - popup_h;
            let y = if below_y + popup_h <= work_area.bottom() || above_y < work_area.y {
                below_y
            } else {
                above_y
            };
            (c.x, y)
        }
        None => {
            let below_y = cursor.1 + CURSOR_OFFSET_Y;
            let above_y = cursor.1 - GAP - popup_h;
            let y = if below_y + popup_h <= work_area.bottom() || above_y < work_area.y {
                below_y
            } else {
                above_y
            };
            (cursor.0, y)
        }
    };

    let max_x = (work_area.right() - popup_w).max(work_area.x);
    let max_y = (work_area.bottom() - popup_h).max(work_area.y);
    ScreenRect::new(
        raw_x.clamp(work_area.x, max_x),
        raw_y.clamp(work_area.y, max_y),
        popup_w,
        popup_h,
    )
}

/// Frozen RGBA8 display snapshot for region selection or local OCR.
#[derive(Debug, Clone, PartialEq)]
pub struct CapturedDisplay {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub rgba_bytes: Vec<u8>,
}

/// Single recognized text block from [`ResidentSystemBackend::ocr_region`].
#[derive(Debug, Clone, PartialEq)]
pub struct OcrTextBlock {
    pub text: String,
    pub bounds: ScreenRect,
    pub confidence: f32,
}

/// Errors returned by [`ResidentSystemBackend`] operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BridgeError {
    Unsupported(&'static str),
    PermissionDenied(String),
    Failed(String),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(op) => write!(f, "resident bridge operation unsupported: {op}"),
            Self::PermissionDenied(msg) => write!(f, "permission denied: {msg}"),
            Self::Failed(msg) => write!(f, "resident bridge failed: {msg}"),
        }
    }
}

impl std::error::Error for BridgeError {}

/// Platform abstraction for resident launcher, clipboard-paste, and OCR utilities.
pub trait ResidentSystemBackend: Send + Sync {
    fn system_caret_rect(&self) -> Result<Option<ScreenRect>, BridgeError> {
        Err(BridgeError::Unsupported("system_caret_rect"))
    }

    fn cursor_screen_position(&self) -> Result<(f64, f64), BridgeError> {
        Err(BridgeError::Unsupported("cursor_screen_position"))
    }

    fn capture_display(&self, _display_id: Option<u32>) -> Result<CapturedDisplay, BridgeError> {
        Err(BridgeError::Unsupported("capture_display"))
    }

    fn ocr_region(
        &self,
        _image: &CapturedDisplay,
        _region: ScreenRect,
    ) -> Result<Vec<OcrTextBlock>, BridgeError> {
        Err(BridgeError::Unsupported("ocr_region"))
    }

    fn paste_to_previous_app(&self) -> Result<(), BridgeError> {
        Err(BridgeError::Unsupported("paste_to_previous_app"))
    }

    fn open_system_settings_pane(&self, _pane: SystemSettingsPane) -> Result<(), BridgeError> {
        Err(BridgeError::Unsupported("open_system_settings_pane"))
    }

    fn find_window(&self, _app_id_or_title: &str) -> Result<Option<TrackedWindow>, BridgeError> {
        Err(BridgeError::Unsupported("find_window"))
    }

    /// Resolves a popup anchor using `system_caret_rect`, falling back to
    /// `cursor_screen_position` when the caret is unavailable.
    fn resolve_anchor_for_popup(
        &self,
        popup_size: (f64, f64),
        work_area: ScreenRect,
    ) -> Result<ScreenRect, BridgeError> {
        let caret = self.system_caret_rect().ok().flatten();
        let cursor = match self.cursor_screen_position() {
            Ok(pos) => pos,
            Err(err) => {
                if caret.is_some() {
                    work_area.center()
                } else {
                    return Err(err);
                }
            }
        };
        Ok(resolve_popup_anchor(caret, cursor, popup_size, work_area))
    }
}

/// Default no-op backend returning [`BridgeError::Unsupported`] for all operations.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopResidentSystemBackend;

impl ResidentSystemBackend for NoopResidentSystemBackend {}

/// Returns the native [`ResidentSystemBackend`] for the current operating system.
#[must_use]
pub fn default_resident_backend() -> Box<dyn ResidentSystemBackend> {
    #[cfg(target_os = "macos")]
    {
        Box::new(MacOsResidentBackend)
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(WindowsResidentBackend)
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(LinuxX11ResidentBackend)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Box::new(NoopResidentSystemBackend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockBackend {
        caret: Result<Option<ScreenRect>, BridgeError>,
        cursor: Result<(f64, f64), BridgeError>,
        pasted: std::sync::atomic::AtomicBool,
    }

    impl ResidentSystemBackend for MockBackend {
        fn system_caret_rect(&self) -> Result<Option<ScreenRect>, BridgeError> {
            self.caret.clone()
        }

        fn cursor_screen_position(&self) -> Result<(f64, f64), BridgeError> {
            self.cursor.clone()
        }

        fn capture_display(
            &self,
            _display_id: Option<u32>,
        ) -> Result<CapturedDisplay, BridgeError> {
            Ok(CapturedDisplay {
                width: 2,
                height: 2,
                scale_factor: 2.0,
                rgba_bytes: vec![255; 16],
            })
        }

        fn ocr_region(
            &self,
            _image: &CapturedDisplay,
            region: ScreenRect,
        ) -> Result<Vec<OcrTextBlock>, BridgeError> {
            Ok(vec![OcrTextBlock {
                text: "hello".to_owned(),
                bounds: region,
                confidence: 0.98,
            }])
        }

        fn paste_to_previous_app(&self) -> Result<(), BridgeError> {
            self.pasted.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn resolve_popup_anchor_prefers_below_caret_then_flips_above_and_clamps() {
        let work = ScreenRect::new(0.0, 0.0, 1000.0, 800.0);

        // Plenty of space below caret -> place below.
        let below = resolve_popup_anchor(
            Some(ScreenRect::new(200.0, 100.0, 2.0, 20.0)),
            (500.0, 500.0),
            (300.0, 200.0),
            work,
        );
        assert_eq!(below, ScreenRect::new(200.0, 126.0, 300.0, 200.0));

        // Near bottom edge -> flip above caret and clamp right edge.
        let flipped = resolve_popup_anchor(
            Some(ScreenRect::new(850.0, 700.0, 2.0, 20.0)),
            (10.0, 10.0),
            (300.0, 200.0),
            work,
        );
        assert_eq!(flipped, ScreenRect::new(700.0, 494.0, 300.0, 200.0));

        // No caret -> fall back to cursor position.
        let cursor = resolve_popup_anchor(None, (120.0, 300.0), (240.0, 150.0), work);
        assert_eq!(cursor, ScreenRect::new(120.0, 312.0, 240.0, 150.0));
    }

    #[test]
    fn backend_anchor_falls_back_to_cursor_and_noop_returns_unsupported() {
        let noop = NoopResidentSystemBackend;
        assert_eq!(
            noop.system_caret_rect(),
            Err(BridgeError::Unsupported("system_caret_rect"))
        );
        assert_eq!(
            noop.paste_to_previous_app(),
            Err(BridgeError::Unsupported("paste_to_previous_app"))
        );

        let mock = MockBackend {
            caret: Err(BridgeError::PermissionDenied("ax".to_owned())),
            cursor: Ok((40.0, 50.0)),
            pasted: std::sync::atomic::AtomicBool::new(false),
        };
        let work = ScreenRect::new(0.0, 0.0, 800.0, 600.0);
        let anchored = mock.resolve_anchor_for_popup((200.0, 100.0), work).unwrap();
        assert_eq!(anchored, ScreenRect::new(40.0, 62.0, 200.0, 100.0));
        mock.paste_to_previous_app().unwrap();
        assert!(mock.pasted.load(std::sync::atomic::Ordering::SeqCst));
    }

    struct MemoryClipboard {
        text: Option<String>,
    }

    impl ClipboardStore for MemoryClipboard {
        fn get_text(&mut self) -> Result<Option<String>, BridgeError> {
            Ok(self.text.clone())
        }

        fn set_text(&mut self, text: &str) -> Result<(), BridgeError> {
            self.text = Some(text.to_owned());
            Ok(())
        }
    }

    #[test]
    fn paste_text_preserving_clipboard_restores_previous_value() {
        let backend = MockBackend {
            caret: Ok(None),
            cursor: Ok((0.0, 0.0)),
            pasted: std::sync::atomic::AtomicBool::new(false),
        };
        let mut clipboard = MemoryClipboard {
            text: Some("original-secret".to_owned()),
        };
        paste_text_preserving_clipboard(
            &backend,
            &mut clipboard,
            "temporary-snippet",
            std::time::Duration::from_millis(0),
        )
        .expect("paste must succeed");
        assert!(backend.pasted.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(clipboard.text.as_deref(), Some("original-secret"));
    }

    #[test]
    fn custom_settings_uri_validation_enforces_scheme_and_rejects_control_chars() {
        assert!(
            validate_custom_settings_uri(
                "x-apple.systempreferences:com.apple.preference.security",
                "x-apple.systempreferences"
            )
            .is_ok()
        );
        assert!(
            validate_custom_settings_uri("ms-settings:privacy-microphone", "ms-settings").is_ok()
        );
        assert!(validate_custom_settings_uri("MS-SETTINGS:privacy", "ms-settings").is_ok());

        for bad in [
            "",
            "ms-settings",
            "ms-settings:",
            "https://example.invalid",
            "ms-settings:privacy-microphone\n",
            "ms-settings:privacy microphone",
            "ms-settings:privacy\0",
            "javascript:alert(1)",
        ] {
            assert!(
                validate_custom_settings_uri(bad, "ms-settings").is_err(),
                "expected `{bad}` to be rejected"
            );
        }

        assert!(
            validate_custom_settings_uri("ms-settings:privacy", "x-apple.systempreferences")
                .is_err()
        );
    }

    #[test]
    fn windows_settings_uri_maps_each_pane() {
        assert_eq!(
            windows_settings_uri(&SystemSettingsPane::ScreenCapture).unwrap(),
            "ms-settings:privacy-graphicscaptureprogrammatic"
        );
        assert_eq!(
            windows_settings_uri(&SystemSettingsPane::Accessibility).unwrap(),
            "ms-settings:easeofaccess"
        );
        assert_eq!(
            windows_settings_uri(&SystemSettingsPane::Microphone).unwrap(),
            "ms-settings:privacy-microphone"
        );
        assert_eq!(
            windows_settings_uri(&SystemSettingsPane::Camera).unwrap(),
            "ms-settings:privacy-webcam"
        );
        assert_eq!(
            windows_settings_uri(&SystemSettingsPane::Privacy).unwrap(),
            "ms-settings:privacy"
        );
        assert_eq!(
            windows_settings_uri(&SystemSettingsPane::Custom(
                "ms-settings:privacy-location".to_owned()
            ))
            .unwrap(),
            "ms-settings:privacy-location"
        );
        assert!(
            windows_settings_uri(&SystemSettingsPane::Custom(
                "https://example.invalid".to_owned()
            ))
            .is_err()
        );
    }

    #[test]
    fn default_resident_backend_handles_headless_environment_without_panicking() {
        let backend = default_resident_backend();
        let _ = backend.cursor_screen_position();
        let _ = backend.find_window("System Settings");
    }

    #[test]
    fn ui_automation_vtable_slots_match_the_documented_interfaces() {
        use crate::com_slots::*;
        // IUIAutomationTextPattern2 inherits the six IUIAutomationTextPattern
        // methods after IUnknown, so GetCaretRange lives at slot 9 (not 10,
        // which is RangeFromAnnotation).
        assert_eq!(IUIAUTOMATION_TEXT_PATTERN2_GET_CARET_RANGE, 9);
        assert_eq!(IUIAUTOMATION_TEXT_PATTERN2_GET_CARET_RANGE, 3 + 6);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_x11_backend_reads_cursor_and_display_when_display_env_is_set() {
        if std::env::var_os("DISPLAY").is_none() {
            return;
        }
        let backend = LinuxX11ResidentBackend;
        let (x, y) = backend
            .cursor_screen_position()
            .expect("X11 query_pointer should succeed under Xvfb");
        assert!(x >= 0.0 && y >= 0.0);
        let cap = backend
            .capture_display(None)
            .expect("X11 capture_display should succeed under Xvfb");
        assert!(cap.width > 0 && cap.height > 0);
        assert_eq!(
            cap.rgba_bytes.len(),
            (cap.width as usize) * (cap.height as usize) * 4
        );
    }
}
