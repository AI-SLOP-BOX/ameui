//! OS system proxy discovery contract and environment-variable fallback.
//!
//! Reads `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, and `NO_PROXY` (plus
//! lowercase variants), provides `NO_PROXY` bypass matching, and defines a
//! backend trait for native OS proxy discovery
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
        } else {
            self.http_proxy.as_deref().or(self.https_proxy.as_deref())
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
        let host_lower = host.to_ascii_lowercase();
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
            let pat = pattern_host.to_ascii_lowercase();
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
        v.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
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
}
