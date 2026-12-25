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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Rec(Cell<ScreenOrientation>);
    impl OrientationBackend for Rec {
        fn set_orientation(&self, o: ScreenOrientation) -> Result<(), String> {
            self.0.set(o);
            Ok(())
        }
    }
    #[test]
    fn sets_preferred_orientation() {
        let b = Rec(Cell::new(ScreenOrientation::Auto));
        set_preferred_orientation_with(ScreenOrientation::Landscape, &b).unwrap();
        assert_eq!(b.0.get(), ScreenOrientation::Landscape);
    }
}
