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
    trigger_haptic_with(style, &NativeHapticBackend);
}

type HostHapticHandler = std::sync::Arc<dyn Fn(HapticStyle) + Send + Sync>;

static HOST_HAPTIC_HANDLER: std::sync::OnceLock<std::sync::Mutex<Option<HostHapticHandler>>> =
    std::sync::OnceLock::new();

fn host_haptic_slot() -> &'static std::sync::Mutex<Option<HostHapticHandler>> {
    HOST_HAPTIC_HANDLER.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_haptic_handler() -> Option<HostHapticHandler> {
    let slot = host_haptic_slot().lock().ok()?;
    slot.clone()
}

/// Registers a host callback used by [`NativeHapticBackend`] on platforms
/// without a direct Rust native API (for example Android's `Vibrator`).
pub fn register_host_haptic_handler(handler: impl Fn(HapticStyle) + Send + Sync + 'static) {
    if let Ok(mut slot) = host_haptic_slot().lock() {
        *slot = Some(std::sync::Arc::new(handler));
    }
}

/// Native haptic backend.
///
/// - iOS: `UIImpactFeedbackGenerator` / `UINotificationFeedbackGenerator` /
///   `UISelectionFeedbackGenerator`.
/// - macOS: `NSHapticFeedbackManager` (trackpad feedback).
/// - Android/other: forwards to a host-registered handler when present;
///   otherwise no-op (haptics are a best-effort hint).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeHapticBackend;

impl HapticBackend for NativeHapticBackend {
    fn trigger(&self, style: HapticStyle) {
        #[cfg(target_os = "ios")]
        {
            if ios_trigger(style) {
                return;
            }
        }
        #[cfg(target_os = "macos")]
        {
            if macos_trigger(style) {
                return;
            }
        }
        if let Some(handler) = host_haptic_handler() {
            handler(style);
        }
    }
}

#[cfg(target_os = "ios")]
fn ios_trigger(style: HapticStyle) -> bool {
    use objc2_foundation::MainThreadMarker;
    use objc2_ui_kit::{
        UIImpactFeedbackGenerator, UIImpactFeedbackStyle, UINotificationFeedbackGenerator,
        UINotificationFeedbackType, UISelectionFeedbackGenerator,
    };

    let Some(marker) = MainThreadMarker::new() else {
        return false;
    };
    // SAFETY: feedback generators are created and used on the main thread.
    unsafe {
        match style {
            HapticStyle::Light | HapticStyle::Medium | HapticStyle::Heavy => {
                let impact_style = match style {
                    HapticStyle::Light => UIImpactFeedbackStyle::Light,
                    HapticStyle::Medium => UIImpactFeedbackStyle::Medium,
                    _ => UIImpactFeedbackStyle::Heavy,
                };
                #[allow(deprecated)]
                let generator = UIImpactFeedbackGenerator::initWithStyle(
                    marker.alloc::<UIImpactFeedbackGenerator>(),
                    impact_style,
                );
                generator.impactOccurred();
            }
            HapticStyle::Selection => {
                let generator = UISelectionFeedbackGenerator::new(marker);
                generator.selectionChanged();
            }
            HapticStyle::Success => {
                let generator = UINotificationFeedbackGenerator::new(marker);
                generator.notificationOccurred(UINotificationFeedbackType::Success);
            }
            HapticStyle::Warning => {
                let generator = UINotificationFeedbackGenerator::new(marker);
                generator.notificationOccurred(UINotificationFeedbackType::Warning);
            }
        }
    }
    true
}

#[cfg(target_os = "macos")]
fn macos_trigger(style: HapticStyle) -> bool {
    use objc2_app_kit::{
        NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime,
        NSHapticFeedbackPerformer,
    };
    use objc2_foundation::MainThreadMarker;

    if MainThreadMarker::new().is_none() {
        return false;
    }
    let pattern = match style {
        HapticStyle::Selection => NSHapticFeedbackPattern::Alignment,
        HapticStyle::Success | HapticStyle::Warning => NSHapticFeedbackPattern::LevelChange,
        HapticStyle::Light | HapticStyle::Medium | HapticStyle::Heavy => {
            NSHapticFeedbackPattern::Generic
        }
    };
    // SAFETY: fetches the shared performer and sends feedback synchronously.
    unsafe {
        let performer = NSHapticFeedbackManager::defaultPerformer();
        performer.performFeedbackPattern_performanceTime(
            pattern,
            NSHapticFeedbackPerformanceTime::Now,
        );
    }
    true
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

    #[test]
    fn native_backend_forwards_to_host_handler_when_registered() {
        use std::sync::{Arc, Mutex};
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        register_host_haptic_handler(move |style| sink.lock().unwrap().push(style));
        trigger_haptic_with(HapticStyle::Medium, &NativeHapticBackend);
        #[cfg(target_os = "macos")]
        {
            // On non-main test threads macOS native feedback is skipped and
            // the host handler receives the event.
            assert_eq!(*seen.lock().unwrap(), vec![HapticStyle::Medium]);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = seen;
        if let Ok(mut slot) = host_haptic_slot().lock() {
            *slot = None;
        }
    }
}

#[cfg(test)]
mod host_callback_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn host_handler_can_re_register_during_trigger_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        static SEEN: AtomicBool = AtomicBool::new(false);
        SEEN.store(false, Ordering::SeqCst);
        register_host_haptic_handler(|_style| {
            SEEN.store(true, Ordering::SeqCst);
            register_host_haptic_handler(|_| {});
        });
        trigger_haptic_with(HapticStyle::Medium, &NativeHapticBackend);
        #[cfg(not(target_os = "macos"))]
        assert!(SEEN.load(Ordering::SeqCst));
        if let Ok(mut slot) = host_haptic_slot().lock() {
            *slot = None;
        }
    }
}
