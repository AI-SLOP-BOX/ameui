//! OS system proxy discovery contract and environment-variable fallback.
//!
//! Reads `HTTPS_PROXY`, `HTTP_PROXY`, and `NO_PROXY` (plus lowercase variants)
//! and defines a backend trait for native OS proxy discovery
//! (`CFNetworkCopySystemProxySettings`, WinHTTP, GNOME/KDE proxy config).

/// Discovered proxy configuration for outbound HTTP/HTTPS requests.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SystemProxy {
    pub http_proxy: Option<String>,
    pub https_proxy: Option<String>,
    pub no_proxy: Vec<String>,
}

impl SystemProxy {
    /// Returns `true` when at least one HTTP or HTTPS proxy URL is configured.
    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.http_proxy.is_some() || self.https_proxy.is_some()
    }
}

/// Parses a `SystemProxy` from explicit environment-style values.
#[must_use]
pub fn parse_proxy_env(
    http_proxy: Option<&str>,
    https_proxy: Option<&str>,
    no_proxy: Option<&str>,
) -> Option<SystemProxy> {
    let clean = |v: Option<&str>| -> Option<String> {
        v.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let http_proxy = clean(http_proxy);
    let https_proxy = clean(https_proxy);
    if http_proxy.is_none() && https_proxy.is_none() {
        return None;
    }
    let no_proxy = no_proxy
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Some(SystemProxy {
        http_proxy,
        https_proxy,
        no_proxy,
    })
}

/// Detects proxy configuration from standard environment variables.
#[must_use]
pub fn detect_system_proxy() -> Option<SystemProxy> {
    let var = |upper: &str, lower: &str| {
        std::env::var(upper)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| std::env::var(lower).ok().filter(|s| !s.trim().is_empty()))
    };
    let http = var("HTTP_PROXY", "http_proxy");
    let https = var("HTTPS_PROXY", "https_proxy");
    let no = var("NO_PROXY", "no_proxy");
    parse_proxy_env(http.as_deref(), https.as_deref(), no.as_deref())
}

/// Host backend contract for native OS proxy discovery.
pub trait SystemProxyBackend {
    /// Returns the OS-configured proxy settings, if any.
    fn detect_proxy(&self) -> Option<SystemProxy>;
}

/// Default backend delegating to environment-variable discovery.
#[derive(Clone, Copy, Debug, Default)]
pub struct EnvSystemProxyBackend;

impl SystemProxyBackend for EnvSystemProxyBackend {
    fn detect_proxy(&self) -> Option<SystemProxy> {
        detect_system_proxy()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proxy_env_and_skips_empty_values() {
        assert_eq!(parse_proxy_env(None, Some("   "), Some("localhost")), None);

        let proxy = parse_proxy_env(
            Some("http://proxy.local:8080"),
            Some("https://proxy.local:8443"),
            Some("localhost, 127.0.0.1, , .internal"),
        )
        .expect("expected proxy config");
        assert!(proxy.is_configured());
        assert_eq!(
            proxy.http_proxy.as_deref(),
            Some("http://proxy.local:8080")
        );
        assert_eq!(
            proxy.https_proxy.as_deref(),
            Some("https://proxy.local:8443")
        );
        assert_eq!(proxy.no_proxy, vec!["localhost", "127.0.0.1", ".internal"]);
    }
}
