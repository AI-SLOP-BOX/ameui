//! Haptic feedback hook (REQ-049 follow-through / リクエスト.md アニメーション一貫仕様).
//!
//! Ownership (#3288): this module queues interaction `HapticKind` events for a
//! host to map. The mobile OS style contract lives in
//! `crate::platform::haptics` (`src/platform/mobile/haptics.rs`).
//!
//! Hosts that ship on a touch-capable desktop (and future tablet APIs) can
//! surface a small, deduplicated stream of interaction-completed haptics to
//! the OS actuator. The runtime knows nothing about force feedback hardware;
//! it only reports *what the user just confirmed with their hand* — a tap on
//! a button or a selection on a row. Hosts opt in by calling
//! `AmeRuntime::set_haptic_sink` or polling `take_pending_haptics()`; apps that
//! never register a sink observe zero overhead beyond a `Vec::is_empty` check.

/// The class of interaction that just completed. Hosts usually map these to
/// distinct hardware presets (sharp tap vs. soft tick vs. success halo).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HapticKind {
    /// A tap on an action-bearing control.
    Tap,
    /// Selecting a row / selection item / radio-like control.
    Selection,
    /// Adjusted numeric input (Stepper, Slider, DragValue, Pagination, …).
    Step,
    /// An irreversible commit (save/restore/apply template/delete with a confirm).
    Commit,
    /// A recoverable warning or retryable error the user dismissed.
    Warning,
    /// Error toast proposed or host on_failure action fired.
    Error,
}

/// One haptic the interaction layer wants the host to fire. `action_id` is the
/// user-facing action that completed; hosts can refine classification/filtering
/// on the action name before dispatching to hardware.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HapticEvent {
    pub kind: HapticKind,
    pub action_id: String,
}

impl HapticEvent {
    pub fn new(kind: HapticKind, action_id: impl Into<String>) -> Self {
        Self {
            kind,
            action_id: action_id.into(),
        }
    }
}

/// Host-provided haptic sink. Boxed to type-erase any closure the host
/// registers; exposes the closure call inline for the runtime.
pub struct HapticSink(pub Box<dyn FnMut(&HapticEvent) + Send>);

impl std::fmt::Debug for HapticSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<haptic sink>")
    }
}

impl HapticKind {
    /// Canonical macOS `NSHapticFeedbackPattern` identifier for hosts bridging
    /// `HapticEvent` to AppKit's `NSHapticFeedbackManager`.
    pub const fn macos_feedback_pattern_name(self) -> &'static str {
        match self {
            Self::Tap | Self::Commit | Self::Warning | Self::Error => "generic",
            Self::Selection => "alignment",
            Self::Step => "levelChange",
        }
    }

    /// Canonical Android `HapticFeedbackConstants` integer for mobile bridges.
    /// (`VIRTUAL_KEY=1`, `CLOCK_TICK=4`, `CONFIRM=16`, `REJECT=17`).
    pub const fn android_haptic_constant(self) -> i32 {
        match self {
            Self::Tap => 1,
            Self::Selection | Self::Step => 4,
            Self::Commit => 16,
            Self::Warning | Self::Error => 17,
        }
    }

    /// Canonical iOS UIKit feedback generator class/style label for mobile bridges.
    pub const fn ios_feedback_style(self) -> &'static str {
        match self {
            Self::Tap => "impact_light",
            Self::Selection | Self::Step => "selection",
            Self::Commit => "notification_success",
            Self::Warning => "notification_warning",
            Self::Error => "notification_error",
        }
    }
}

/// Map an interaction [`HapticKind`] onto the platform haptic backend's
/// [`crate::platform::HapticStyle`] (#3170).
pub const fn platform_haptic_style(kind: HapticKind) -> crate::platform::HapticStyle {
    use crate::platform::HapticStyle;
    match kind {
        HapticKind::Tap => HapticStyle::Light,
        HapticKind::Selection => HapticStyle::Selection,
        HapticKind::Step => HapticStyle::Light,
        HapticKind::Commit => HapticStyle::Success,
        HapticKind::Warning | HapticKind::Error => HapticStyle::Warning,
    }
}

/// Fires one haptic on the OS-native backend (macOS trackpad / mobile
/// `UIImpactFeedbackGenerator` / Android vibrator). Hosts that ship their own
/// hardware bridge can still override this via `set_haptic_sink`.
pub fn trigger_platform_haptic(kind: HapticKind) {
    crate::platform::trigger_haptic(platform_haptic_style(kind));
}

/// The default `AmeRuntime` haptic sink (#3170): forwards every queued
/// interaction directly to the platform haptic backend so Selection / Step /
/// Tap feedback fires without the host registering anything.
pub fn default_platform_sink() -> HapticSink {
    HapticSink(Box::new(|event: &HapticEvent| {
        trigger_platform_haptic(event.kind);
    }))
}

#[cfg(test)]
mod tests {
    use super::HapticKind;

    #[test]
    fn haptic_kind_maps_to_macos_feedback_patterns() {
        assert_eq!(HapticKind::Tap.macos_feedback_pattern_name(), "generic");
        assert_eq!(
            HapticKind::Selection.macos_feedback_pattern_name(),
            "alignment"
        );
        assert_eq!(
            HapticKind::Step.macos_feedback_pattern_name(),
            "levelChange"
        );
        assert_eq!(HapticKind::Commit.macos_feedback_pattern_name(), "generic");
    }

    #[test]
    fn haptic_kind_maps_to_android_and_ios_constants() {
        assert_eq!(HapticKind::Tap.android_haptic_constant(), 1);
        assert_eq!(HapticKind::Selection.android_haptic_constant(), 4);
        assert_eq!(HapticKind::Commit.android_haptic_constant(), 16);
        assert_eq!(HapticKind::Error.android_haptic_constant(), 17);
        assert_eq!(HapticKind::Selection.ios_feedback_style(), "selection");
        assert_eq!(HapticKind::Error.ios_feedback_style(), "notification_error");
    }

    /// PIN (#3170): a runtime-installed default sink forwards events to the
    /// native backend without the host registering anything.
    #[test]
    fn default_platform_sink_forwards_to_native_backend() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        CALLS.store(0, Ordering::SeqCst);
        crate::platform::register_host_haptic_handler(move |_style| {
            CALLS.fetch_add(1, Ordering::SeqCst);
        });
        let mut sink = super::default_platform_sink();
        (sink.0)(&super::HapticEvent::new(
            super::HapticKind::Selection,
            "row",
        ));
        assert!(
            CALLS.load(Ordering::SeqCst) >= 1,
            "default sink must reach the native backend"
        );
        let _ = Arc::new(());
    }
}
