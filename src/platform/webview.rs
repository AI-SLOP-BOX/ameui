//! Embedded WebView contract (#2625) for `WKWebView`, Android `WebView`,
//! WebView2, and WebKitGTK.
//!
//! The core defines the navigation, JavaScript bridge, cookie, history, and
//! download-hook contract; heavy platform bindings live in host adapters or
//! the optional `ameui-webview` plugin crate. Unsupported hosts use
//! [`NoopWebViewBackend`].

use crate::platform::external_url::validate_external_url;

/// Maximum accepted HTML payload size (8 MiB).
pub const MAX_WEBVIEW_HTML_BYTES: usize = 8 * 1024 * 1024;
/// Maximum accepted evaluated JavaScript length (1 MiB).
pub const MAX_WEBVIEW_SCRIPT_BYTES: usize = 1024 * 1024;
/// Maximum number of registered JavaScript message channels per view.
pub const MAX_WEBVIEW_CHANNELS: usize = 32;

/// WebView configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebViewOptions {
    pub user_agent: Option<String>,
    pub javascript_enabled: bool,
    /// Optional host allowlist; empty means any `http(s)`/`mailto` URL allowed
    /// by [`validate_external_url`].
    pub allowed_hosts: Vec<String>,
    pub transparent_background: bool,
}

impl Default for WebViewOptions {
    fn default() -> Self {
        Self {
            user_agent: None,
            javascript_enabled: true,
            allowed_hosts: Vec::new(),
            transparent_background: false,
        }
    }
}

impl WebViewOptions {
    /// Rejects overlong or control-laden user agents and malformed hosts.
    pub fn validate(&self) -> Result<(), WebViewError> {
        if let Some(ua) = &self.user_agent {
            if ua.trim().is_empty() || ua.len() > 512 || ua.chars().any(char::is_control) {
                return Err(WebViewError::InvalidOptions(
                    "user_agent must be 1..=512 printable characters".to_string(),
                ));
            }
        }
        for host in &self.allowed_hosts {
            let wildcard_ok = !host.contains('*')
                || host.strip_prefix("*.").is_some_and(|rest| {
                    !rest.is_empty()
                        && !rest.contains('*')
                        && !rest.starts_with('.')
                        && !rest.ends_with('.')
                });
            if host.trim().is_empty()
                || host.len() > 253
                || !wildcard_ok
                || !host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '*' | ':'))
            {
                return Err(WebViewError::InvalidOptions(format!(
                    "invalid allowed host entry: {host}"
                )));
            }
        }
        Ok(())
    }

    /// Returns whether navigation to `url` is permitted.
    pub fn is_navigation_allowed(&self, url: &str) -> Result<(), WebViewError> {
        validate_external_url(url).map_err(WebViewError::InvalidUrl)?;
        if self.allowed_hosts.is_empty() {
            return Ok(());
        }
        let authority = url
            .split_once("://")
            .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
            .unwrap_or("");
        let host = authority
            .rsplit_once('@')
            .map(|(_, h)| h)
            .unwrap_or(authority);
        let host = if let Some(rest) = host.strip_prefix('[') {
            rest.split_once(']').map_or(rest, |(h, _)| h)
        } else {
            host.split_once(':').map_or(host, |(h, _)| h)
        };
        let host_lower = host.to_ascii_lowercase();
        let allowed = self.allowed_hosts.iter().any(|pattern| {
            let pattern = pattern.to_ascii_lowercase();
            if let Some(suffix) = pattern.strip_prefix("*.") {
                host_lower == suffix || host_lower.ends_with(&format!(".{suffix}"))
            } else {
                host_lower == pattern
            }
        });
        if allowed {
            Ok(())
        } else {
            Err(WebViewError::NavigationBlocked)
        }
    }
}

/// An HTTP cookie managed by the WebView cookie jar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebViewCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
}

impl WebViewCookie {
    /// Validates cookie field names and attributes.
    pub fn validate(&self) -> Result<(), WebViewError> {
        let token_ok = |s: &str| {
            !s.is_empty()
                && s.len() <= 256
                && s.chars().all(|c| {
                    c.is_ascii_alphanumeric()
                        || matches!(
                            c,
                            '!' | '#'
                                | '$'
                                | '%'
                                | '&'
                                | '\''
                                | '*'
                                | '+'
                                | '-'
                                | '.'
                                | '^'
                                | '_'
                                | '`'
                                | '|'
                                | '~'
                        )
                })
        };
        if !token_ok(&self.name) {
            return Err(WebViewError::InvalidCookie(
                "cookie name contains invalid characters".to_string(),
            ));
        }
        if self.value.len() > 4096 || self.value.chars().any(|c| c.is_control() || c == ';') {
            return Err(WebViewError::InvalidCookie(
                "cookie value is too long or contains forbidden characters".to_string(),
            ));
        }
        if self.domain.trim().is_empty()
            || self
                .domain
                .chars()
                .any(|c| c.is_control() || c == ';' || c.is_whitespace())
        {
            return Err(WebViewError::InvalidCookie(
                "cookie domain is required and must not contain separators".to_string(),
            ));
        }
        if !self.path.starts_with('/')
            || self
                .path
                .chars()
                .any(|c| c.is_control() || c == ';' || c.is_whitespace())
        {
            return Err(WebViewError::InvalidCookie(
                "cookie path must begin with '/' and must not contain separators".to_string(),
            ));
        }
        Ok(())
    }
}

/// Download decision hook for a navigation response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WebViewDownloadDecision {
    Allow,
    Deny,
}

/// Navigation/download event delivered to the host application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebViewEvent {
    NavigationStarted(String),
    NavigationFinished(String),
    NavigationFailed { url: String, message: String },
    Message { channel: String, payload: String },
    DownloadRequested { url: String },
}

/// Listener callback for WebView events.
pub type WebViewEventListener = std::sync::Arc<dyn Fn(WebViewEvent) + Send + Sync>;

/// Errors reported by WebView backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebViewError {
    Unsupported,
    InvalidUrl(String),
    NavigationBlocked,
    InvalidOptions(String),
    InvalidCookie(String),
    InvalidScript(String),
    InvalidChannel(String),
    Backend(String),
}

impl std::fmt::Display for WebViewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("WebView is unsupported on this host"),
            Self::InvalidUrl(reason) => write!(f, "invalid WebView URL: {reason}"),
            Self::NavigationBlocked => f.write_str("navigation was blocked by the host allowlist"),
            Self::InvalidOptions(reason) => write!(f, "invalid WebView options: {reason}"),
            Self::InvalidCookie(reason) => write!(f, "invalid cookie: {reason}"),
            Self::InvalidScript(reason) => write!(f, "invalid script: {reason}"),
            Self::InvalidChannel(reason) => write!(f, "invalid message channel: {reason}"),
            Self::Backend(reason) => write!(f, "WebView backend error: {reason}"),
        }
    }
}

impl std::error::Error for WebViewError {}

/// Validates a JavaScript message channel name.
pub fn validate_channel_name(name: &str) -> Result<(), WebViewError> {
    if name.is_empty()
        || name.len() > 64
        || name.starts_with(|c: char| c.is_ascii_digit())
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
    {
        return Err(WebViewError::InvalidChannel(
            "channel must be 1..=64 identifier characters".to_string(),
        ));
    }
    Ok(())
}

/// Validates an evaluated JavaScript snippet.
pub fn validate_script(script: &str) -> Result<(), WebViewError> {
    if script.trim().is_empty() || script.len() > MAX_WEBVIEW_SCRIPT_BYTES || script.contains('\0')
    {
        return Err(WebViewError::InvalidScript(
            "script must be non-empty, bounded, and NUL-free".to_string(),
        ));
    }
    Ok(())
}

/// Serializes a message payload as a JSON string for a JS channel call.
pub fn encode_channel_message(channel: &str, payload: &str) -> Result<String, WebViewError> {
    validate_channel_name(channel)?;
    let payload = serde_json::to_string(payload)
        .map_err(|err| WebViewError::Backend(format!("cannot encode payload: {err}")))?;
    Ok(format!(
        "window.__ameuiChannels && window.__ameuiChannels['{channel}'] && window.__ameuiChannels['{channel}']({payload});"
    ))
}

/// Backend contract for an embedded WebView instance.
pub trait WebViewBackend: Send + Sync {
    fn set_options(&self, options: &WebViewOptions) -> Result<(), WebViewError>;
    fn load_url(&self, url: &str) -> Result<(), WebViewError>;
    fn load_html(&self, html: &str, base_url: Option<&str>) -> Result<(), WebViewError>;
    fn evaluate_javascript(&self, script: &str) -> Result<String, WebViewError>;
    fn register_message_channel(&self, channel: &str) -> Result<(), WebViewError>;
    fn post_message(&self, channel: &str, payload: &str) -> Result<(), WebViewError>;
    fn cookies(&self) -> Result<Vec<WebViewCookie>, WebViewError>;
    fn set_cookie(&self, cookie: WebViewCookie) -> Result<(), WebViewError>;
    fn clear_cookies(&self) -> Result<(), WebViewError>;
    fn reload(&self) -> Result<(), WebViewError>;
    fn go_back(&self) -> Result<(), WebViewError>;
    fn go_forward(&self) -> Result<(), WebViewError>;
    fn can_go_back(&self) -> bool;
    fn can_go_forward(&self) -> bool;
    fn current_url(&self) -> Option<String>;
    fn set_download_handler(&self, handler: Option<WebViewEventListener>);
    fn set_event_listener(&self, listener: Option<WebViewEventListener>);
}

/// Default no-op backend for hosts without a WebView adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWebViewBackend;

impl WebViewBackend for NoopWebViewBackend {
    fn set_options(&self, options: &WebViewOptions) -> Result<(), WebViewError> {
        options.validate()?;
        Err(WebViewError::Unsupported)
    }

    fn load_url(&self, url: &str) -> Result<(), WebViewError> {
        validate_external_url(url).map_err(WebViewError::InvalidUrl)?;
        Err(WebViewError::Unsupported)
    }

    fn load_html(&self, html: &str, _base_url: Option<&str>) -> Result<(), WebViewError> {
        if html.len() > MAX_WEBVIEW_HTML_BYTES {
            return Err(WebViewError::InvalidOptions(
                "HTML payload exceeds size limit".to_string(),
            ));
        }
        Err(WebViewError::Unsupported)
    }

    fn evaluate_javascript(&self, script: &str) -> Result<String, WebViewError> {
        validate_script(script)?;
        Err(WebViewError::Unsupported)
    }

    fn register_message_channel(&self, channel: &str) -> Result<(), WebViewError> {
        validate_channel_name(channel)?;
        Err(WebViewError::Unsupported)
    }

    fn post_message(&self, channel: &str, payload: &str) -> Result<(), WebViewError> {
        encode_channel_message(channel, payload)?;
        Err(WebViewError::Unsupported)
    }

    fn cookies(&self) -> Result<Vec<WebViewCookie>, WebViewError> {
        Err(WebViewError::Unsupported)
    }

    fn set_cookie(&self, cookie: WebViewCookie) -> Result<(), WebViewError> {
        cookie.validate()?;
        Err(WebViewError::Unsupported)
    }

    fn clear_cookies(&self) -> Result<(), WebViewError> {
        Err(WebViewError::Unsupported)
    }

    fn reload(&self) -> Result<(), WebViewError> {
        Err(WebViewError::Unsupported)
    }

    fn go_back(&self) -> Result<(), WebViewError> {
        Err(WebViewError::Unsupported)
    }

    fn go_forward(&self) -> Result<(), WebViewError> {
        Err(WebViewError::Unsupported)
    }

    fn can_go_back(&self) -> bool {
        false
    }

    fn can_go_forward(&self) -> bool {
        false
    }

    fn current_url(&self) -> Option<String> {
        None
    }

    fn set_download_handler(&self, _handler: Option<WebViewEventListener>) {}

    fn set_event_listener(&self, _listener: Option<WebViewEventListener>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_validate_user_agent_and_allowlist() {
        let options = WebViewOptions::default();
        assert!(options.validate().is_ok());
        assert!(
            options
                .is_navigation_allowed("https://example.com/a")
                .is_ok()
        );
        assert!(options.is_navigation_allowed("file:///etc/passwd").is_err());

        let restricted = WebViewOptions {
            allowed_hosts: vec!["example.com".into(), "*.trusted.test".into()],
            ..WebViewOptions::default()
        };
        assert!(restricted.validate().is_ok());
        assert!(
            restricted
                .is_navigation_allowed("https://example.com/x")
                .is_ok()
        );
        assert!(
            restricted
                .is_navigation_allowed("https://api.trusted.test/x")
                .is_ok()
        );
        assert_eq!(
            restricted.is_navigation_allowed("https://evil.test/x"),
            Err(WebViewError::NavigationBlocked)
        );

        let bad = WebViewOptions {
            user_agent: Some("bad\nua".into()),
            ..WebViewOptions::default()
        };
        assert!(bad.validate().is_err());
        let bad_host = WebViewOptions {
            allowed_hosts: vec!["bad host".into()],
            ..WebViewOptions::default()
        };
        assert!(bad_host.validate().is_err());
        for invalid in ["*", "foo*bar", "*.", "*..example.com", "a.*.test"] {
            let options = WebViewOptions {
                allowed_hosts: vec![invalid.into()],
                ..WebViewOptions::default()
            };
            assert!(
                options.validate().is_err(),
                "wildcard host `{invalid}` must be rejected"
            );
        }
        let ipv6 = WebViewOptions {
            allowed_hosts: vec!["::1".into()],
            ..WebViewOptions::default()
        };
        assert!(ipv6.validate().is_ok());
        assert!(ipv6.is_navigation_allowed("http://[::1]:8080/app").is_ok());
        assert_eq!(
            ipv6.is_navigation_allowed("http://[::2]:8080/app"),
            Err(WebViewError::NavigationBlocked)
        );
        assert!(
            options_only_host("example.com")
                .is_navigation_allowed("https://example.com:443/a")
                .is_ok()
        );
    }

    fn options_only_host(host: &str) -> WebViewOptions {
        WebViewOptions {
            allowed_hosts: vec![host.into()],
            ..WebViewOptions::default()
        }
    }

    #[test]
    fn cookies_and_messages_are_validated() {
        let cookie = WebViewCookie {
            name: "session".into(),
            value: "abc".into(),
            domain: "example.com".into(),
            path: "/".into(),
            secure: true,
            http_only: true,
        };
        assert!(cookie.validate().is_ok());
        assert!(
            WebViewCookie {
                name: "bad name".into(),
                ..cookie.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            WebViewCookie {
                value: "x; y".into(),
                ..cookie.clone()
            }
            .validate()
            .is_err()
        );
        for domain in ["example.com; Path=/evil", "exa mple.com", " example.com"] {
            assert!(
                WebViewCookie {
                    domain: domain.into(),
                    ..cookie.clone()
                }
                .validate()
                .is_err(),
                "invalid cookie domain `{domain}` must be rejected"
            );
        }
        for path in ["/a;b", "/a b", "/\tx"] {
            assert!(
                WebViewCookie {
                    path: path.into(),
                    ..cookie.clone()
                }
                .validate()
                .is_err(),
                "invalid cookie path `{path}` must be rejected"
            );
        }
        assert!(
            WebViewCookie {
                path: "relative".into(),
                ..cookie
            }
            .validate()
            .is_err()
        );

        assert!(validate_channel_name("bridge1").is_ok());
        assert!(validate_channel_name("1bad").is_err());
        assert!(validate_channel_name("a b").is_err());
        assert!(validate_script("1 + 1").is_ok());
        assert!(validate_script("   ").is_err());
        let encoded = encode_channel_message("bridge", "hi'; alert(1);").unwrap();
        assert!(encoded.contains("\"hi'; alert(1);\""));
        assert!(encoded.contains("__ameuiChannels"));
    }

    #[test]
    fn noop_backend_reports_unsupported_with_validation() {
        let backend = NoopWebViewBackend;
        assert_eq!(
            backend.load_url("https://example.com"),
            Err(WebViewError::Unsupported)
        );
        assert!(matches!(
            backend.load_url("javascript:alert(1)"),
            Err(WebViewError::InvalidUrl(_))
        ));
        assert_eq!(
            backend.evaluate_javascript("1"),
            Err(WebViewError::Unsupported)
        );
        assert!(!backend.can_go_back());
        assert_eq!(backend.current_url(), None);
        assert_eq!(backend.cookies(), Err(WebViewError::Unsupported));
    }
}
