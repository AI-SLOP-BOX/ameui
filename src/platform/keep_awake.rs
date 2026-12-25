//! Keep-awake / wakelock contract (`isIdleTimerDisabled` / `FLAG_KEEP_SCREEN_ON`) (#863).

pub trait KeepAwakeBackend {
    fn set_keep_screen_on(&self, enabled: bool) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopKeepAwakeBackend;

impl KeepAwakeBackend for NoopKeepAwakeBackend {
    fn set_keep_screen_on(&self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }
}

pub fn set_keep_screen_on_with(
    enabled: bool,
    backend: &dyn KeepAwakeBackend,
) -> Result<(), String> {
    backend.set_keep_screen_on(enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    struct Rec(Cell<bool>);
    impl KeepAwakeBackend for Rec {
        fn set_keep_screen_on(&self, e: bool) -> Result<(), String> {
            self.0.set(e);
            Ok(())
        }
    }
    #[test]
    fn toggles_keep_screen_on() {
        let b = Rec(Cell::new(false));
        set_keep_screen_on_with(true, &b).unwrap();
        assert!(b.0.get());
        set_keep_screen_on_with(false, &b).unwrap();
        assert!(!b.0.get());
    }
}
