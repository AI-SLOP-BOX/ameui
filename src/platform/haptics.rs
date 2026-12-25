//! Optional mobile haptic feedback contract (`UIImpactFeedbackGenerator` / `performHapticFeedback`) (#852).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HapticStyle {
    Light,
    Medium,
    Heavy,
    Selection,
    Success,
    Warning,
}

pub trait HapticBackend {
    fn trigger(&self, style: HapticStyle);
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHapticBackend;

impl HapticBackend for NoopHapticBackend {
    fn trigger(&self, _style: HapticStyle) {}
}

pub fn trigger_haptic_with(style: HapticStyle, backend: &dyn HapticBackend) {
    backend.trigger(style);
}

pub fn trigger_haptic(style: HapticStyle) {
    trigger_haptic_with(style, &NoopHapticBackend);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    struct Rec(RefCell<Vec<HapticStyle>>);
    impl HapticBackend for Rec {
        fn trigger(&self, style: HapticStyle) {
            self.0.borrow_mut().push(style);
        }
    }
    #[test]
    fn triggers_haptic_styles() {
        trigger_haptic(HapticStyle::Selection);
        let b = Rec(RefCell::new(Vec::new()));
        trigger_haptic_with(HapticStyle::Light, &b);
        trigger_haptic_with(HapticStyle::Success, &b);
        assert_eq!(
            b.0.borrow().as_slice(),
            &[HapticStyle::Light, HapticStyle::Success]
        );
    }
}
