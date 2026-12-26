//! Screen orientation lock contract (`UIInterfaceOrientationMask` / `setRequestedOrientation`) (#864).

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
}
