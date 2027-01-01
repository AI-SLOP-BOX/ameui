//! Linux XDG Desktop Portal integration contract for sandboxed apps (`org.freedesktop.portal.*`) (#892).

use super::external_url::{ALLOWED_URL_SCHEMES, validate_allowed_url};

/// Default timeout budget for a portal request, in milliseconds.
pub const DEFAULT_PORTAL_TIMEOUT_MS: u64 = 30_000;

/// Largest accepted portal request timeout, in milliseconds.
pub const MAX_PORTAL_TIMEOUT_MS: u64 = 120_000;

/// Maximum accepted portal URI length, in bytes.
pub const MAX_PORTAL_URI_BYTES: usize = 2048;

const MAX_ERROR_CHARS: usize = 256;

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
    ///
    /// Implementations should bound the D-Bus round trip by [`Self::timeout_ms`]
    /// and return a short, sanitized error without the raw URI or user path.
    fn open_uri(&self, uri: &str) -> Result<(), String>;

    /// Returns the request timeout budget in milliseconds.
    ///
    /// Defaults to [`DEFAULT_PORTAL_TIMEOUT_MS`]; overrides are validated through
    /// [`validate_portal_timeout`] before a request is dispatched.
    fn timeout_ms(&self) -> u64 {
        DEFAULT_PORTAL_TIMEOUT_MS
    }

    /// Opens a native file chooser through `org.freedesktop.portal.FileChooser`.
    fn open_file_chooser(&self) -> Result<Option<String>, String> {
        Err("XDG Desktop Portal FileChooser is not supported".to_string())
    }

    /// Requests a screenshot through `org.freedesktop.portal.Screenshot`.
    fn take_screenshot(&self) -> Result<Option<String>, String> {
        Err("XDG Desktop Portal Screenshot is not supported".to_string())
    }

    /// Reads one setting through `org.freedesktop.portal.Settings.ReadOne`.
    fn read_setting(&self, _namespace: &str, _key: &str) -> Result<Option<String>, String> {
        Err("XDG Desktop Portal Settings is not supported".to_string())
    }
}

/// Default no-op backend reporting portal interfaces unavailable.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopXdgPortalBackend;

impl XdgPortalBackend for NoopXdgPortalBackend {
    fn supports(&self, _iface: PortalInterface) -> bool {
        false
    }

    fn open_uri(&self, _uri: &str) -> Result<(), String> {
        Err("XDG Desktop Portal OpenURI is not connected on this platform".to_string())
    }
}

fn is_valid_sandbox_marker(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        !v.trim().is_empty()
            && v.len() <= 256
            && !v
                .chars()
                .any(|c| c == '\0' || c.is_control() || c.is_whitespace())
    })
}

/// Returns `true` when sandbox marker environment variables indicate Flatpak or Snap.
pub fn is_sandboxed_env(flatpak_id: Option<&str>, snap: Option<&str>) -> bool {
    is_valid_sandbox_marker(flatpak_id) || is_valid_sandbox_marker(snap)
}

/// Returns `true` when running inside a Flatpak or Snap sandbox based on current env vars.
pub fn is_sandboxed_linux() -> bool {
    let flatpak = std::env::var_os("FLATPAK_ID").map(|v| v.to_string_lossy().into_owned());
    let snap = std::env::var_os("SNAP").map(|v| v.to_string_lossy().into_owned());
    is_sandboxed_env(flatpak.as_deref(), snap.as_deref())
}

/// Validates a portal request timeout budget in milliseconds.
pub fn validate_portal_timeout(timeout_ms: u64) -> Result<u64, String> {
    if timeout_ms == 0 || timeout_ms > MAX_PORTAL_TIMEOUT_MS {
        return Err(format!(
            "portal timeout must be between 1 and {MAX_PORTAL_TIMEOUT_MS} ms"
        ));
    }
    Ok(timeout_ms)
}

/// Trims and validates a URI passed to XDG Desktop Portal.
///
/// Control characters are rejected on the raw input before trimming, and the
/// trimmed value is then validated through the shared external-URL allowlist.
pub fn validate_portal_uri(uri: &str) -> Result<&str, String> {
    if uri.len() > MAX_PORTAL_URI_BYTES {
        return Err(format!("portal uri exceeds {MAX_PORTAL_URI_BYTES} bytes"));
    }
    validate_allowed_url(uri, ALLOWED_URL_SCHEMES, "portal uri")?;
    Ok(uri.trim())
}

fn sanitize_portal_error(message: &str, uri: &str) -> String {
    let scrubbed = if uri.is_empty() {
        message.to_string()
    } else {
        message.replace(uri, "<redacted>")
    };
    let mut out = String::new();
    for ch in scrubbed.chars() {
        if out.chars().count() >= MAX_ERROR_CHARS {
            break;
        }
        out.push(if ch.is_control() { ' ' } else { ch });
    }
    out.trim().to_string()
}

/// Opens `uri` via the supplied XDG Desktop Portal backend.
pub fn portal_open_uri_with(uri: &str, backend: &dyn XdgPortalBackend) -> Result<(), String> {
    let uri = validate_portal_uri(uri)?;
    validate_portal_timeout(backend.timeout_ms())?;
    if !backend.supports(PortalInterface::OpenUri) {
        return Err("XDG Desktop Portal OpenURI is not supported".to_string());
    }
    backend
        .open_uri(uri)
        .map_err(|err| sanitize_portal_error(&err, uri))
}

fn gdbus_call_args(method: &str) -> Vec<String> {
    vec![
        "call".to_string(),
        "--session".to_string(),
        "--dest".to_string(),
        "org.freedesktop.portal.Desktop".to_string(),
        "--object-path".to_string(),
        "/org/freedesktop/portal/desktop".to_string(),
        "--method".to_string(),
        method.to_string(),
    ]
}

fn gvariant_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            ch => out.push(ch),
        }
    }
    out.push('\'');
    out
}

fn unique_handle_token() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("ameui_{}_{}", std::process::id(), seq)
}

fn portal_options() -> String {
    format!(
        "{{'handle_token': <{}>}}",
        gvariant_string(&unique_handle_token())
    )
}

/// Builds `gdbus call` arguments for `org.freedesktop.portal.OpenURI.OpenURI`.
#[must_use]
pub fn portal_open_uri_args(uri: &str, _timeout_ms: u64) -> Vec<String> {
    let mut args = gdbus_call_args("org.freedesktop.portal.OpenURI.OpenURI");
    args.push("''".to_string());
    args.push(gvariant_string(uri));
    args.push(portal_options());
    args
}

/// Builds `gdbus call` arguments for `org.freedesktop.portal.FileChooser.OpenFile`.
#[must_use]
pub fn portal_file_chooser_args(_timeout_ms: u64) -> Vec<String> {
    let mut args = gdbus_call_args("org.freedesktop.portal.FileChooser.OpenFile");
    args.push("''".to_string());
    args.push(gvariant_string("Open File"));
    args.push(portal_options());
    args
}

/// Builds `gdbus call` arguments for `org.freedesktop.portal.Screenshot.Screenshot`.
#[must_use]
pub fn portal_screenshot_args(_timeout_ms: u64) -> Vec<String> {
    let mut args = gdbus_call_args("org.freedesktop.portal.Screenshot.Screenshot");
    args.push("''".to_string());
    args.push(portal_options());
    args
}

/// Builds `gdbus call` arguments for `org.freedesktop.portal.Settings.ReadOne`.
#[must_use]
pub fn portal_settings_read_args(namespace: &str, key: &str, _timeout_ms: u64) -> Vec<String> {
    let mut args = gdbus_call_args("org.freedesktop.portal.Settings.ReadOne");
    args.push(gvariant_string(namespace));
    args.push(gvariant_string(key));
    args
}

fn parse_portal_request_path(stdout: &str) -> Option<String> {
    const PREFIX: &str = "/org/freedesktop/portal/desktop/request/";
    for line in stdout.lines() {
        let Some(start) = line.find(PREFIX) else {
            continue;
        };
        let tail = &line[start..];
        let end = tail
            .find(|c: char| c == '"' || c == '\'' || c == ',' || c == ')' || c.is_whitespace())
            .unwrap_or(tail.len());
        if end > PREFIX.len() {
            return Some(tail[..end].to_string());
        }
    }
    None
}

fn portal_session_bus_configured() -> bool {
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|value| !value.is_empty())
}

/// Native XDG Desktop Portal backend dispatching to D-Bus via `dbus-send`.
///
/// When no session bus or portal is reachable, every method returns a short,
/// sanitized unsupported/backend error instead of pretending to succeed.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeXdgPortalBackend;

impl XdgPortalBackend for NativeXdgPortalBackend {
    fn supports(&self, _iface: PortalInterface) -> bool {
        portal_session_bus_configured()
    }

    fn open_uri(&self, uri: &str) -> Result<(), String> {
        let uri = validate_portal_uri(uri)?;
        if !portal_session_bus_configured() {
            return Err("XDG Desktop Portal session bus is unavailable".to_string());
        }
        let timeout = self.timeout_ms();
        validate_portal_timeout(timeout)?;
        let mut command = super::cli_runner::CliCommand::new("gdbus");
        command
            .args(portal_open_uri_args(uri, timeout))
            .timeout(std::time::Duration::from_millis(
                timeout.saturating_add(1000),
            ));
        command
            .run_checked()
            .map(|_| ())
            .map_err(|_| "XDG Desktop Portal OpenURI request failed".to_string())
    }

    fn open_file_chooser(&self) -> Result<Option<String>, String> {
        if !portal_session_bus_configured() {
            return Err("XDG Desktop Portal session bus is unavailable".to_string());
        }
        let timeout = self.timeout_ms();
        validate_portal_timeout(timeout)?;
        let mut command = super::cli_runner::CliCommand::new("gdbus");
        command
            .args(portal_file_chooser_args(timeout))
            .timeout(std::time::Duration::from_millis(
                timeout.saturating_add(1000),
            ));
        let output = command
            .run_checked()
            .map_err(|_| "XDG Desktop Portal FileChooser request failed".to_string())?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(parse_portal_request_path(&stdout))
    }

    fn take_screenshot(&self) -> Result<Option<String>, String> {
        if !portal_session_bus_configured() {
            return Err("XDG Desktop Portal session bus is unavailable".to_string());
        }
        let timeout = self.timeout_ms();
        validate_portal_timeout(timeout)?;
        let mut command = super::cli_runner::CliCommand::new("gdbus");
        command
            .args(portal_screenshot_args(timeout))
            .timeout(std::time::Duration::from_millis(
                timeout.saturating_add(1000),
            ));
        let output = command
            .run_checked()
            .map_err(|_| "XDG Desktop Portal Screenshot request failed".to_string())?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(parse_portal_request_path(&stdout))
    }

    fn read_setting(&self, namespace: &str, key: &str) -> Result<Option<String>, String> {
        if !portal_session_bus_configured() {
            return Err("XDG Desktop Portal session bus is unavailable".to_string());
        }
        if namespace.trim().is_empty() || key.trim().is_empty() {
            return Err("portal setting namespace and key are required".to_string());
        }
        if namespace.len() > 256
            || key.len() > 256
            || namespace.chars().any(char::is_control)
            || key.chars().any(char::is_control)
        {
            return Err("portal setting namespace or key is invalid".to_string());
        }
        let timeout = self.timeout_ms();
        validate_portal_timeout(timeout)?;
        let mut command = super::cli_runner::CliCommand::new("gdbus");
        command
            .args(portal_settings_read_args(namespace, key, timeout))
            .timeout(std::time::Duration::from_millis(
                timeout.saturating_add(1000),
            ));
        let output = command
            .run_checked()
            .map_err(|_| "XDG Desktop Portal Settings request failed".to_string())?;
        Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()))
    }
}

/// Opens `uri` via the default XDG Desktop Portal backend.
pub fn portal_open_uri(uri: &str) -> Result<(), String> {
    portal_open_uri_with(uri, &NativeXdgPortalBackend)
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

    struct FailingPortal {
        supports: bool,
        timeout_ms: u64,
    }

    impl XdgPortalBackend for FailingPortal {
        fn supports(&self, _iface: PortalInterface) -> bool {
            self.supports
        }

        fn open_uri(&self, uri: &str) -> Result<(), String> {
            Err(format!("dbus error for {uri}\nretry later"))
        }

        fn timeout_ms(&self) -> u64 {
            self.timeout_ms
        }
    }

    #[test]
    fn detects_sandbox_and_routes_open_uri() {
        assert!(is_sandboxed_env(Some("org.example.App"), None));
        assert!(is_sandboxed_env(None, Some("/snap/app/1")));
        assert!(!is_sandboxed_env(Some(" "), None));
        assert!(!is_sandboxed_env(None, None));
        assert!(!is_sandboxed_env(Some("org.example.App\n"), None));
        assert!(!is_sandboxed_env(None, Some("/snap/app 1")));
        assert_eq!(
            PortalInterface::OpenUri.dbus_name(),
            "org.freedesktop.portal.OpenURI"
        );

        assert!(portal_open_uri("").is_err());
        assert!(portal_open_uri_with("https://example.com", &NoopXdgPortalBackend).is_err());
        let args = portal_open_uri_args("https://example.com", DEFAULT_PORTAL_TIMEOUT_MS);
        assert_eq!(args.first().map(String::as_str), Some("call"));
        assert!(args.iter().any(|arg| arg.contains("OpenURI.OpenURI")));
        assert!(args.iter().any(|arg| arg == "'https://example.com'"));
        let open_again = portal_open_uri_args("https://example.com", DEFAULT_PORTAL_TIMEOUT_MS);
        let token_of = |args: &[String]| {
            args.iter()
                .filter(|arg| arg.contains("handle_token"))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_ne!(token_of(&args), token_of(&open_again));
        assert!(
            portal_file_chooser_args(DEFAULT_PORTAL_TIMEOUT_MS)
                .iter()
                .any(|arg| arg.contains("FileChooser.OpenFile"))
        );
        assert!(
            portal_screenshot_args(DEFAULT_PORTAL_TIMEOUT_MS)
                .iter()
                .any(|arg| arg.contains("Screenshot.Screenshot"))
        );
        assert!(
            portal_settings_read_args("org.freedesktop.appearance", "accent-color", 1000)
                .iter()
                .any(|arg| arg == "'accent-color'")
        );
        assert_eq!(
            parse_portal_request_path(
                "   object path \"/org/freedesktop/portal/desktop/request/1_42/ameui_1\"\n"
            )
            .as_deref(),
            Some("/org/freedesktop/portal/desktop/request/1_42/ameui_1")
        );
        assert_eq!(
            parse_portal_request_path(
                "(objectpath '/org/freedesktop/portal/desktop/request/1_42/tok',)\n"
            )
            .as_deref(),
            Some("/org/freedesktop/portal/desktop/request/1_42/tok")
        );
        assert_eq!(parse_portal_request_path("not a request path"), None);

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

    #[test]
    fn validates_raw_input_before_trimming_and_enforces_uri_policy() {
        assert!(validate_portal_uri("https://example.com\n").is_err());
        assert!(validate_portal_uri("\thttps://example.com").is_err());
        assert!(validate_portal_uri("https://example.com/a b").is_err());
        assert!(validate_portal_uri("javascript:alert(1)").is_err());
        assert!(validate_portal_uri("https:").is_err());
        assert!(validate_portal_uri("no-scheme").is_err());
        assert!(
            validate_portal_uri(&format!(
                "https://example.com/{}",
                "a".repeat(MAX_PORTAL_URI_BYTES)
            ))
            .is_err()
        );
        assert_eq!(
            validate_portal_uri("HTTPS://example.com/path?q=1").unwrap(),
            "HTTPS://example.com/path?q=1"
        );
    }

    #[test]
    fn checks_support_timeout_and_sanitizes_backend_errors() {
        assert!(validate_portal_timeout(0).is_err());
        assert!(validate_portal_timeout(MAX_PORTAL_TIMEOUT_MS).is_ok());
        assert!(validate_portal_timeout(MAX_PORTAL_TIMEOUT_MS + 1).is_err());

        let unsupported = FailingPortal {
            supports: false,
            timeout_ms: DEFAULT_PORTAL_TIMEOUT_MS,
        };
        assert!(portal_open_uri_with("https://example.com", &unsupported).is_err());

        let timed_out = FailingPortal {
            supports: true,
            timeout_ms: 0,
        };
        assert!(portal_open_uri_with("https://example.com", &timed_out).is_err());

        let failing = FailingPortal {
            supports: true,
            timeout_ms: DEFAULT_PORTAL_TIMEOUT_MS,
        };
        let err = portal_open_uri_with("https://example.com/?token=secret", &failing).unwrap_err();
        assert!(!err.contains("secret"));
        assert!(!err.contains("https://"));
        assert!(!err.contains('\n'));
        assert!(err.contains("dbus error"));
    }
}
