//! Browser API parity and ARIA accessibility mirror for the Web host (#2662).
//!
//! Pure, host-testable policies for the browser APIs used by [`WebHost`]
//! (`localStorage` / IndexedDB preferences, async clipboard helpers,
//! `matchMedia` preferences, History API / deep-link sync, File System Access
//! and Blob download fallbacks, Web Notifications) plus a hidden-DOM ARIA tree
//! mirror synchronized with canvas rendering. The wasm bindings in
//! `web/wasm_runner/mod.rs` calls into these helpers; every helper degrades cleanly to
//! an explicit fallback when the browser API is unavailable.

use crate::platform::{
    PreferencesBackend, PreferencesError, PreferencesValue, validate_preferences_key,
    validate_preferences_value,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum logical or physical viewport extent accepted by the web host.
pub const MAX_WEB_VIEWPORT_DIMENSION: u32 = 16_384;

/// Clamps a requested viewport extent into the supported `1..=16_384` range.
#[must_use]
pub fn clamp_viewport_dimension(dimension: u32) -> u32 {
    dimension.clamp(1, MAX_WEB_VIEWPORT_DIMENSION)
}

/// Presence flags for browser APIs probed at host startup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WebCapabilities {
    pub local_storage: bool,
    pub indexed_db: bool,
    pub clipboard: bool,
    pub match_media: bool,
    pub history: bool,
    pub file_system_access: bool,
    pub notifications: bool,
}

impl WebCapabilities {
    /// Returns all capabilities enabled (used when probing succeeds).
    #[must_use]
    pub const fn all() -> Self {
        Self {
            local_storage: true,
            indexed_db: true,
            clipboard: true,
            match_media: true,
            history: true,
            file_system_access: true,
            notifications: true,
        }
    }

    /// Describes which APIs a fallback path covers.
    #[must_use]
    pub fn fallback_summary(self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if !self.local_storage {
            missing.push("localStorage: memory preferences fallback");
        }
        if !self.indexed_db {
            missing.push("IndexedDB: localStorage/memory fallback");
        }
        if !self.clipboard {
            missing.push("clipboard: synchronous selection fallback");
        }
        if !self.match_media {
            missing.push("matchMedia: light/default motion fallback");
        }
        if !self.history {
            missing.push("history: in-memory route fallback");
        }
        if !self.file_system_access {
            missing.push("File System Access: <input type=file>/Blob download fallback");
        }
        if !self.notifications {
            missing.push("Notifications: in-app banner fallback");
        }
        if missing.is_empty() {
            missing.push("all browser APIs available");
        }
        missing
    }
}

/// Key-value storage used by the web preferences backend.
pub trait WebKeyValueStore: Send + Sync {
    fn get_item(&self, key: &str) -> Result<Option<String>, PreferencesError>;
    fn set_item(&self, key: &str, value: &str) -> Result<(), PreferencesError>;
    fn remove_item(&self, key: &str) -> Result<(), PreferencesError>;
    fn keys(&self) -> Result<Vec<String>, PreferencesError>;
    fn clear(&self) -> Result<(), PreferencesError>;
}

/// In-memory store used when `localStorage` is unavailable.
#[derive(Debug, Default)]
pub struct MemoryWebStore {
    entries: std::sync::Mutex<BTreeMap<String, String>>,
}

impl MemoryWebStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl WebKeyValueStore for MemoryWebStore {
    fn get_item(&self, key: &str) -> Result<Option<String>, PreferencesError> {
        Ok(self
            .entries
            .lock()
            .map_err(|_| PreferencesError::Io("web store lock poisoned".into()))?
            .get(key)
            .cloned())
    }

    fn set_item(&self, key: &str, value: &str) -> Result<(), PreferencesError> {
        self.entries
            .lock()
            .map_err(|_| PreferencesError::Io("web store lock poisoned".into()))?
            .insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn remove_item(&self, key: &str) -> Result<(), PreferencesError> {
        self.entries
            .lock()
            .map_err(|_| PreferencesError::Io("web store lock poisoned".into()))?
            .remove(key);
        Ok(())
    }

    fn keys(&self) -> Result<Vec<String>, PreferencesError> {
        Ok(self
            .entries
            .lock()
            .map_err(|_| PreferencesError::Io("web store lock poisoned".into()))?
            .keys()
            .cloned()
            .collect())
    }

    fn clear(&self) -> Result<(), PreferencesError> {
        self.entries
            .lock()
            .map_err(|_| PreferencesError::Io("web store lock poisoned".into()))?
            .clear();
        Ok(())
    }
}

fn encode_web_preference(value: &PreferencesValue) -> String {
    serde_json::to_string(&preference_to_json(value)).unwrap_or_default()
}

fn preference_to_json(value: &PreferencesValue) -> serde_json::Value {
    match value {
        PreferencesValue::Bool(v) => serde_json::json!({ "t": "b", "v": v }),
        PreferencesValue::I64(v) => serde_json::json!({ "t": "i", "v": v }),
        PreferencesValue::F64(v) => serde_json::json!({ "t": "f", "v": v }),
        PreferencesValue::String(v) => serde_json::json!({ "t": "s", "v": v }),
        PreferencesValue::StringList(v) => serde_json::json!({ "t": "l", "v": v }),
    }
}

fn preference_from_json(text: &str) -> Option<PreferencesValue> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let tag = value.get("t")?.as_str()?;
    let payload = value.get("v")?;
    match tag {
        "b" => payload.as_bool().map(PreferencesValue::Bool),
        "i" => payload.as_i64().map(PreferencesValue::I64),
        "f" => payload.as_f64().map(PreferencesValue::F64),
        "s" => payload
            .as_str()
            .map(|v| PreferencesValue::String(v.to_string())),
        "l" => payload.as_array().map(|items| {
            PreferencesValue::StringList(
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect(),
            )
        }),
        _ => None,
    }
}

/// `PreferencesBackend` backed by `localStorage` (or memory when unavailable).
pub struct WebPreferencesBackend<S: WebKeyValueStore> {
    store: S,
}

impl<S: WebKeyValueStore> WebPreferencesBackend<S> {
    pub fn new(store: S) -> Self {
        Self { store }
    }
}

impl<S: WebKeyValueStore> PreferencesBackend for WebPreferencesBackend<S> {
    fn get(&self, key: &str) -> Result<Option<PreferencesValue>, PreferencesError> {
        validate_preferences_key(key)?;
        match self.store.get_item(key)? {
            None => Ok(None),
            Some(text) => preference_from_json(&text)
                .map(Some)
                .ok_or_else(|| PreferencesError::Corrupt("invalid web preference JSON".into())),
        }
    }

    fn set(&self, key: &str, value: PreferencesValue) -> Result<(), PreferencesError> {
        validate_preferences_key(key)?;
        validate_preferences_value(&value)?;
        self.store.set_item(key, &encode_web_preference(&value))
    }

    fn remove(&self, key: &str) -> Result<bool, PreferencesError> {
        validate_preferences_key(key)?;
        let existed = self.store.get_item(key)?.is_some();
        if existed {
            self.store.remove_item(key)?;
        }
        Ok(existed)
    }

    fn keys(&self) -> Result<Vec<String>, PreferencesError> {
        let mut keys = self.store.keys()?;
        keys.sort();
        Ok(keys)
    }

    fn clear(&self) -> Result<(), PreferencesError> {
        self.store.clear()
    }
}

/// `matchMedia` preference snapshot (dark mode, reduced motion, contrast).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaPreferences {
    pub dark_mode: bool,
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub forced_colors: bool,
}

/// CSS media queries mapped by the Web host.
pub const MEDIA_QUERY_PREFERS_DARK: &str = "(prefers-color-scheme: dark)";
pub const MEDIA_QUERY_REDUCED_MOTION: &str = "(prefers-reduced-motion: reduce)";
pub const MEDIA_QUERY_PREFERS_CONTRAST: &str = "(prefers-contrast: more)";
pub const MEDIA_QUERY_FORCED_COLORS: &str = "(forced-colors: active)";

impl MediaPreferences {
    /// All media queries the host should subscribe to.
    #[must_use]
    pub const fn queries() -> [&'static str; 4] {
        [
            MEDIA_QUERY_PREFERS_DARK,
            MEDIA_QUERY_REDUCED_MOTION,
            MEDIA_QUERY_PREFERS_CONTRAST,
            MEDIA_QUERY_FORCED_COLORS,
        ]
    }

    /// Parses a `matchMedia(query).matches` notification into the snapshot.
    pub fn apply(&mut self, query: &str, matches: bool) -> bool {
        match query.trim() {
            MEDIA_QUERY_PREFERS_DARK => {
                if self.dark_mode == matches {
                    return false;
                }
                self.dark_mode = matches;
                true
            }
            MEDIA_QUERY_REDUCED_MOTION => {
                if self.reduced_motion == matches {
                    return false;
                }
                self.reduced_motion = matches;
                true
            }
            MEDIA_QUERY_PREFERS_CONTRAST => {
                if self.high_contrast == matches {
                    return false;
                }
                self.high_contrast = matches;
                true
            }
            MEDIA_QUERY_FORCED_COLORS => {
                if self.forced_colors == matches {
                    return false;
                }
                self.forced_colors = matches;
                true
            }
            _ => false,
        }
    }
}

/// Route state synchronized between the canvas host and the History API.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebHistoryState {
    pub path: String,
    pub hash: String,
    pub depth: usize,
}

impl WebHistoryState {
    /// Derives the initial route from the browser URL.
    #[must_use]
    pub fn from_url(url: &str) -> Self {
        let without_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
        let path_start = without_scheme
            .find(|c| matches!(c, '/' | '?' | '#'))
            .map_or(without_scheme.len(), |idx| idx);
        let path_and_fragment = &without_scheme[path_start..];
        let (path, hash) = path_and_fragment
            .split_once('#')
            .map_or((path_and_fragment, ""), |(p, h)| (p, h));
        let path = path.split_once('?').map_or(path, |(p, _)| p);
        Self {
            path: if path.is_empty() {
                "/".into()
            } else {
                path.to_string()
            },
            hash: hash.to_string(),
            depth: 0,
        }
    }

    /// Applies a hash-only navigation (fallback when History API is missing).
    pub fn apply_hash_change(&mut self, hash: &str) -> bool {
        let normalized = hash.trim_start_matches('#').to_string();
        if self.hash == normalized {
            return false;
        }
        self.hash = normalized;
        true
    }

    /// Pushes a new route, returning false when it is already current.
    pub fn push(&mut self, path: &str) -> bool {
        let path = path.split_once('#').map_or(path, |(p, _)| p);
        let path = path.split_once('?').map_or(path, |(p, _)| p);
        let path = if path.is_empty() { "/" } else { path };
        if self.path == path && self.hash.is_empty() {
            return false;
        }
        self.path = path.to_string();
        self.hash.clear();
        self.depth += 1;
        true
    }

    /// Returns whether a browser back navigation can restore a prior route.
    #[must_use]
    pub const fn can_go_back(&self) -> bool {
        self.depth > 0
    }
}

/// Web Notifications permission model with in-app banner fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum WebNotificationPermission {
    #[default]
    Unsupported,
    Default,
    Granted,
    Denied,
}

impl WebNotificationPermission {
    /// Returns whether notifications can be shown natively.
    #[must_use]
    pub const fn can_notify(self) -> bool {
        matches!(self, Self::Granted)
    }

    /// Returns the fallback UI channel when native notifications are absent.
    #[must_use]
    pub const fn fallback_channel(self) -> &'static str {
        if self.can_notify() {
            "web-notification"
        } else {
            "in-app-banner"
        }
    }
}

/// An ARIA node mirrored from the canvas accessibility tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AriaNode {
    pub id: String,
    pub role: String,
    pub label: String,
    pub value: Option<String>,
    pub disabled: bool,
    pub focused: bool,
    pub bounds: (i32, i32, i32, i32),
}

/// Hidden-DOM ARIA tree synchronized with canvas rendering.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AriaMirror {
    nodes: Vec<AriaNode>,
}

impl AriaMirror {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the mirrored node set (called after each canvas frame).
    pub fn sync(&mut self, nodes: Vec<AriaNode>) {
        self.nodes = nodes;
    }

    #[must_use]
    pub fn nodes(&self) -> &[AriaNode] {
        &self.nodes
    }

    /// Returns the id of the currently focused node, if any.
    #[must_use]
    pub fn focused_id(&self) -> Option<&str> {
        self.nodes
            .iter()
            .find(|node| node.focused)
            .map(|node| node.id.as_str())
    }

    /// Moves focus to the next (or previous) enabled node in DOM order.
    pub fn move_focus(&mut self, forward: bool) -> Option<&str> {
        if self.nodes.is_empty() {
            return None;
        }
        let count = self.nodes.len();
        let start = self
            .nodes
            .iter()
            .position(|node| node.focused)
            .map_or(if forward { count - 1 } else { 0 }, |idx| idx);
        for step in 1..=count {
            let idx = if forward {
                (start + step) % count
            } else {
                (start + count - step % count) % count
            };
            if !self.nodes[idx].disabled {
                for node in &mut self.nodes {
                    node.focused = false;
                }
                self.nodes[idx].focused = true;
                return Some(self.nodes[idx].id.as_str());
            }
        }
        None
    }

    /// Renders the hidden DOM mirror markup with ARIA attributes.
    #[must_use]
    pub fn to_hidden_dom_html(&self) -> String {
        let mut out = String::from(
            "<div id=\"ameui-aria-mirror\" aria-hidden=\"false\" style=\"position:absolute;left:-9999px;top:auto;width:1px;height:1px;overflow:hidden;\">",
        );
        for node in &self.nodes {
            let (x, y, w, h) = node.bounds;
            let mut attrs = format!(
                "id=\"{}\" role=\"{}\" aria-label=\"{}\" style=\"position:absolute;left:{x}px;top:{y}px;width:{w}px;height:{h}px;\"",
                escape_html(&node.id),
                escape_html(&node.role),
                escape_html(&node.label)
            );
            if let Some(value) = &node.value {
                attrs.push_str(&format!(" aria-valuetext=\"{}\"", escape_html(value)));
            }
            if node.disabled {
                attrs.push_str(" aria-disabled=\"true\"");
            }
            if node.focused {
                attrs.push_str(" tabindex=\"0\" aria-current=\"true\"");
            } else {
                attrs.push_str(" tabindex=\"-1\"");
            }
            out.push_str(&format!("<div {attrs}></div>"));
        }
        out.push_str("</div>");
        out
    }

    /// Serializes the mirrored nodes for the wasm host, which builds DOM
    /// nodes with `createElement`/`setAttribute` rather than parsing HTML.
    #[must_use]
    pub fn to_hidden_dom_json(&self) -> String {
        serde_json::to_string(&self.nodes).unwrap_or_else(|_| "[]".into())
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Blob-download fallback decision when File System Access is unavailable.
#[must_use]
pub fn download_fallback_mode(file_system_access: bool) -> &'static str {
    if file_system_access {
        "save-file-picker"
    } else {
        "blob-anchor-download"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_report_fallbacks() {
        let caps = WebCapabilities::default();
        let summary = caps.fallback_summary();
        assert!(summary.iter().any(|item| item.contains("localStorage")));
        assert!(summary.iter().any(|item| item.contains("Notifications")));
        assert_eq!(
            WebCapabilities::all().fallback_summary(),
            vec!["all browser APIs available"]
        );
        assert_eq!(download_fallback_mode(true), "save-file-picker");
        assert_eq!(download_fallback_mode(false), "blob-anchor-download");
    }

    #[test]
    fn web_preferences_roundtrip_all_value_types() {
        let backend = WebPreferencesBackend::new(MemoryWebStore::new());
        backend.set("bool", PreferencesValue::Bool(true)).unwrap();
        backend.set("int", PreferencesValue::I64(-3)).unwrap();
        backend.set("float", PreferencesValue::F64(0.5)).unwrap();
        backend
            .set("text", PreferencesValue::String("東京".into()))
            .unwrap();
        backend
            .set(
                "list",
                PreferencesValue::StringList(vec!["a".into(), "b".into()]),
            )
            .unwrap();

        assert_eq!(
            backend.get("bool").unwrap(),
            Some(PreferencesValue::Bool(true))
        );
        assert_eq!(backend.get("int").unwrap(), Some(PreferencesValue::I64(-3)));
        assert_eq!(
            backend.get("float").unwrap(),
            Some(PreferencesValue::F64(0.5))
        );
        assert_eq!(
            backend.get("text").unwrap(),
            Some(PreferencesValue::String("東京".into()))
        );
        assert_eq!(
            backend.get("list").unwrap(),
            Some(PreferencesValue::StringList(vec!["a".into(), "b".into()]))
        );
        assert_eq!(
            backend.keys().unwrap(),
            vec!["bool", "float", "int", "list", "text"]
        );
        assert!(backend.remove("int").unwrap());
        assert!(!backend.remove("int").unwrap());
        backend.clear().unwrap();
        assert!(backend.keys().unwrap().is_empty());
        assert!(backend.get("bad\u{7}key").is_err());
    }

    #[test]
    fn web_preferences_rejects_non_finite_floats() {
        let backend = WebPreferencesBackend::new(MemoryWebStore::new());
        backend.set("ok", PreferencesValue::F64(1.5)).unwrap();
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(matches!(
                backend.set("bad", PreferencesValue::F64(bad)),
                Err(PreferencesError::InvalidValue(_))
            ));
        }
        assert_eq!(backend.get("ok").unwrap(), Some(PreferencesValue::F64(1.5)));
        assert_eq!(backend.get("bad").unwrap(), None);
    }

    #[test]
    fn media_preferences_track_match_media_queries() {
        let mut prefs = MediaPreferences::default();
        assert_eq!(MediaPreferences::queries().len(), 4);
        assert!(prefs.apply(MEDIA_QUERY_PREFERS_DARK, true));
        assert!(!prefs.apply(MEDIA_QUERY_PREFERS_DARK, true));
        assert!(prefs.apply(MEDIA_QUERY_REDUCED_MOTION, true));
        assert!(prefs.apply(MEDIA_QUERY_PREFERS_CONTRAST, true));
        assert!(prefs.apply(MEDIA_QUERY_FORCED_COLORS, true));
        assert!(
            prefs.dark_mode && prefs.reduced_motion && prefs.high_contrast && prefs.forced_colors
        );
        assert!(!prefs.apply("(min-width: 100px)", true));
    }

    #[test]
    fn history_state_syncs_url_hash_and_push() {
        let mut state = WebHistoryState::from_url("https://app.example.com/window#tab=2");
        assert_eq!(state.path, "/window");
        assert_eq!(state.hash, "tab=2");
        assert!(!state.can_go_back());
        assert!(state.apply_hash_change("#tab=3"));
        assert_eq!(state.hash, "tab=3");
        assert!(!state.apply_hash_change("#tab=3"));
        assert!(state.push("/settings"));
        assert_eq!(state.path, "/settings");
        assert!(state.hash.is_empty());
        assert!(state.can_go_back());
        assert!(!state.push("/settings"));
        assert_eq!(
            WebHistoryState::from_url("https://app.example.com"),
            WebHistoryState {
                path: "/".into(),
                hash: String::new(),
                depth: 0
            }
        );
    }

    #[test]
    fn history_state_from_url_keeps_fragment_for_empty_paths() {
        let state = WebHistoryState::from_url("https://app.example.com#tab=2");
        assert_eq!(state.path, "/");
        assert_eq!(state.hash, "tab=2");

        let state = WebHistoryState::from_url("https://app.example.com?q=1#tab=3");
        assert_eq!(state.path, "/");
        assert_eq!(state.hash, "tab=3");

        let state = WebHistoryState::from_url("https://app.example.com/window?q=1#tab=4");
        assert_eq!(state.path, "/window");
        assert_eq!(state.hash, "tab=4");
    }

    #[test]
    fn viewport_dimension_clamps_to_supported_range() {
        assert_eq!(clamp_viewport_dimension(0), 1);
        assert_eq!(clamp_viewport_dimension(480), 480);
        assert_eq!(
            clamp_viewport_dimension(u32::MAX),
            MAX_WEB_VIEWPORT_DIMENSION
        );
    }

    #[test]
    fn history_state_push_normalizes_query_only_and_hash_routes() {
        let mut state = WebHistoryState::default();
        assert!(state.push("?q=1"));
        assert_eq!(state.path, "/");
        assert!(state.hash.is_empty());
        assert_eq!(state.depth, 1);

        let mut state = WebHistoryState::from_url("https://app.example.com/window");
        assert!(!state.push("/window?q=1"));
        assert!(!state.push("/window#frag"));
        assert_eq!(state.path, "/window");

        let mut state = WebHistoryState::default();
        assert!(state.push("#tab=2"));
        assert_eq!(state.path, "/");
    }

    #[test]
    fn notification_permission_chooses_fallback_channel() {
        assert_eq!(
            WebNotificationPermission::Unsupported.fallback_channel(),
            "in-app-banner"
        );
        assert_eq!(
            WebNotificationPermission::Default.fallback_channel(),
            "in-app-banner"
        );
        assert_eq!(
            WebNotificationPermission::Denied.fallback_channel(),
            "in-app-banner"
        );
        assert_eq!(
            WebNotificationPermission::Granted.fallback_channel(),
            "web-notification"
        );
        assert!(WebNotificationPermission::Granted.can_notify());
    }

    #[test]
    fn aria_mirror_syncs_focus_and_renders_hidden_dom() {
        let mut mirror = AriaMirror::new();
        mirror.sync(vec![
            AriaNode {
                id: "n1".into(),
                role: "button".into(),
                label: "Save <file>".into(),
                value: None,
                disabled: false,
                focused: false,
                bounds: (10, 20, 80, 30),
            },
            AriaNode {
                id: "n2".into(),
                role: "slider".into(),
                label: "Volume".into(),
                value: Some("50".into()),
                disabled: true,
                focused: false,
                bounds: (10, 60, 120, 20),
            },
            AriaNode {
                id: "n3".into(),
                role: "textbox".into(),
                label: "Name".into(),
                value: Some("Ame".into()),
                disabled: false,
                focused: true,
                bounds: (10, 90, 120, 24),
            },
        ]);
        assert_eq!(mirror.focused_id(), Some("n3"));
        assert_eq!(mirror.move_focus(true), Some("n1"));
        assert_eq!(mirror.move_focus(true), Some("n3"));
        assert_eq!(mirror.move_focus(false), Some("n1"));
        let html = mirror.to_hidden_dom_html();
        assert!(html.contains("id=\"ameui-aria-mirror\""));
        assert!(html.contains("role=\"button\""));
        assert!(html.contains("aria-label=\"Save &lt;file&gt;\""));
        assert!(html.contains("aria-valuetext=\"50\""));
        assert!(html.contains("aria-disabled=\"true\""));
        assert!(html.contains("left:10px;top:20px;width:80px;height:30px"));
        assert!(html.contains("aria-current=\"true\""));
    }

    #[test]
    fn aria_mirror_json_roundtrips_nodes_for_safe_dom_building() {
        let mut mirror = AriaMirror::new();
        mirror.sync(vec![AriaNode {
            id: "n1".into(),
            role: "button".into(),
            label: "<img src=x onerror=alert(1)>".into(),
            value: Some("\"quoted\"".into()),
            disabled: true,
            focused: true,
            bounds: (1, 2, 3, 4),
        }]);
        let json = mirror.to_hidden_dom_json();
        let nodes: Vec<AriaNode> = serde_json::from_str(&json).expect("json parses");
        assert_eq!(nodes, mirror.nodes());
    }
}
