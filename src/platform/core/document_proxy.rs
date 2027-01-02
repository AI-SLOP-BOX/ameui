//! Document dirty-dot (`document_edited`) and titlebar proxy icon (`represented_url`) (#944).
//!
//! Mirrors macOS `NSWindow.documentEdited` and `NSWindow.representedURL` state
//! so document-centric apps can track unsaved changes and associated file URLs.

use std::{
    collections::HashMap,
    sync::{OnceLock, RwLock},
};

/// Window document state for dirty indicator and proxy icon.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentProxyState {
    pub document_edited: bool,
    pub represented_url: Option<String>,
}

impl DocumentProxyState {
    /// Returns `true` when neither dirty state nor a represented URL is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.document_edited && self.represented_url.is_none()
    }
}

static DOCUMENT_PROXY_STATE: RwLock<DocumentProxyState> = RwLock::new(DocumentProxyState {
    document_edited: false,
    represented_url: None,
});

fn window_states() -> &'static RwLock<HashMap<String, DocumentProxyState>> {
    static STATES: OnceLock<RwLock<HashMap<String, DocumentProxyState>>> = OnceLock::new();
    STATES.get_or_init(|| RwLock::new(HashMap::new()))
}

fn normalize_url(url: Option<&str>) -> Option<String> {
    url.map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_owned)
}

/// Returns the current primary-window document dirty/proxy-icon state.
pub fn document_proxy_state() -> DocumentProxyState {
    DOCUMENT_PROXY_STATE
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Returns whether the primary document is currently marked as edited (unsaved).
pub fn is_document_edited() -> bool {
    document_proxy_state().document_edited
}

/// Updates the primary document edited (dirty dot) state.
pub fn set_document_edited(edited: bool) {
    if let Ok(mut guard) = DOCUMENT_PROXY_STATE.write() {
        guard.document_edited = edited;
    }
}

/// Updates the primary represented URL / proxy icon path (empty/whitespace normalizes to `None`).
pub fn set_represented_url(url: Option<&str>) {
    let normalized = normalize_url(url);
    if let Ok(mut guard) = DOCUMENT_PROXY_STATE.write() {
        guard.represented_url = normalized;
    }
}

/// Clears primary-window edited state and represented URL back to defaults.
pub fn clear_document_proxy_state() {
    if let Ok(mut guard) = DOCUMENT_PROXY_STATE.write() {
        *guard = DocumentProxyState::default();
    }
}

/// Returns the document dirty/proxy-icon state for a named window (#944).
#[must_use]
pub fn window_document_proxy_state(key: &str) -> DocumentProxyState {
    window_states()
        .read()
        .ok()
        .and_then(|map| map.get(key).cloned())
        .unwrap_or_default()
}

/// Updates the edited (dirty dot) state for a named window (#944).
/// Blank keys are ignored and clean empty entries are pruned.
pub fn set_window_document_edited(key: &str, edited: bool) {
    if key.trim().is_empty() {
        return;
    }
    if let Ok(mut map) = window_states().write() {
        let entry = map.entry(key.to_owned()).or_default();
        entry.document_edited = edited;
        if entry.is_empty() {
            map.remove(key);
        }
    }
}

/// Updates the represented URL for a named window (#944).
/// Blank keys are ignored, blank URLs normalize to `None`, and clean empty entries are pruned.
pub fn set_window_represented_url(key: &str, url: Option<&str>) {
    if key.trim().is_empty() {
        return;
    }
    let normalized = normalize_url(url);
    if let Ok(mut map) = window_states().write() {
        let entry = map.entry(key.to_owned()).or_default();
        entry.represented_url = normalized;
        if entry.is_empty() {
            map.remove(key);
        }
    }
}

/// Removes tracked document proxy state for a named window (#944).
pub fn clear_window_document_proxy_state(key: &str) {
    if let Ok(mut map) = window_states().write() {
        map.remove(key);
    }
}

/// Returns `true` if either the primary window or any tracked named window has
/// unsaved changes (`document_edited == true`) (#944).
#[must_use]
pub fn any_document_edited() -> bool {
    if is_document_edited() {
        return true;
    }
    window_states()
        .read()
        .map(|map| map.values().any(|state| state.document_edited))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn tracks_document_edited_and_represented_url() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_document_proxy_state();
        assert!(!is_document_edited());
        assert_eq!(document_proxy_state().represented_url, None);

        set_document_edited(true);
        set_represented_url(Some("  file:///tmp/report.ame  "));
        let state = document_proxy_state();
        assert!(state.document_edited);
        assert_eq!(
            state.represented_url.as_deref(),
            Some("file:///tmp/report.ame")
        );

        set_represented_url(Some("   "));
        assert_eq!(document_proxy_state().represented_url, None);
        clear_document_proxy_state();
    }

    #[test]
    fn tracks_per_window_document_state_and_prunes_clean_entries() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_document_proxy_state();
        clear_window_document_proxy_state("doc-a");
        clear_window_document_proxy_state("doc-b");
        assert!(!any_document_edited());

        set_window_document_edited(" ", true);
        assert!(!any_document_edited());

        set_window_document_edited("doc-a", true);
        set_window_represented_url("doc-a", Some("  file:///a.ame  "));
        set_window_represented_url("doc-b", Some("file:///b.ame"));

        assert!(any_document_edited());
        assert!(window_document_proxy_state("doc-a").document_edited);
        assert!(!window_document_proxy_state("doc-b").document_edited);
        assert_eq!(
            window_document_proxy_state("doc-a")
                .represented_url
                .as_deref(),
            Some("file:///a.ame")
        );

        set_window_document_edited("doc-a", false);
        assert!(!any_document_edited());
        set_window_represented_url("doc-a", Some("   "));
        assert!(window_document_proxy_state("doc-a").is_empty());

        clear_window_document_proxy_state("doc-b");
    }
}
