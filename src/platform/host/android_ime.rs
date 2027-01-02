//! Android soft-keyboard text-input overlay bridge (#2567).
//!
//! winit's `android-native-activity` backend shows the system keyboard through
//! `ANativeActivity_showSoftInput`, but a `NativeActivity` owns no `View`, so
//! the IME has no `InputConnection` to talk to and no preedit/commit events
//! ever reach winit's [`winit::event::Ime`] stream. Hosts that need CJK or
//! soft-keyboard input therefore install a lightweight text-input overlay view
//! (see `examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeImeOverlay.kt`)
//! and forward its `InputConnection` callbacks through the functions in this
//! module.
//!
//! The module owns two directions:
//!
//! - **Runtime to overlay**: [`report_platform_ime_allowed`] and
//!   [`report_platform_ime_cursor_area`] mirror the focused text field's IME
//!   demand into the registered [`AndroidImeBridge`].
//! - **Overlay to runtime**: [`push_android_ime_event`] hands composition
//!   updates to the event-loop listener installed with
//!   [`set_android_ime_event_listener`], which replays them as
//!   `WindowEvent::Ime` so the existing text-editing pipeline handles them.

use std::sync::{Arc, RwLock};

/// Composition event forwarded from a host text-input overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AndroidImeEvent {
    /// The overlay gained focus and the IME is allowed to compose text.
    Enabled,
    /// The overlay lost focus; pending composition must be cleared.
    Disabled,
    /// Ongoing composition (`preedit`) with an optional UTF-8 byte cursor range.
    Preedit {
        text: String,
        cursor: Option<(usize, usize)>,
    },
    /// Committed text; an empty string clears the composition.
    Commit(String),
    /// The soft keyboard deleted characters before the caret (backspace).
    Backspace(usize),
}

impl AndroidImeEvent {
    /// Converts the overlay event into a winit IME event.
    ///
    /// Editing commands that winit has no IME event for (backspace) return
    /// `None` and are replayed through the runtime's key path instead.
    #[must_use]
    pub fn to_winit(&self) -> Option<winit::event::Ime> {
        match self {
            Self::Enabled => Some(winit::event::Ime::Enabled),
            Self::Disabled => Some(winit::event::Ime::Disabled),
            Self::Preedit { text, cursor } => {
                Some(winit::event::Ime::Preedit(text.clone(), *cursor))
            }
            Self::Commit(text) => Some(winit::event::Ime::Commit(text.clone())),
            Self::Backspace(_) => None,
        }
    }
}

/// Snapshot of the runtime's current text-input demand that an overlay mirrors.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AndroidImeRequest {
    /// Whether a text field wants soft-keyboard input right now.
    pub allowed: bool,
    /// Focused field's cursor rectangle in physical pixels: `(x, y, width, height)`.
    pub cursor_area: Option<(f32, f32, f32, f32)>,
}

/// Host adapter that mirrors [`AndroidImeRequest`] into a native overlay view.
pub trait AndroidImeBridge: Send + Sync {
    /// Called with the full request whenever the allowed flag or cursor area changes.
    fn on_request_changed(&self, request: AndroidImeRequest);
}

type HostImeBridge = Arc<dyn AndroidImeBridge>;
type ImeEventListener = Arc<dyn Fn(AndroidImeEvent) + Send + Sync>;

static HOST_IME_BRIDGE: RwLock<Option<HostImeBridge>> = RwLock::new(None);
static IME_REQUEST: RwLock<AndroidImeRequest> = RwLock::new(AndroidImeRequest {
    allowed: false,
    cursor_area: None,
});
static IME_EVENT_LISTENER: RwLock<Option<ImeEventListener>> = RwLock::new(None);

/// Registers the process-wide host overlay bridge. Registering `None` clears it.
pub fn register_host_android_ime_bridge(bridge: Option<Arc<dyn AndroidImeBridge>>) {
    let notify = match HOST_IME_BRIDGE.write() {
        Ok(mut slot) => {
            *slot = bridge;
            slot.clone()
        }
        Err(_) => None,
    };
    if let Some(bridge) = notify {
        bridge.on_request_changed(current_request());
    }
}

/// Registers the listener that replays overlay events into the event loop.
/// Pass `None` when the event loop shuts down.
pub fn set_android_ime_event_listener(
    listener: Option<Arc<dyn Fn(AndroidImeEvent) + Send + Sync>>,
) {
    if let Ok(mut slot) = IME_EVENT_LISTENER.write() {
        *slot = listener;
    }
}

/// Returns the runtime's current text-input demand.
#[must_use]
pub fn current_request() -> AndroidImeRequest {
    IME_REQUEST.read().map(|guard| *guard).unwrap_or_default()
}

fn publish_request(request: AndroidImeRequest) {
    let changed = IME_REQUEST.write().is_ok_and(|mut guard| {
        if *guard != request {
            *guard = request;
            true
        } else {
            false
        }
    });
    if !changed {
        return;
    }
    let bridge = HOST_IME_BRIDGE.read().ok().and_then(|guard| guard.clone());
    if let Some(bridge) = bridge {
        bridge.on_request_changed(request);
    }
}

/// Reports that the focused text field wants (or no longer wants) soft-keyboard input.
pub fn report_platform_ime_allowed(allowed: bool) {
    let mut request = current_request();
    if request.allowed == allowed {
        return;
    }
    request.allowed = allowed;
    if !allowed {
        request.cursor_area = None;
    }
    publish_request(request);
}

/// Sanitizes a cursor rectangle, dropping non-finite or non-positive geometry.
fn sanitize_cursor_area(area: (f32, f32, f32, f32)) -> Option<(f32, f32, f32, f32)> {
    let (x, y, width, height) = area;
    let finite = [x, y, width, height].iter().all(|value| value.is_finite());
    (finite && width > 0.0 && height > 0.0).then_some(area)
}

/// Reports the focused text field's cursor rectangle in physical pixels.
pub fn report_platform_ime_cursor_area(x: f32, y: f32, width: f32, height: f32) {
    let mut request = current_request();
    let area = sanitize_cursor_area((x, y, width, height));
    if request.cursor_area == area {
        return;
    }
    request.cursor_area = area;
    publish_request(request);
}

/// Forwards an overlay composition event to the registered event-loop listener.
///
/// Returns `false` when no listener is registered, so a host can decide to
/// retry or drop the event instead of assuming delivery.
pub fn push_android_ime_event(event: AndroidImeEvent) -> bool {
    let listener = IME_EVENT_LISTENER
        .read()
        .ok()
        .and_then(|guard| guard.clone());
    let Some(listener) = listener else {
        return false;
    };
    listener(event);
    true
}

/// Converts a UTF-16 code-unit offset (Kotlin/Java string index) into a UTF-8
/// byte offset clamped to the nearest char boundary of `text`.
///
/// Android `InputConnection` reports composing cursors in UTF-16 code units,
/// while Ame's preedit cursor range uses UTF-8 byte offsets. Out-of-range or
/// mid-surrogate offsets clamp safely instead of panicking.
#[must_use]
pub fn ime_utf16_offset_to_utf8(text: &str, utf16_offset: i32) -> usize {
    if utf16_offset <= 0 {
        return 0;
    }
    let target = usize::try_from(utf16_offset).unwrap_or(usize::MAX);
    let mut utf16_seen = 0usize;
    for (byte_index, ch) in text.char_indices() {
        let next = utf16_seen + ch.len_utf16();
        if target < next {
            return byte_index;
        }
        utf16_seen = next;
    }
    text.len()
}

/// Clamps a UTF-16 `(start, end)` selection pair into a valid UTF-8 byte range.
#[must_use]
pub fn ime_utf16_range_to_utf8(text: &str, start: i32, end: i32) -> Option<(usize, usize)> {
    if start < 0 || end < 0 {
        return None;
    }
    let start = ime_utf16_offset_to_utf8(text, start);
    let end = ime_utf16_offset_to_utf8(text, end);
    Some(if start <= end {
        (start, end)
    } else {
        (end, start)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[derive(Default)]
    struct RecordingBridge {
        requests: Mutex<Vec<AndroidImeRequest>>,
    }

    impl AndroidImeBridge for RecordingBridge {
        fn on_request_changed(&self, request: AndroidImeRequest) {
            self.requests.lock().unwrap().push(request);
        }
    }

    fn reset() {
        register_host_android_ime_bridge(None);
        set_android_ime_event_listener(None);
        if let Ok(mut request) = IME_REQUEST.write() {
            *request = AndroidImeRequest::default();
        }
    }

    #[test]
    fn bridge_mirrors_allowed_and_cursor_request_and_skips_duplicates() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        let bridge = Arc::new(RecordingBridge::default());
        register_host_android_ime_bridge(Some(bridge.clone()));
        assert_eq!(bridge.requests.lock().unwrap().len(), 1);
        assert!(!bridge.requests.lock().unwrap()[0].allowed);

        report_platform_ime_allowed(true);
        report_platform_ime_allowed(true);
        report_platform_ime_cursor_area(10.0, 20.0, 2.0, 30.0);
        report_platform_ime_cursor_area(10.0, 20.0, 2.0, 30.0);
        // Non-finite / non-positive geometry is dropped, not forwarded raw.
        report_platform_ime_cursor_area(f32::NAN, 20.0, 2.0, 30.0);
        report_platform_ime_cursor_area(10.0, 20.0, 0.0, 30.0);

        let requests = bridge.requests.lock().unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests[1].allowed);
        assert_eq!(requests[2].cursor_area, Some((10.0, 20.0, 2.0, 30.0)));
        assert_eq!(requests[3].cursor_area, None);
        drop(requests);

        // Disabling drops the cursor area and reports once.
        report_platform_ime_allowed(false);
        let requests = bridge.requests.lock().unwrap();
        assert_eq!(requests.len(), 5);
        assert!(!requests[4].allowed);
        assert_eq!(requests[4].cursor_area, None);
        drop(requests);
        reset();
    }

    #[test]
    fn bridge_can_reenter_during_registration_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        struct ReentrantBridge {
            calls: std::sync::atomic::AtomicUsize,
            requests: Mutex<Vec<AndroidImeRequest>>,
        }
        impl AndroidImeBridge for ReentrantBridge {
            fn on_request_changed(&self, request: AndroidImeRequest) {
                if self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    report_platform_ime_cursor_area(5.0, 6.0, 7.0, 8.0);
                    let _ = current_request();
                }
                self.requests.lock().unwrap().push(request);
            }
        }
        let bridge = Arc::new(ReentrantBridge {
            calls: std::sync::atomic::AtomicUsize::new(0),
            requests: Mutex::new(Vec::new()),
        });
        register_host_android_ime_bridge(Some(bridge.clone()));
        assert_eq!(bridge.requests.lock().unwrap().len(), 2);
        reset();
    }

    #[test]
    fn overlay_events_convert_to_winit_ime_and_reach_listener() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        set_android_ime_event_listener(Some(Arc::new(move |event| {
            sink.lock().unwrap().push(event);
        })));
        assert!(push_android_ime_event(AndroidImeEvent::Enabled));
        assert!(push_android_ime_event(AndroidImeEvent::Preedit {
            text: "にほん".to_owned(),
            cursor: Some((0, 9)),
        }));
        assert!(push_android_ime_event(AndroidImeEvent::Commit(
            "日本".to_owned()
        )));
        assert!(push_android_ime_event(AndroidImeEvent::Disabled));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[
                AndroidImeEvent::Enabled,
                AndroidImeEvent::Preedit {
                    text: "にほん".to_owned(),
                    cursor: Some((0, 9)),
                },
                AndroidImeEvent::Commit("日本".to_owned()),
                AndroidImeEvent::Disabled,
            ]
        );
        assert!(matches!(
            AndroidImeEvent::Commit("日本".to_owned()).to_winit(),
            Some(winit::event::Ime::Commit(text)) if text == "日本"
        ));
        assert!(matches!(
            AndroidImeEvent::Preedit {
                text: "に".to_owned(),
                cursor: None,
            }
            .to_winit(),
            Some(winit::event::Ime::Preedit(text, None)) if text == "に"
        ));
        assert!(matches!(
            AndroidImeEvent::Enabled.to_winit(),
            Some(winit::event::Ime::Enabled)
        ));
        assert!(matches!(
            AndroidImeEvent::Disabled.to_winit(),
            Some(winit::event::Ime::Disabled)
        ));
        assert!(AndroidImeEvent::Backspace(2).to_winit().is_none());

        set_android_ime_event_listener(None);
        assert!(!push_android_ime_event(AndroidImeEvent::Disabled));
        reset();
    }

    #[test]
    fn utf16_offsets_convert_to_utf8_byte_offsets() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let text = "aにほんb"; // 1 + 3*3 + 1 UTF-8 bytes, 1 + 3 + 1 UTF-16 units
        assert_eq!(ime_utf16_offset_to_utf8(text, 0), 0);
        assert_eq!(ime_utf16_offset_to_utf8(text, 1), 1);
        assert_eq!(ime_utf16_offset_to_utf8(text, 4), 10);
        assert_eq!(ime_utf16_offset_to_utf8(text, 5), 11);
        // Out-of-range clamps to the end instead of panicking.
        assert_eq!(ime_utf16_offset_to_utf8(text, 99), text.len());
        assert_eq!(ime_utf16_offset_to_utf8(text, -3), 0);

        // Astral plane characters are two UTF-16 units and four UTF-8 bytes.
        let emoji = "😀x";
        assert_eq!(ime_utf16_offset_to_utf8(emoji, 2), 4);
        assert_eq!(ime_utf16_offset_to_utf8(emoji, 1), 0);

        assert_eq!(ime_utf16_range_to_utf8(text, 1, 3), Some((1, 7)));
        assert_eq!(ime_utf16_range_to_utf8(text, 3, 1), Some((1, 7)));
        assert_eq!(ime_utf16_range_to_utf8(text, -1, 2), None);
        assert_eq!(ime_utf16_range_to_utf8("", 0, 0), Some((0, 0)));
    }
}
