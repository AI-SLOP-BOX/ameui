//! Document dirty-dot (`document_edited`) and titlebar proxy icon (`represented_url`) (#944).
//!
//! Mirrors macOS `NSWindow.documentEdited` and `NSWindow.representedURL` state
//! so document-centric apps can track unsaved changes and associated file URLs.

use std::sync::RwLock;

/// Window document state for dirty indicator and proxy icon.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentProxyState {
    pub document_edited: bool,
    pub represented_url: Option<String>,
}

static DOCUMENT_PROXY_STATE: RwLock<DocumentProxyState> = RwLock::new(DocumentProxyState {
    document_edited: false,
    represented_url: None,
});

/// Returns the current document dirty/proxy-icon state.
pub fn document_proxy_state() -> DocumentProxyState {
    DOCUMENT_PROXY_STATE
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Returns whether the document is currently marked as edited (unsaved).
pub fn is_document_edited() -> bool {
    document_proxy_state().document_edited
}

/// Updates the document edited (dirty dot) state.
pub fn set_document_edited(edited: bool) {
    if let Ok(mut guard) = DOCUMENT_PROXY_STATE.write() {
        guard.document_edited = edited;
    }
}

/// Updates the represented URL / proxy icon path (empty/whitespace normalizes to `None`).
pub fn set_represented_url(url: Option<&str>) {
    let normalized = url
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_owned);
    if let Ok(mut guard) = DOCUMENT_PROXY_STATE.write() {
        guard.represented_url = normalized;
    }
}

/// Clears both edited state and represented URL back to defaults.
pub fn clear_document_proxy_state() {
    if let Ok(mut guard) = DOCUMENT_PROXY_STATE.write() {
        *guard = DocumentProxyState::default();
    }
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
}
