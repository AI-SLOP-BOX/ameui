//! Linux XDG Desktop Portal integration contract for sandboxed apps (`org.freedesktop.portal.*`) (#892).

/// Well-known XDG Desktop Portal D-Bus interfaces used in Flatpak/Snap sandboxes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortalInterface {
    FileChooser,
    OpenUri,
    Screenshot,
    Settings,
}

impl PortalInterface {
    /// All known XDG Desktop Portal interfaces modeled by this contract.
    pub const ALL: [Self; 4] = [
        Self::FileChooser,
        Self::OpenUri,
        Self::Screenshot,
        Self::Settings,
    ];

    /// Returns the D-Bus interface name for this portal service.
    pub fn dbus_name(self) -> &'static str {
        match self {
            Self::FileChooser => "org.freedesktop.portal.FileChooser",
            Self::OpenUri => "org.freedesktop.portal.OpenURI",
            Self::Screenshot => "org.freedesktop.portal.Screenshot",
            Self::Settings => "org.freedesktop.portal.Settings",
        }
    }

    /// Returns a stable lowercase identifier for logs and diagnostics.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FileChooser => "file_chooser",
            Self::OpenUri => "open_uri",
            Self::Screenshot => "screenshot",
            Self::Settings => "settings",
        }
    }
}

/// Host backend contract for routing sandboxed Linux requests through XDG Desktop Portal.
pub trait XdgPortalBackend {
    /// Returns `true` when the given portal interface is reachable on the session bus.
    fn supports(&self, iface: PortalInterface) -> bool;

    /// Opens an external URI through `org.freedesktop.portal.OpenURI`.
    fn open_uri(&self, uri: &str) -> Result<(), String>;
}

/// Default no-op backend reporting portal interfaces unavailable.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopXdgPortalBackend;

impl XdgPortalBackend for NoopXdgPortalBackend {
    fn supports(&self, _iface: PortalInterface) -> bool {
        false
    }

    fn open_uri(&self, uri: &str) -> Result<(), String> {
        Err(format!(
            "XDG Desktop Portal OpenURI is not connected: {uri}"
        ))
    }
}

/// Returns `true` when sandbox marker environment variables indicate Flatpak or Snap.
pub fn is_sandboxed_env(flatpak_id: Option<&str>, snap: Option<&str>) -> bool {
    flatpak_id.is_some_and(|v| !v.trim().is_empty()) || snap.is_some_and(|v| !v.trim().is_empty())
}

/// Returns `true` when running inside a Flatpak or Snap sandbox based on current env vars.
pub fn is_sandboxed_linux() -> bool {
    let flatpak = std::env::var_os("FLATPAK_ID").map(|v| v.to_string_lossy().into_owned());
    let snap = std::env::var_os("SNAP").map(|v| v.to_string_lossy().into_owned());
    is_sandboxed_env(flatpak.as_deref(), snap.as_deref())
}

/// Trims and validates that a URI passed to XDG Desktop Portal is non-empty.
pub fn validate_portal_uri(uri: &str) -> Result<&str, String> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return Err("uri must not be empty".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("uri must not contain control characters or whitespace".to_string());
    }
    let Some((scheme, _)) = trimmed.split_once(':') else {
        return Err("uri must include a scheme".to_string());
    };
    let lower = scheme.to_ascii_lowercase();
    if !matches!(lower.as_str(), "http" | "https" | "mailto") {
        return Err(format!("unsupported portal uri scheme `{scheme}`"));
    }
    Ok(trimmed)
}

/// Opens `uri` via the supplied XDG Desktop Portal backend.
pub fn portal_open_uri_with(uri: &str, backend: &dyn XdgPortalBackend) -> Result<(), String> {
    backend.open_uri(validate_portal_uri(uri)?)
}

/// Opens `uri` via the default XDG Desktop Portal backend.
pub fn portal_open_uri(uri: &str) -> Result<(), String> {
    portal_open_uri_with(uri, &NoopXdgPortalBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingPortal(RefCell<Vec<String>>);

    impl XdgPortalBackend for RecordingPortal {
        fn supports(&self, iface: PortalInterface) -> bool {
            matches!(
                iface,
                PortalInterface::OpenUri | PortalInterface::FileChooser
            )
        }

        fn open_uri(&self, uri: &str) -> Result<(), String> {
            self.0.borrow_mut().push(uri.to_string());
            Ok(())
        }
    }

    #[test]
    fn detects_sandbox_and_routes_open_uri() {
        assert!(is_sandboxed_env(Some("org.example.App"), None));
        assert!(is_sandboxed_env(None, Some("/snap/app/1")));
        assert!(!is_sandboxed_env(Some(" "), None));
        assert!(!is_sandboxed_env(None, None));
        assert_eq!(
            PortalInterface::OpenUri.dbus_name(),
            "org.freedesktop.portal.OpenURI"
        );

        assert!(portal_open_uri("").is_err());
        assert!(portal_open_uri("https://example.com").is_err());

        let backend = RecordingPortal(RefCell::new(Vec::new()));
        assert!(backend.supports(PortalInterface::OpenUri));
        assert!(!backend.supports(PortalInterface::Settings));
        portal_open_uri_with("  https://example.com  ", &backend).unwrap();
        assert_eq!(
            backend.0.borrow().as_slice(),
            &["https://example.com".to_string()]
        );
    }

    #[test]
    fn exposes_all_portal_interfaces_and_labels() {
        assert_eq!(PortalInterface::ALL.len(), 4);
        assert_eq!(PortalInterface::FileChooser.as_str(), "file_chooser");
        assert_eq!(PortalInterface::OpenUri.as_str(), "open_uri");
        assert_eq!(PortalInterface::Screenshot.as_str(), "screenshot");
        assert_eq!(PortalInterface::Settings.as_str(), "settings");
        assert_eq!(
            validate_portal_uri(" https://ameui.dev ").unwrap(),
            "https://ameui.dev"
        );
        assert!(validate_portal_uri("   ").is_err());
    }
}
