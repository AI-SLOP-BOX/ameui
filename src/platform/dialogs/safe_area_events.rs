use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::view::EdgeInsets;

pub type SafeAreaChangeListener = Arc<dyn Fn(Option<u64>, EdgeInsets) + Send + Sync>;
pub type ViewportInsetWakeListener = Arc<dyn Fn() + Send + Sync>;

static WINDOW_SAFE_AREA_OVERRIDES: RwLock<Option<HashMap<u64, EdgeInsets>>> = RwLock::new(None);
static SAFE_AREA_CHANGE_LISTENER: RwLock<Option<SafeAreaChangeListener>> = RwLock::new(None);
static VIEWPORT_INSET_WAKE_LISTENER: RwLock<Option<ViewportInsetWakeListener>> = RwLock::new(None);

/// Registers an internal wake listener invoked whenever safe-area or keyboard
/// insets change, so the hosting event loop can invalidate layout once.
pub fn set_viewport_inset_wake_listener(listener: Option<ViewportInsetWakeListener>) {
    if let Ok(mut guard) = VIEWPORT_INSET_WAKE_LISTENER.write() {
        *guard = listener;
    }
}

pub(crate) fn notify_viewport_insets_changed() {
    let listener = VIEWPORT_INSET_WAKE_LISTENER
        .read()
        .ok()
        .and_then(|guard| guard.clone());
    if let Some(listener) = listener {
        listener();
    }
}

/// Registers a listener invoked when global or per-window safe-area insets
/// change to a distinct value, so idle windows can invalidate layout once.
pub fn set_safe_area_change_listener(listener: Option<SafeAreaChangeListener>) {
    if let Ok(mut guard) = SAFE_AREA_CHANGE_LISTENER.write() {
        *guard = listener;
    }
}

pub(crate) fn notify_safe_area_changed(window_id: Option<u64>, insets: EdgeInsets) {
    let listener = SAFE_AREA_CHANGE_LISTENER
        .read()
        .ok()
        .and_then(|guard| guard.clone());
    if let Some(listener) = listener {
        listener(window_id, insets);
    }
}

/// Sets safe-area insets for a specific window in logical pixels.
/// Returns `true` and notifies the registered listener only when the value
/// meaningfully changed from the previous entry for that window.
pub fn set_window_safe_area_insets(window_id: u64, insets: EdgeInsets) -> bool {
    let changed = if let Ok(mut guard) = WINDOW_SAFE_AREA_OVERRIDES.write() {
        let map = guard.get_or_insert_with(HashMap::new);
        let prev = map.insert(window_id, insets);
        prev != Some(insets)
    } else {
        false
    };
    if changed {
        notify_safe_area_changed(Some(window_id), insets);
        notify_viewport_insets_changed();
    }
    changed
}

/// Clears any per-window safe-area inset override when a window is disposed.
/// Returns `true` if an entry existed and was removed.
pub fn clear_window_safe_area_insets(window_id: u64) -> bool {
    let removed = if let Ok(mut guard) = WINDOW_SAFE_AREA_OVERRIDES.write() {
        guard
            .as_mut()
            .and_then(|map| map.remove(&window_id))
            .is_some()
    } else {
        false
    };
    if removed {
        notify_safe_area_changed(Some(window_id), super::safe_area_insets());
        notify_viewport_insets_changed();
    }
    removed
}

/// Returns the safe-area insets for `window_id`, preferring its per-window
/// override when present and falling back to the global/OS safe-area insets.
pub fn safe_area_insets_for_window(window_id: u64) -> EdgeInsets {
    if let Ok(guard) = WINDOW_SAFE_AREA_OVERRIDES.read()
        && let Some(insets) = guard.as_ref().and_then(|map| map.get(&window_id)).copied()
    {
        return insets;
    }
    super::safe_area_insets()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn per_window_safe_area_notifies_once_and_isolates_windows() {
        let events: Arc<Mutex<Vec<(Option<u64>, EdgeInsets)>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        set_safe_area_change_listener(Some(Arc::new(move |id, insets| {
            sink.lock().unwrap().push((id, insets));
        })));

        let id_a = 9_133_001;
        let id_b = 9_133_002;
        let insets_a = EdgeInsets {
            top: 44,
            right: 0,
            bottom: 34,
            left: 0,
        };
        let insets_b = EdgeInsets {
            top: 0,
            right: 44,
            bottom: 21,
            left: 44,
        };

        assert!(set_window_safe_area_insets(id_a, insets_a));
        // Repeating identical insets must not fire another notification.
        assert!(!set_window_safe_area_insets(id_a, insets_a));
        assert!(set_window_safe_area_insets(id_b, insets_b));

        assert_eq!(safe_area_insets_for_window(id_a), insets_a);
        assert_eq!(safe_area_insets_for_window(id_b), insets_b);

        // Disposing window A must clear only A and preserve B.
        assert!(clear_window_safe_area_insets(id_a));
        assert!(!clear_window_safe_area_insets(id_a));
        assert_eq!(safe_area_insets_for_window(id_b), insets_b);

        let recorded = events.lock().unwrap().clone();
        assert_eq!(
            recorded.iter().filter(|(id, _)| *id == Some(id_a)).count(),
            2
        );
        assert_eq!(
            recorded.iter().filter(|(id, _)| *id == Some(id_b)).count(),
            1
        );

        let _ = clear_window_safe_area_insets(id_b);
        set_safe_area_change_listener(None);
    }
}
