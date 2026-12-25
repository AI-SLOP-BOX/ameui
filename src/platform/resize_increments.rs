//! Window resize-increment snapping for terminals and cell-grid apps (#938).
//!
//! Validates optional logical `(width, height)` cell steps and snaps proposed
//! window dimensions cleanly to integer grid multiples.

use std::sync::RwLock;

/// Validated logical resize step `(cell_width, cell_height)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResizeIncrements {
    pub width: f32,
    pub height: f32,
}

impl ResizeIncrements {
    /// Create resize increments when both dimensions are finite and strictly positive.
    pub fn new(width: f32, height: f32) -> Option<Self> {
        if width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0 {
            Some(Self { width, height })
        } else {
            None
        }
    }

    /// Snap a requested logical size to the nearest integer multiple of this step
    /// (at least one cell in each dimension).
    pub fn snap_size(self, width: f32, height: f32) -> (f32, f32) {
        let cols = (width / self.width).round().max(1.0);
        let rows = (height / self.height).round().max(1.0);
        (cols * self.width, rows * self.height)
    }
}

static RESIZE_INCREMENTS: RwLock<Option<ResizeIncrements>> = RwLock::new(None);

/// Returns the currently configured window resize increments, if any.
pub fn resize_increments() -> Option<ResizeIncrements> {
    RESIZE_INCREMENTS.read().ok().and_then(|guard| *guard)
}

/// Updates the window resize increments (`None` disables grid snapping).
pub fn set_resize_increments(
    increments: Option<ResizeIncrements>,
) -> Option<Option<ResizeIncrements>> {
    let mut guard = RESIZE_INCREMENTS.write().ok()?;
    let sanitized = increments.and_then(|inc| ResizeIncrements::new(inc.width, inc.height));
    if *guard == sanitized {
        return None;
    }
    *guard = sanitized;
    Some(sanitized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn validates_and_snaps_resize_increments() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(ResizeIncrements::new(0.0, 16.0), None);
        assert_eq!(ResizeIncrements::new(8.0, f32::NAN), None);

        let cell = ResizeIncrements::new(9.0, 18.0).expect("valid cell size");
        assert_eq!(cell.snap_size(94.0, 35.0), (90.0, 36.0));
        assert_eq!(cell.snap_size(1.0, 1.0), (9.0, 18.0));

        let _ = set_resize_increments(None);
        assert_eq!(set_resize_increments(Some(cell)), Some(Some(cell)));
        assert_eq!(resize_increments(), Some(cell));
        assert_eq!(set_resize_increments(Some(cell)), None);
        let _ = set_resize_increments(None);
    }
}
