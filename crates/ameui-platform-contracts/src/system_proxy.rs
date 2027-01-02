//! OS system proxy discovery contract and environment-variable fallback.
//!
//! Reads `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, and `NO_PROXY` (plus
//! lowercase variants), provides `NO_PROXY` bypass matching, and defines a
//! backend trait for native OS proxy discovery
//! (`CFNetworkCopySystemProxySettings`, WinHTTP, GNOME/KDE proxy config).

use std::fmt;

/// Discovered proxy configuration for outbound HTTP/HTTPS requests.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct SystemProxy {
    pub http_proxy: Option<String>,
    pub https_proxy: Option<String>,
    pub no_proxy: Vec<String>,
}

impl fmt::Debug for SystemProxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemProxy")
            .field(
                "http_proxy",
                &self.http_proxy.as_deref().map(redact_proxy_url),
            )
            .field(
                "https_proxy",
                &self.https_proxy.as_deref().map(redact_proxy_url),
            )
            .field("no_proxy", &self.no_proxy)
            .finish()
    }
}

impl SystemProxy {
    /// Returns `true` when at least one HTTP or HTTPS proxy URL is configured.
    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.http_proxy.is_some() || self.https_proxy.is_some()
    }

    /// Returns `true` when neither HTTP nor HTTPS proxy URLs are configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.is_configured()
    }

    /// Returns `true` when at least one non-empty `no_proxy` bypass rule is present.
    #[must_use]
    pub fn has_no_proxy_rules(&self) -> bool {
        self.no_proxy.iter().any(|entry| !entry.trim().is_empty())
    }

    /// Returns the effective proxy URL for `url`, respecting `no_proxy` rules
    /// and scheme (`https` prefers `https_proxy`, `http` prefers `http_proxy`).
    #[must_use]
    pub fn proxy_for_url(&self, url: &str) -> Option<&str> {
        let (scheme, host) = split_scheme_and_host(url)?;
        if self.should_bypass(host) {
            return None;
        }
        if scheme.eq_ignore_ascii_case("https") {
            self.https_proxy.as_deref().or(self.http_proxy.as_deref())
        } else if scheme.eq_ignore_ascii_case("http") {
            self.http_proxy.as_deref().or(self.https_proxy.as_deref())
        } else {
            None
        }
    }

    /// Returns `true` when `host_or_authority` matches any `no_proxy` rule.
    ///
    /// Supports `*`, exact host matches, domain suffix matches (`.example.com`
    /// or `example.com` matching `sub.example.com`), optional `:port` on either
    /// side, bracketed IPv6 literals, and case-insensitive ASCII comparisons.
    #[must_use]
    pub fn should_bypass(&self, host_or_authority: &str) -> bool {
        let (host, port) = split_host_port(host_or_authority.trim());
        if host.is_empty() {
            return false;
        }
        let host_lower = strip_trailing_dot(host).to_ascii_lowercase();
        for raw in &self.no_proxy {
            let entry = raw.trim();
            if entry.is_empty() {
                continue;
            }
            if entry == "*" {
                return true;
            }
            let (pattern_host, pattern_port) = split_host_port(entry);
            if let Some(pp) = pattern_port
                && port != Some(pp)
            {
                continue;
            }
            let pat = strip_trailing_dot(pattern_host).to_ascii_lowercase();
            let normalized = pat.strip_prefix('.').unwrap_or(&pat);
            if host_lower == normalized
                || (!normalized.is_empty()
                    && host_lower.len() > normalized.len()
                    && host_lower.ends_with(normalized)
                    && host_lower.as_bytes()[host_lower.len() - normalized.len() - 1] == b'.')
            {
                return true;
            }
        }
        false
    }
}

fn split_scheme_and_host(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    Some((scheme, authority))
}

fn strip_trailing_dot(host: &str) -> &str {
    host.strip_suffix('.').unwrap_or(host)
}

fn redact_proxy_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(authority_end);
    let Some((_, host)) = authority.rsplit_once('@') else {
        return url.to_owned();
    };
    format!("{scheme}://{host}{tail}")
}

fn is_supported_proxy_scheme(scheme: &str) -> bool {
    matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
    )
}

fn is_valid_proxy_url(value: &str) -> bool {
    if value.is_empty() || value.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    if !is_supported_proxy_scheme(scheme) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if authority.is_empty() {
        return false;
    }
    let (host, port) = split_host_port(authority);
    if host.is_empty() || (host.contains(':') && !authority.starts_with('[')) {
        return false;
    }
    match port {
        Some(port) => port.parse::<u16>().is_ok(),
        None => true,
    }
}

fn split_host_port(authority: &str) -> (&str, Option<&str>) {
    if let Some(rest) = authority.strip_prefix('[')
        && let Some((ipv6, tail)) = rest.split_once(']')
    {
        let port = tail.strip_prefix(':').filter(|p| !p.is_empty());
        return (ipv6, port);
    }
    if let Some((host, port)) = authority.rsplit_once(':')
        && !host.contains(':')
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
    {
        return (host, Some(port));
    }
    (authority, None)
}

/// Parses a `SystemProxy` from explicit environment-style values.
#[must_use]
pub fn parse_proxy_env(
    http_proxy: Option<&str>,
    https_proxy: Option<&str>,
    no_proxy: Option<&str>,
) -> Option<SystemProxy> {
    parse_proxy_env_with_all(http_proxy, https_proxy, None, no_proxy)
}

/// Parses a `SystemProxy` including an optional `ALL_PROXY` fallback.
#[must_use]
pub fn parse_proxy_env_with_all(
    http_proxy: Option<&str>,
    https_proxy: Option<&str>,
    all_proxy: Option<&str>,
    no_proxy: Option<&str>,
) -> Option<SystemProxy> {
    let clean = |v: Option<&str>| -> Option<String> {
        let value = v?;
        if value.chars().any(char::is_control) {
            return None;
        }
        let trimmed = value.trim();
        if trimmed.is_empty() || !is_valid_proxy_url(trimmed) {
            return None;
        }
        Some(trimmed.to_owned())
    };
    let all = clean(all_proxy);
    let http_proxy = clean(http_proxy).or_else(|| all.clone());
    let https_proxy = clean(https_proxy).or(all);
    if http_proxy.is_none() && https_proxy.is_none() {
        return None;
    }
    let no_proxy = no_proxy
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty() && !item.chars().any(char::is_control))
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
        std::env::var_os(upper)
            .map(|v| v.to_string_lossy().into_owned())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var_os(lower)
                    .map(|v| v.to_string_lossy().into_owned())
                    .filter(|s| !s.trim().is_empty())
            })
    };
    let http = var("HTTP_PROXY", "http_proxy");
    let https = var("HTTPS_PROXY", "https_proxy");
    let all = var("ALL_PROXY", "all_proxy");
    let no = var("NO_PROXY", "no_proxy");
    parse_proxy_env_with_all(
        http.as_deref(),
        https.as_deref(),
        all.as_deref(),
        no.as_deref(),
    )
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
        assert!(!proxy.is_empty());
        assert!(proxy.has_no_proxy_rules());
        assert!(SystemProxy::default().is_empty());
        assert!(!SystemProxy::default().has_no_proxy_rules());
        assert_eq!(proxy.http_proxy.as_deref(), Some("http://proxy.local:8080"));
        assert_eq!(
            proxy.https_proxy.as_deref(),
            Some("https://proxy.local:8443")
        );
        assert_eq!(proxy.no_proxy, vec!["localhost", "127.0.0.1", ".internal"]);
    }

    #[test]
    fn supports_all_proxy_fallback_and_no_proxy_bypass() {
        let proxy = parse_proxy_env_with_all(
            Some("http://http-proxy:8080"),
            None,
            Some("socks5://all-proxy:1080"),
            Some("localhost, .internal.corp, api.example.com:8443, [::1]"),
        )
        .expect("expected proxy config");

        assert_eq!(
            proxy.proxy_for_url("http://public.test/path"),
            Some("http://http-proxy:8080")
        );
        assert_eq!(
            proxy.proxy_for_url("https://public.test/path"),
            Some("socks5://all-proxy:1080")
        );
        assert_eq!(proxy.proxy_for_url("http://localhost:3000/"), None);
        assert_eq!(proxy.proxy_for_url("https://svc.INTERNAL.corp/v1"), None);
        assert_eq!(proxy.proxy_for_url("https://api.example.com:8443/x"), None);
        assert_eq!(
            proxy.proxy_for_url("https://api.example.com:9000/x"),
            Some("socks5://all-proxy:1080")
        );
        assert_eq!(proxy.proxy_for_url("http://[::1]:8080/health"), None);
        assert_eq!(
            proxy.proxy_for_url("https://user:pass@other.test/a?b=1"),
            Some("socks5://all-proxy:1080")
        );
    }

    #[test]
    fn wildcard_no_proxy_bypasses_all_hosts() {
        let proxy = parse_proxy_env(Some("http://proxy:8080"), None, Some("*"))
            .expect("expected proxy config");
        assert!(proxy.should_bypass("anything.example.org"));
        assert_eq!(proxy.proxy_for_url("http://anything.example.org"), None);
    }

    #[test]
    fn debug_redacts_proxy_credentials() {
        let proxy = parse_proxy_env(
            Some("http://user:secret@proxy.local:8080"),
            Some("https://alice:hunter2@secure.local:8443/path?x=1"),
            None,
        )
        .expect("expected proxy config");
        let rendered = format!("{proxy:?}");
        assert!(!rendered.contains("secret"));
        assert!(!rendered.contains("hunter2"));
        assert!(!rendered.contains("user:"));
        assert!(!rendered.contains("alice:"));
        assert!(rendered.contains("http://proxy.local:8080"));
        assert!(rendered.contains("https://secure.local:8443/path?x=1"));
    }

    #[test]
    fn no_proxy_matches_fully_qualified_names_with_trailing_dot() {
        let proxy = parse_proxy_env(
            Some("http://proxy:8080"),
            None,
            Some("example.com, .internal.test, dotted.test."),
        )
        .expect("expected proxy config");
        assert!(proxy.should_bypass("example.com."));
        assert!(proxy.should_bypass("sub.example.com."));
        assert!(proxy.should_bypass("svc.internal.test."));
        assert!(proxy.should_bypass("dotted.test"));
        assert_eq!(proxy.proxy_for_url("https://example.com./x"), None);
        assert_eq!(proxy.proxy_for_url("https://dotted.test/x"), None);
    }

    #[test]
    fn proxy_for_url_rejects_non_http_schemes() {
        let proxy = parse_proxy_env(
            Some("http://proxy:8080"),
            Some("https://secure:8443"),
            Some("localhost"),
        )
        .expect("expected proxy config");
        assert_eq!(
            proxy.proxy_for_url("http://public.test/x"),
            Some("http://proxy:8080")
        );
        assert_eq!(
            proxy.proxy_for_url("https://public.test/x"),
            Some("https://secure:8443")
        );
        assert_eq!(proxy.proxy_for_url("ws://public.test/socket"), None);
        assert_eq!(proxy.proxy_for_url("wss://public.test/socket"), None);
        assert_eq!(proxy.proxy_for_url("ftp://public.test/file"), None);
        assert_eq!(proxy.proxy_for_url("file:///etc/passwd"), None);
    }

    #[test]
    fn rejects_malformed_proxy_env_values_and_control_chars() {
        assert_eq!(parse_proxy_env(Some("not a url"), None, None), None);
        assert_eq!(parse_proxy_env(Some("http://"), None, None), None);
        assert_eq!(parse_proxy_env(Some("http://proxy:abc"), None, None), None);
        assert_eq!(parse_proxy_env(Some("ftp://proxy:21"), None, None), None);
        assert_eq!(
            parse_proxy_env(Some("http://proxy:8080\n"), None, None),
            None
        );
        assert_eq!(
            parse_proxy_env(Some("http://proxy\r:8080"), None, None),
            None
        );
        assert_eq!(
            parse_proxy_env(Some("http://user:pass@proxy:99999"), None, None),
            None
        );
        assert_eq!(
            parse_proxy_env(Some("socks5://proxy:1080"), None, None)
                .expect("expected proxy config")
                .http_proxy
                .as_deref(),
            Some("socks5://proxy:1080")
        );

        let fallback = parse_proxy_env_with_all(
            Some("garbage"),
            None,
            Some("http://all-proxy:8080"),
            Some("localhost, bad\nentry"),
        )
        .expect("expected proxy config");
        assert_eq!(
            fallback.http_proxy.as_deref(),
            Some("http://all-proxy:8080")
        );
        assert_eq!(fallback.no_proxy, vec!["localhost"]);
    }
}
