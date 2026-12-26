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

impl HapticStyle {
    /// Returns `true` for physical impact feedback styles.
    #[must_use]
    pub const fn is_impact(self) -> bool {
        matches!(self, Self::Light | Self::Medium | Self::Heavy)
    }

    /// Returns `true` for semantic notification feedback styles.
    #[must_use]
    pub const fn is_notification(self) -> bool {
        matches!(self, Self::Success | Self::Warning)
    }

    /// Canonical lowercase identifier for diagnostics and serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::Heavy => "heavy",
            Self::Selection => "selection",
            Self::Success => "success",
            Self::Warning => "warning",
        }
    }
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

/// Triggers haptic feedback only when `enabled` is `true`.
pub fn trigger_haptic_if_enabled(enabled: bool, style: HapticStyle, backend: &dyn HapticBackend) {
    if enabled {
        trigger_haptic_with(style, backend);
    }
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
        trigger_haptic_if_enabled(false, HapticStyle::Heavy, &b);
        trigger_haptic_if_enabled(true, HapticStyle::Warning, &b);
        assert_eq!(
            b.0.borrow().as_slice(),
            &[
                HapticStyle::Light,
                HapticStyle::Success,
                HapticStyle::Warning
            ]
        );
        assert!(HapticStyle::Light.is_impact());
        assert!(!HapticStyle::Selection.is_impact());
        assert!(HapticStyle::Success.is_notification());
        assert_eq!(HapticStyle::Warning.as_str(), "warning");
    }
}
