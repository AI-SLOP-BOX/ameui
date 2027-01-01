//! OS screen-reader active state query and change notification contract.
//!
//! Covers VoiceOver (`UIAccessibility.isVoiceOverRunning`), Android
//! `AccessibilityManager`, Windows `SPI_GETSCREENREADER`, and Linux AT-SPI2.

#![warn(clippy::undocumented_unsafe_blocks)]
/// Current screen-reader status reported by the host platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScreenReaderState {
    /// No active screen reader was detected.
    Inactive,
    /// A screen reader is actively running.
    Active,
    /// The platform does not expose screen-reader state.
    #[default]
    Unknown,
}

impl ScreenReaderState {
    /// Returns `true` when a screen reader is known to be active.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }

    /// Converts a boolean OS screen-reader flag into a [`ScreenReaderState`].
    #[must_use]
    pub const fn from_bool(active: bool) -> Self {
        if active { Self::Active } else { Self::Inactive }
    }

    /// Combines two screen-reader states (`Active` wins over `Inactive`/`Unknown`).
    #[must_use]
    pub const fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::Active, _) | (_, Self::Active) => Self::Active,
            (Self::Inactive, _) | (_, Self::Inactive) => Self::Inactive,
            (Self::Unknown, Self::Unknown) => Self::Unknown,
        }
    }
}

/// Event emitted when the OS screen-reader active state changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenReaderEvent {
    pub state: ScreenReaderState,
}

impl ScreenReaderEvent {
    /// Returns `true` when this event reports an active screen reader.
    #[must_use]
    pub const fn is_active(self) -> bool {
        self.state.is_active()
    }
}

/// Host backend contract for querying screen-reader status.
pub trait ScreenReaderBackend {
    /// Returns the current screen-reader state.
    fn state(&self) -> ScreenReaderState;

    /// Convenience helper returning `true` when a screen reader is active.
    fn is_screen_reader_active(&self) -> bool {
        self.state().is_active()
    }
}

/// Default no-op backend when the host does not expose screen-reader status.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopScreenReaderBackend;

impl ScreenReaderBackend for NoopScreenReaderBackend {
    fn state(&self) -> ScreenReaderState {
        ScreenReaderState::Unknown
    }
}

/// Native screen-reader backend.
///
/// - iOS: queries `UIAccessibilityIsVoiceOverRunning()`.
/// - Android: queries `AccessibilityManager.isEnabled()` and
///   `isTouchExplorationEnabled()` via JNI.
/// - Other platforms: reports [`ScreenReaderState::Unknown`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeScreenReaderBackend;

/// Maps Android `AccessibilityManager` flags to a screen-reader state.
#[allow(dead_code)]
fn android_accessibility_state(enabled: bool, touch_exploration: bool) -> ScreenReaderState {
    ScreenReaderState::from_bool(enabled && touch_exploration)
}

impl ScreenReaderBackend for NativeScreenReaderBackend {
    fn state(&self) -> ScreenReaderState {
        #[cfg(target_os = "ios")]
        {
            // SAFETY: UIAccessibilityIsVoiceOverRunning is a thread-safe
            // UIKit accessibility query with no preconditions.
            let active = unsafe { objc2_ui_kit::UIAccessibilityIsVoiceOverRunning() };
            ScreenReaderState::from_bool(active.as_bool())
        }
        #[cfg(target_os = "android")]
        {
            android_screen_reader_state().unwrap_or(ScreenReaderState::Unknown)
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            ScreenReaderState::Unknown
        }
    }
}

/// Returns `true` when the native platform reports an active screen reader.
#[must_use]
pub fn is_native_screen_reader_active() -> bool {
    NativeScreenReaderBackend.is_screen_reader_active()
}

#[cfg(target_os = "android")]
fn android_screen_reader_state() -> Option<ScreenReaderState> {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let app = crate::platform::android::android_app()?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return None;
    }
    // SAFETY: the JVM pointer is owned by the live AndroidApp handle and remains valid for the call.
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    vm.attach_current_thread(
        |env: &mut Env<'_>| -> Result<Option<ScreenReaderState>, JniErr> {
            let result = (|| -> Result<Option<ScreenReaderState>, JniErr> {
                // SAFETY: the activity jobject pointer comes from the live AndroidApp handle.
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                let service = env.new_string("accessibility")?;
                let manager = env
                    .call_method(
                        &*activity,
                        jni_str!("getSystemService"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                        &[JValue::Object(&service)],
                    )?
                    .l()?;
                if manager.is_null() {
                    return Ok(None);
                }
                let enabled = env
                    .call_method(&manager, jni_str!("isEnabled"), jni_sig!("()Z"), &[])?
                    .z()?;
                let touch = env
                    .call_method(
                        &manager,
                        jni_str!("isTouchExplorationEnabled"),
                        jni_sig!("()Z"),
                        &[],
                    )?
                    .z()?;
                Ok(Some(android_accessibility_state(enabled, touch)))
            })();
            if result.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        },
    )
    .ok()
    .flatten()
}

/// Queries whether a screen reader is currently active via `backend`.
#[must_use]
pub fn is_screen_reader_active(backend: &dyn ScreenReaderBackend) -> bool {
    backend.is_screen_reader_active()
}

/// Tracks screen-reader state transitions and emits events only on change.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScreenReaderTracker {
    current: ScreenReaderState,
}

impl ScreenReaderTracker {
    /// Creates a new tracker initialized with `initial`.
    #[must_use]
    pub const fn new(initial: ScreenReaderState) -> Self {
        Self { current: initial }
    }

    /// Returns the last observed state.
    #[must_use]
    pub const fn current(&self) -> ScreenReaderState {
        self.current
    }

    /// Returns `true` when the last observed state indicates an active screen reader.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.current.is_active()
    }

    /// Updates the tracked state and returns an event only when it changed.
    pub fn update(&mut self, next: ScreenReaderState) -> Option<ScreenReaderEvent> {
        if self.current == next {
            return None;
        }
        self.current = next;
        Some(ScreenReaderEvent { state: next })
    }

    /// Polls `backend` and emits an event if the screen-reader state changed.
    pub fn poll(&mut self, backend: &dyn ScreenReaderBackend) -> Option<ScreenReaderEvent> {
        self.update(backend.state())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedBackend(ScreenReaderState);

    impl ScreenReaderBackend for FixedBackend {
        fn state(&self) -> ScreenReaderState {
            self.0
        }
    }

    #[test]
    fn tracks_screen_reader_state_transitions() {
        let noop = NoopScreenReaderBackend;
        assert_eq!(noop.state(), ScreenReaderState::Unknown);
        assert!(!is_screen_reader_active(&noop));

        let mut tracker = ScreenReaderTracker::new(ScreenReaderState::Inactive);
        assert!(!tracker.is_active());
        assert_eq!(tracker.update(ScreenReaderState::Inactive), None);

        let on = tracker
            .update(ScreenReaderState::Active)
            .expect("expected active event");
        assert!(on.is_active());
        assert!(tracker.is_active());
        assert_eq!(tracker.current(), ScreenReaderState::Active);

        assert_eq!(tracker.update(ScreenReaderState::Active), None);
        let off = tracker
            .update(ScreenReaderState::Inactive)
            .expect("expected inactive event");
        assert!(!off.is_active());
    }

    #[test]
    fn combines_states_and_polls_backend() {
        assert_eq!(
            ScreenReaderState::from_bool(true),
            ScreenReaderState::Active
        );
        assert_eq!(
            ScreenReaderState::from_bool(false),
            ScreenReaderState::Inactive
        );
        assert_eq!(
            ScreenReaderState::Inactive.combine(ScreenReaderState::Active),
            ScreenReaderState::Active
        );

        let mut tracker = ScreenReaderTracker::new(ScreenReaderState::Unknown);
        let ev = tracker
            .poll(&FixedBackend(ScreenReaderState::Active))
            .expect("expected active event");
        assert!(ev.is_active());
        assert_eq!(tracker.poll(&FixedBackend(ScreenReaderState::Active)), None);
    }

    #[test]
    fn maps_android_accessibility_flags_and_native_backend_fallback() {
        assert_eq!(
            android_accessibility_state(true, true),
            ScreenReaderState::Active
        );
        assert_eq!(
            android_accessibility_state(true, false),
            ScreenReaderState::Inactive
        );
        assert_eq!(
            android_accessibility_state(false, true),
            ScreenReaderState::Inactive
        );
        let state = NativeScreenReaderBackend.state();
        assert_eq!(is_native_screen_reader_active(), state.is_active());
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        assert_eq!(state, ScreenReaderState::Unknown);
    }
}
