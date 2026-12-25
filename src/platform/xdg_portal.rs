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
    /// Returns the D-Bus interface name for this portal service.
    pub fn dbus_name(self) -> &'static str {
        match self {
            Self::FileChooser => "org.freedesktop.portal.FileChooser",
            Self::OpenUri => "org.freedesktop.portal.OpenURI",
            Self::Screenshot => "org.freedesktop.portal.Screenshot",
            Self::Settings => "org.freedesktop.portal.Settings",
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
    let flatpak = std::env::var("FLATPAK_ID").ok();
    let snap = std::env::var("SNAP").ok();
    is_sandboxed_env(flatpak.as_deref(), snap.as_deref())
}

/// Opens `uri` via the supplied XDG Desktop Portal backend.
pub fn portal_open_uri_with(uri: &str, backend: &dyn XdgPortalBackend) -> Result<(), String> {
    if uri.trim().is_empty() {
        return Err("uri must not be empty".to_string());
    }
    backend.open_uri(uri)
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
        portal_open_uri_with("https://example.com", &backend).unwrap();
        assert_eq!(
            backend.0.borrow().as_slice(),
            &["https://example.com".to_string()]
        );
    }
}
