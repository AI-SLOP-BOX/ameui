//! macOS native window tabbing policy (`NSWindow.tabbingIdentifier`) (#951).
//!
//! Stores normalized tabbing identifiers and preferred tabbing mode for
//! secondary windows. On non-macOS targets, [`native_window_tabbing_supported`]
//! returns `false` so backends treat tabbing options as no-ops.

use std::collections::BTreeMap;

/// Desired native tabbing behavior for a macOS window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowTabbingMode {
    /// Follow the user's system setting in macOS System Settings.
    #[default]
    Automatic,
    /// Prefer opening matching windows as tabs.
    Preferred,
    /// Always open as a separate window instead of a tab.
    Disallowed,
}

impl WindowTabbingMode {
    /// Returns the corresponding AppKit `NSWindowTabbingMode` constant name.
    #[must_use]
    pub const fn macos_mode_name(self) -> &'static str {
        match self {
            Self::Automatic => "NSWindowTabbingModeAutomatic",
            Self::Preferred => "NSWindowTabbingModePreferred",
            Self::Disallowed => "NSWindowTabbingModeDisallowed",
        }
    }
}

/// Native tabbing descriptor for a window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WindowTabbingConfig {
    /// Shared identifier grouping windows into the same native tab bar.
    pub tabbing_identifier: Option<String>,
    /// Tabbing preference for this window.
    pub mode: WindowTabbingMode,
}

impl WindowTabbingConfig {
    /// Build a tabbing config, trimming whitespace and converting empty IDs to `None`.
    pub fn new(tabbing_identifier: Option<&str>, mode: WindowTabbingMode) -> Self {
        let normalized = tabbing_identifier
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        Self {
            tabbing_identifier: normalized,
            mode,
        }
    }

    /// Returns `true` when two windows share the same non-empty tabbing identifier
    /// and neither disallows tabbing.
    pub fn can_merge_with(&self, other: &Self) -> bool {
        if self.mode == WindowTabbingMode::Disallowed || other.mode == WindowTabbingMode::Disallowed
        {
            return false;
        }
        matches!(
            (&self.tabbing_identifier, &other.tabbing_identifier),
            (Some(a), Some(b)) if !a.trim().is_empty() && a == b
        )
    }

    /// Returns `true` if this window has a non-empty identifier and allows tabbing.
    #[must_use]
    pub fn is_mergeable(&self) -> bool {
        self.mode != WindowTabbingMode::Disallowed
            && self
                .tabbing_identifier
                .as_deref()
                .is_some_and(|id| !id.trim().is_empty())
    }
}

/// Per-window registry tracking native tabbing configs and `merge_all_windows` groups.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowTabbingRegistry {
    configs: BTreeMap<String, WindowTabbingConfig>,
}

impl WindowTabbingRegistry {
    /// Creates an empty tabbing registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or updates the tabbing config for `window_key`.
    ///
    /// Blank/whitespace-only keys are ignored and return `false`.
    pub fn set(&mut self, window_key: &str, config: WindowTabbingConfig) -> bool {
        let key = window_key.trim();
        if key.is_empty() {
            return false;
        }
        self.configs.insert(key.to_owned(), config);
        true
    }

    /// Returns the registered tabbing config for `window_key`.
    #[must_use]
    pub fn get(&self, window_key: &str) -> Option<&WindowTabbingConfig> {
        self.configs.get(window_key.trim())
    }

    /// Removes and returns the tabbing config for `window_key`.
    pub fn remove(&mut self, window_key: &str) -> Option<WindowTabbingConfig> {
        self.configs.remove(window_key.trim())
    }

    /// Returns other window keys that can merge with `window_key` into a native tab bar.
    #[must_use]
    pub fn merge_candidates(&self, window_key: &str) -> Vec<String> {
        let key = window_key.trim();
        let Some(target) = self.configs.get(key) else {
            return Vec::new();
        };
        if !target.is_mergeable() {
            return Vec::new();
        }
        self.configs
            .iter()
            .filter(|(other_key, other_cfg)| {
                other_key.as_str() != key && target.can_merge_with(other_cfg)
            })
            .map(|(other_key, _)| other_key.clone())
            .collect()
    }

    /// Groups merge-eligible windows by `tabbing_identifier` (only groups with `>= 2` windows).
    #[must_use]
    pub fn merge_groups(&self) -> Vec<Vec<String>> {
        let mut by_id: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (key, cfg) in &self.configs {
            if cfg.mode == WindowTabbingMode::Disallowed {
                continue;
            }
            if let Some(id) = cfg
                .tabbing_identifier
                .as_deref()
                .filter(|id| !id.trim().is_empty())
            {
                by_id.entry(id).or_default().push(key.clone());
            }
        }
        by_id
            .into_values()
            .filter(|group| group.len() >= 2)
            .collect()
    }
}

/// Returns whether native OS window tabbing is supported on `os`.
pub const fn native_window_tabbing_supported_for_os(os: &str) -> bool {
    let bytes = os.as_bytes();
    bytes.len() == 5
        && bytes[0] == b'm'
        && bytes[1] == b'a'
        && bytes[2] == b'c'
        && bytes[3] == b'o'
        && bytes[4] == b's'
}

/// Returns whether native OS window tabbing is supported on this target OS.
pub const fn native_window_tabbing_supported() -> bool {
    native_window_tabbing_supported_for_os(std::env::consts::OS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabbing_identifier_normalization_and_merge_rules() {
        assert!(native_window_tabbing_supported_for_os("macos"));
        assert!(!native_window_tabbing_supported_for_os("windows"));
        assert!(!native_window_tabbing_supported_for_os("linux"));

        let a = WindowTabbingConfig::new(Some("  doc-group  "), WindowTabbingMode::Preferred);
        let b = WindowTabbingConfig::new(Some("doc-group"), WindowTabbingMode::Automatic);
        let c = WindowTabbingConfig::new(Some("doc-group"), WindowTabbingMode::Disallowed);
        let empty = WindowTabbingConfig::new(Some("   "), WindowTabbingMode::Preferred);

        assert_eq!(a.tabbing_identifier.as_deref(), Some("doc-group"));
        assert_eq!(empty.tabbing_identifier, None);
        assert!(a.can_merge_with(&b));
        assert!(!a.can_merge_with(&c));
        assert!(!a.can_merge_with(&empty));
        assert!(a.is_mergeable());
        assert!(!c.is_mergeable());
        assert!(!empty.is_mergeable());
    }

    #[test]
    fn raw_blank_identifiers_are_not_mergeable_or_grouped() {
        let blank = WindowTabbingConfig {
            tabbing_identifier: Some("   ".to_owned()),
            mode: WindowTabbingMode::Preferred,
        };
        assert!(!blank.is_mergeable());
        assert!(!blank.can_merge_with(&blank));

        let mut registry = WindowTabbingRegistry::new();
        assert!(registry.set("doc-1", blank.clone()));
        assert!(registry.set("doc-2", blank));
        assert!(registry.merge_groups().is_empty());
    }

    #[test]
    fn macos_mode_names_match_appkit_constants() {
        assert_eq!(
            WindowTabbingMode::Automatic.macos_mode_name(),
            "NSWindowTabbingModeAutomatic"
        );
        assert_eq!(
            WindowTabbingMode::Preferred.macos_mode_name(),
            "NSWindowTabbingModePreferred"
        );
        assert_eq!(
            WindowTabbingMode::Disallowed.macos_mode_name(),
            "NSWindowTabbingModeDisallowed"
        );
    }

    #[test]
    fn registry_tracks_merge_candidates_and_groups() {
        let mut registry = WindowTabbingRegistry::new();
        assert!(!registry.set("   ", WindowTabbingConfig::default()));
        assert!(registry.set(
            "doc-1",
            WindowTabbingConfig::new(Some("editor"), WindowTabbingMode::Preferred)
        ));
        assert!(registry.set(
            "doc-2",
            WindowTabbingConfig::new(Some("editor"), WindowTabbingMode::Automatic)
        ));
        assert!(registry.set(
            "prefs",
            WindowTabbingConfig::new(Some("editor"), WindowTabbingMode::Disallowed)
        ));
        assert!(registry.set(
            "inspector",
            WindowTabbingConfig::new(Some("tools"), WindowTabbingMode::Preferred)
        ));

        assert_eq!(registry.merge_candidates("doc-1"), vec!["doc-2"]);
        assert!(registry.merge_candidates("prefs").is_empty());
        assert!(registry.merge_candidates("inspector").is_empty());
        assert_eq!(
            registry.merge_groups(),
            vec![vec!["doc-1".to_owned(), "doc-2".to_owned()]]
        );

        assert!(registry.remove("doc-2").is_some());
        assert!(registry.merge_groups().is_empty());
    }
}
