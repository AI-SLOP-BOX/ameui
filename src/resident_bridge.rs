//! Cross-platform resident utility bridge (`nonactivating` popups, caret/cursor
//! anchoring, display freeze capture, local OCR, and background paste-back).

use std::fmt;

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

        fn capture_display(&self, _display_id: Option<u32>) -> Result<CapturedDisplay, BridgeError> {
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
}
