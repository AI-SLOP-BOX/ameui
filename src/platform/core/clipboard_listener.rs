//! Opt-in OS clipboard change notification contract.
//!
//! Covers Windows `AddClipboardFormatListener`, macOS `NSPasteboard.changeCount`,
//! and Linux X11 XFixes / Wayland data-control best-effort change tracking.

/// Event emitted when the OS clipboard sequence number advances.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipboardChangeEvent {
    pub sequence: u64,
}

/// Tracks OS clipboard change-counter transitions without emitting duplicates.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClipboardChangeTracker {
    last_sequence: u64,
}

impl ClipboardChangeTracker {
    /// Creates a new tracker seeded with the initial OS sequence count.
    #[must_use]
    pub const fn new(initial_sequence: u64) -> Self {
        Self {
            last_sequence: initial_sequence,
        }
    }

    /// Returns the most recently observed clipboard sequence number.
    #[must_use]
    pub const fn last_sequence(&self) -> u64 {
        self.last_sequence
    }

    /// Returns an event only when `next_sequence` differs from the last observed value.
    pub fn observe(&mut self, next_sequence: u64) -> Option<ClipboardChangeEvent> {
        if self.last_sequence == next_sequence {
            return None;
        }
        self.last_sequence = next_sequence;
        Some(ClipboardChangeEvent {
            sequence: next_sequence,
        })
    }

    /// Polls `backend` and emits an event if the host change counter changed.
    pub fn poll(&mut self, backend: &dyn ClipboardListenerBackend) -> Option<ClipboardChangeEvent> {
        let next = backend.change_count()?;
        self.observe(next)
    }

    /// Polls the native clipboard backend available on this platform.
    pub fn poll_native(&mut self) -> Option<ClipboardChangeEvent> {
        self.poll(&NativeClipboardListenerBackend)
    }
}

/// Host backend contract for subscribing to clipboard changes.
pub trait ClipboardListenerBackend {
    /// Returns the current clipboard change counter, when supported by the host.
    fn change_count(&self) -> Option<u64>;
}

/// Native clipboard polling backend backed by the desktop clipboard adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeClipboardListenerBackend;

impl ClipboardListenerBackend for NativeClipboardListenerBackend {
    fn change_count(&self) -> Option<u64> {
        platform_clipboard_change_count()
    }
}

#[cfg(target_os = "macos")]
fn platform_clipboard_change_count() -> Option<u64> {
    use objc2_app_kit::NSPasteboard;
    // SAFETY: `generalPasteboard` returns the process-wide shared NSPasteboard singleton on the main thread.
    let pasteboard = unsafe { NSPasteboard::generalPasteboard() };
    // SAFETY: `pasteboard` is a live NSPasteboard singleton and `changeCount` is a read-only integer property.
    Some(unsafe { pasteboard.changeCount() } as u64)
}

#[cfg(target_os = "windows")]
fn platform_clipboard_change_count() -> Option<u64> {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    // SAFETY: no preconditions; returns 0 when the clipboard is unavailable.
    let sequence = unsafe { GetClipboardSequenceNumber() };
    (sequence != 0).then_some(u64::from(sequence))
}

#[cfg(target_os = "ios")]
fn platform_clipboard_change_count() -> Option<u64> {
    use objc2::msg_send;
    use objc2_ui_kit::UIPasteboard;
    // SAFETY: `generalPasteboard` returns the shared UIPasteboard singleton on the main thread.
    let pasteboard = unsafe { UIPasteboard::generalPasteboard() };
    // SAFETY: `changeCount` is a read-only NSInteger property on UIPasteboard.
    let count: isize = unsafe { msg_send![&*pasteboard, changeCount] };
    Some(count.max(0) as u64)
}

#[cfg(all(target_os = "linux", feature = "clipboard"))]
fn platform_clipboard_change_count() -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let text = clipboard.get_text().ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    Some(hasher.finish())
}

#[cfg(target_os = "android")]
fn platform_clipboard_change_count() -> Option<u64> {
    use jni::objects::{JObject, JValue};
    use jni::{jni_sig, jni_str};
    use std::hash::{Hash, Hasher};
    let app = crate::platform::android::android_app()?;
    let Some((vm, act_ptr)) = crate::platform::android::jni_vm_and_activity(app) else {
        return None;
    };
    let text = vm
        .attach_current_thread(
            |env: &mut jni::Env<'_>| -> Result<String, jni::errors::Error> {
                let activity = crate::platform::android::activity_ref(env, act_ptr);
                let service = env.new_string("clipboard")?;
                let manager = env
                    .call_method(
                        &*activity,
                        jni_str!("getSystemService"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                        &[JValue::Object(&service)],
                    )?
                    .l()?;
                if manager.is_null() {
                    return Ok(String::new());
                }
                let clip = env
                    .call_method(
                        &manager,
                        jni_str!("getPrimaryClip"),
                        jni_sig!("()Landroid/content/ClipData;"),
                        &[],
                    )?
                    .l()?;
                if clip.is_null() {
                    return Ok(String::new());
                }
                let count: i32 = env
                    .call_method(&clip, jni_str!("getItemCount"), jni_sig!("()I"), &[])?
                    .i()?;
                if count <= 0 {
                    return Ok(String::new());
                }
                let item = env
                    .call_method(
                        &clip,
                        jni_str!("getItemAt"),
                        jni_sig!("(I)Landroid/content/ClipData$Item;"),
                        &[JValue::Int(0)],
                    )?
                    .l()?;
                let sequence = env
                    .call_method(
                        &item,
                        jni_str!("coerceToText"),
                        jni_sig!("(Landroid/content/Context;)Ljava/lang/CharSequence;"),
                        &[JValue::Object(&activity)],
                    )?
                    .l()?;
                if sequence.is_null() {
                    return Ok(String::new());
                }
                let text: JObject = env
                    .call_method(
                        &sequence,
                        jni_str!("toString"),
                        jni_sig!("()Ljava/lang/String;"),
                        &[],
                    )?
                    .l()?;
                if text.is_null() {
                    return Ok(String::new());
                }
                let java_string = jni::objects::JString::cast_local(env, text)?;
                Ok(java_string.try_to_string(env)?)
            },
        )
        .ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    Some(hasher.finish())
}

#[cfg(any(
    all(target_os = "linux", not(feature = "clipboard")),
    target_arch = "wasm32",
    not(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux",
        target_os = "ios",
        target_os = "android",
        target_arch = "wasm32"
    ))
))]
fn platform_clipboard_change_count() -> Option<u64> {
    None
}

/// Polls the native clipboard listener backend.
pub fn native_clipboard_change_count() -> Option<u64> {
    NativeClipboardListenerBackend.change_count()
}

/// Default no-op backend reporting no clipboard change counter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopClipboardListenerBackend;

impl ClipboardListenerBackend for NoopClipboardListenerBackend {
    fn change_count(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct StubClipboardBackend(Cell<Option<u64>>);

    impl ClipboardListenerBackend for StubClipboardBackend {
        fn change_count(&self) -> Option<u64> {
            self.0.get()
        }
    }

    #[test]
    fn native_backend_returns_optional_sequence_without_panicking() {
        let _ = NativeClipboardListenerBackend.change_count();
        let mut tracker = ClipboardChangeTracker::new(0);
        let _ = tracker.poll_native();
    }

    #[test]
    fn emits_only_when_clipboard_sequence_changes() {
        assert_eq!(NoopClipboardListenerBackend.change_count(), None);

        let mut tracker = ClipboardChangeTracker::new(5);
        assert_eq!(tracker.last_sequence(), 5);
        assert_eq!(tracker.observe(5), None);
        assert_eq!(
            tracker.observe(6),
            Some(ClipboardChangeEvent { sequence: 6 })
        );
        assert_eq!(tracker.last_sequence(), 6);
        assert_eq!(tracker.observe(6), None);

        let backend = StubClipboardBackend(Cell::new(Some(6)));
        assert_eq!(tracker.poll(&backend), None);
        backend.0.set(Some(9));
        assert_eq!(
            tracker.poll(&backend),
            Some(ClipboardChangeEvent { sequence: 9 })
        );
        backend.0.set(None);
        assert_eq!(tracker.poll(&backend), None);
    }
}
