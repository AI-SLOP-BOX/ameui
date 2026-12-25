//! macOS native window tabbing policy (`NSWindow.tabbingIdentifier`) (#951).
//!
//! Stores normalized tabbing identifiers and preferred tabbing mode for
//! secondary windows. On non-macOS targets, [`native_window_tabbing_supported`]
//! returns `false` so backends treat tabbing options as no-ops.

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
            (Some(a), Some(b)) if a == b
        )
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
    }
}
