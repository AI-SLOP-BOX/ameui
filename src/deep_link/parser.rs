use serde::{Deserialize, Serialize};
use std::fmt;

/// Default custom URL scheme (`myapp://...`) accepted by [`parse_deep_link`].
pub const DEFAULT_SCHEME: &str = "myapp";

/// Maximum accepted deep link length in bytes.
pub const MAX_DEEP_LINK_LEN: usize = 2048;

/// Maximum number of bytes of rejected URL text retained in error messages.
const MAX_ERROR_URL_BYTES: usize = 96;

/// Strips query and fragment from an input URL and bounds the retained prefix
/// before it is stored in an error, so a huge or malformed link cannot inflate
/// every diagnostic copy of the error.
fn redacted_input(url: &str) -> String {
    let end = url.find(['?', '#']).unwrap_or(url.len());
    let has_suffix = end < url.len();
    let mut prefix_end = end.min(MAX_ERROR_URL_BYTES);
    while prefix_end > 0 && !url.is_char_boundary(prefix_end) {
        prefix_end -= 1;
    }
    let prefix = &url[..prefix_end];
    let truncated = prefix_end < end;
    match (has_suffix, truncated) {
        (true, _) => format!("{prefix}?[redacted]"),
        (false, true) => format!("{prefix}…"),
        (false, false) => prefix.to_owned(),
    }
}

/// Scheme Ame apps register with the OS (`ame://...`). This is the scheme the
/// live application event path accepts; [`DEFAULT_SCHEME`] stays available for
/// hosts that registered the original `myapp` scheme.
pub const AME_SCHEME: &str = "ame";

/// Why a URL cannot be turned into a [`DeepLink`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeepLinkError {
    /// The URL has a scheme, but it is not the one this app registered.
    WrongScheme { expected: String, found: String },
    /// Not a hierarchical URL with a non-empty authority (`scheme://host...`).
    InvalidUrl(String),
    /// A percent escape is malformed or decodes to invalid UTF-8.
    InvalidEncoding(String),
}

impl fmt::Display for DeepLinkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongScheme { expected, found } => {
                write!(
                    formatter,
                    "wrong URL scheme: expected {expected}://, found {found}:"
                )
            }
            Self::InvalidUrl(url) => write!(formatter, "invalid deep link: {url}"),
            Self::InvalidEncoding(piece) => {
                write!(formatter, "invalid percent-encoding in: {piece}")
            }
        }
    }
}

impl std::error::Error for DeepLinkError {}

/// Split `scheme:rest` using RFC 3986 scheme syntax (ASCII alpha first, then
/// alphanumerics or `+`, `-`, `.`). Case is preserved for error reporting.
fn split_scheme(url: &str) -> Option<(&str, &str)> {
    let colon = url.find(':')?;
    let scheme = &url[..colon];
    let mut bytes = scheme.bytes();
    let first = bytes.next()?;
    if !first.is_ascii_alphabetic()
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    {
        return None;
    }
    Some((scheme, &url[colon + 1..]))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Decode `%XX` escapes. Query pairs additionally treat `+` as a space (form
/// encoding); path/fragment segments do not. Non-ASCII bytes pass through as
/// their original UTF-8 bytes and are validated at the end.
fn percent_decode(input: &str, plus_as_space: bool) -> Result<String, DeepLinkError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = bytes.get(index + 1).copied().and_then(hex_value);
                let low = bytes.get(index + 2).copied().and_then(hex_value);
                match (high, low) {
                    (Some(high), Some(low)) => {
                        out.push((high << 4) | low);
                        index += 3;
                    }
                    _ => return Err(DeepLinkError::InvalidEncoding("<redacted>".to_owned())),
                }
            }
            b'+' if plus_as_space => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| DeepLinkError::InvalidEncoding("<redacted>".to_owned()))
}

/// A parsed deep link. `raw` keeps the exact incoming string for hosts that
/// need to log or re-emit it; all other fields are decoded and ready to bind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeepLink {
    pub raw: String,
    /// Lowercased scheme (schemes are case-insensitive per RFC 3986).
    pub scheme: String,
    pub host: String,
    /// Raw path including the leading `/`; empty when the URL has no path.
    pub path: String,
    /// Percent-decoded, non-empty path segments (no leading `/`).
    pub segments: Vec<String>,
    /// Percent-decoded `(key, value)` query pairs in URL order.
    pub query: Vec<(String, String)>,
    /// Percent-decoded fragment, when present.
    pub fragment: Option<String>,
}

impl DeepLink {
    /// First value for `key`, or `None` when the key is absent.
    pub fn query_value(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, value)| value.as_str())
    }

    /// All values for a repeated key, in URL order.
    pub fn query_values<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        self.query
            .iter()
            .filter(move |(candidate, _)| candidate == key)
            .map(|(_, value)| value.as_str())
    }

    /// Returns a URL string safe for diagnostics with query values and fragment
    /// stripped so OAuth tokens, codes, or secrets are never written to logs.
    pub fn redacted_url(&self) -> String {
        let mut out = format!("{}://{}{}", self.scheme, self.host, self.path);
        if !self.query.is_empty() {
            out.push_str("?[redacted]");
        }
        if self.fragment.is_some() {
            out.push_str("#[redacted]");
        }
        out
    }

    /// Normalized `/host/segments...` path for declarative route matching.
    pub fn route_path(&self) -> String {
        fn encode_component(value: &str) -> String {
            value
                .replace('%', "%25")
                .replace('/', "%2F")
                .replace('?', "%3F")
                .replace('#', "%23")
        }
        let host = encode_component(&self.host);
        if self.segments.is_empty() {
            format!("/{host}")
        } else {
            let encoded: Vec<String> = self.segments.iter().map(|s| encode_component(s)).collect();
            format!("/{host}/{}", encoded.join("/"))
        }
    }
}

/// Parse an `ame://...` URL using [`AME_SCHEME`]. This is the entry point used
/// by the live application event path; [`parse_deep_link`] keeps the original
/// `myapp` default for hosts that registered that scheme.
pub fn parse_ame_deep_link(url: &str) -> Result<DeepLink, DeepLinkError> {
    parse_deep_link_for_scheme(url, AME_SCHEME)
}

/// Private wire prefix used to carry a raw deep-link URL through the existing
/// `RuntimeEvent::AppMessage` channel. NUL bytes make collisions with ordinary
/// host messages effectively impossible, so the OS-to-app bridge needs no new
/// winit user-event variant. The prefix is stripped before parsing, so the
/// strict control-character check in [`parse_deep_link_for_scheme`] still sees
/// only the original URL.
const DEEP_LINK_ENVELOPE: &str = "\0ame.deep_link\0";

/// Wraps a raw URL for transport through `AppEventSender::send_deep_link`.
pub(crate) fn encode_deep_link_message(url: &str) -> String {
    format!("{DEEP_LINK_ENVELOPE}{url}")
}

/// Extracts a raw URL previously wrapped by [`encode_deep_link_message`].
pub(crate) fn decode_deep_link_message(message: &str) -> Option<&str> {
    message.strip_prefix(DEEP_LINK_ENVELOPE)
}

/// Emits the opt-in `AME_DEEP_LINK` trace to stderr. Gated by the same
/// `AME_DEBUG_KEYS` environment variable as native keyboard tracing, so one
/// switch enables both diagnostics.
pub(crate) fn trace_deep_link(link: &DeepLink) {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_KEYS").is_some()) {
        return;
    }
    use std::io::Write;
    let mut stderr = std::io::stderr().lock();
    let query_keys: Vec<&str> = link.query.iter().map(|(k, _)| k.as_str()).collect();
    let _ = writeln!(
        stderr,
        "AME_DEEP_LINK: url={:?} scheme={:?} host={:?} path={:?} query_keys={:?}",
        link.redacted_url(),
        link.scheme,
        link.host,
        link.path,
        query_keys
    );
    let _ = stderr.flush();
}

/// Validate a URL against the default `myapp` scheme without building a link.
pub fn validate_deep_link(url: &str) -> Result<(), DeepLinkError> {
    parse_deep_link(url).map(|_| ())
}

/// Validate against a caller-supplied scheme (e.g. an app-specific variant).
pub fn validate_deep_link_for_scheme(url: &str, scheme: &str) -> Result<(), DeepLinkError> {
    parse_deep_link_for_scheme(url, scheme).map(|_| ())
}

/// Parse `myapp://...` into a [`DeepLink`]. See [`parse_deep_link_for_scheme`].
pub fn parse_deep_link(url: &str) -> Result<DeepLink, DeepLinkError> {
    parse_deep_link_for_scheme(url, DEFAULT_SCHEME)
}

/// Parse a deep link for an arbitrary registered scheme. Rejects whitespace,
/// opaque/non-hierarchical URLs, empty authorities, wrong schemes and any
/// malformed percent escape before a caller can forward the URL.
pub fn parse_deep_link_for_scheme(
    url: &str,
    expected_scheme: &str,
) -> Result<DeepLink, DeepLinkError> {
    if url.len() > MAX_DEEP_LINK_LEN {
        return Err(DeepLinkError::InvalidUrl(redacted_input(url)));
    }
    if url
        .chars()
        .any(|char| char.is_control() || char.is_whitespace())
    {
        return Err(DeepLinkError::InvalidUrl(redacted_input(url)));
    }
    let (scheme, after_scheme) =
        split_scheme(url).ok_or_else(|| DeepLinkError::InvalidUrl(redacted_input(url)))?;
    if !scheme.eq_ignore_ascii_case(expected_scheme) {
        return Err(DeepLinkError::WrongScheme {
            expected: expected_scheme.to_owned(),
            found: scheme.to_owned(),
        });
    }
    let rest = after_scheme
        .strip_prefix("//")
        .ok_or_else(|| DeepLinkError::InvalidUrl(redacted_input(url)))?;

    let (before_fragment, fragment) = match rest.split_once('#') {
        Some((head, fragment)) => (head, Some(percent_decode(fragment, false)?)),
        None => (rest, None),
    };
    let (authority_and_path, raw_query) = match before_fragment.split_once('?') {
        Some((head, query)) => (head, Some(query)),
        None => (before_fragment, None),
    };
    let (host, path) = match authority_and_path.split_once('/') {
        Some((host, path)) => (host, format!("/{path}")),
        None => (authority_and_path, String::new()),
    };
    if host.is_empty() {
        return Err(DeepLinkError::InvalidUrl(redacted_input(url)));
    }
    let host = percent_decode(host, false)?;

    let segments = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| percent_decode(segment, false))
        .collect::<Result<Vec<_>, _>>()?;

    let mut query = Vec::new();
    if let Some(raw_query) = raw_query {
        for pair in raw_query.split('&').filter(|pair| !pair.is_empty()) {
            let (key, value) = match pair.split_once('=') {
                Some((key, value)) => (key, value),
                None => (pair, ""),
            };
            query.push((percent_decode(key, true)?, percent_decode(value, true)?));
        }
    }

    let has_control = |value: &str| value.chars().any(char::is_control);
    if has_control(&host)
        || segments.iter().any(|segment| has_control(segment))
        || query
            .iter()
            .any(|(key, value)| has_control(key) || has_control(value))
        || fragment.as_deref().is_some_and(has_control)
    {
        return Err(DeepLinkError::InvalidUrl(redacted_input(url)));
    }

    Ok(DeepLink {
        raw: url.to_owned(),
        scheme: scheme.to_ascii_lowercase(),
        host,
        path,
        segments,
        query,
        fragment,
    })
}

#[cfg(test)]
mod authority_and_slash_tests {
    use super::*;

    #[test]
    fn decodes_host_and_reencodes_it_in_route_path() {
        let link = parse_ame_deep_link("ame://app%2Eexample/settings").unwrap();
        assert_eq!(link.host, "app.example");
        assert_eq!(link.route_path(), "/app.example/settings");
        let slash = parse_ame_deep_link("ame://app%2Fexample/settings").unwrap();
        assert_eq!(slash.host, "app/example");
        assert_eq!(slash.route_path(), "/app%2Fexample/settings");
    }

    #[test]
    fn rejects_malformed_authority_percent_escape_and_preserves_encoded_slashes() {
        assert!(parse_ame_deep_link("ame://bad%ZZ/path").is_err());
        let a = parse_ame_deep_link("ame://app/a%2Fb").unwrap();
        let b = parse_ame_deep_link("ame://app/a/b").unwrap();
        assert_ne!(a.segments, b.segments);
        assert_ne!(a.route_path(), b.route_path());
    }

    #[test]
    fn route_path_encodes_decoded_query_and_fragment_delimiters() {
        let host = parse_ame_deep_link("ame://app%3Fx/a%23b").unwrap();
        assert_eq!(host.host, "app?x");
        assert_eq!(host.route_path(), "/app%3Fx/a%23b");
        let both = parse_ame_deep_link("ame://app/a%3Fb%23c").unwrap();
        assert_eq!(both.route_path(), "/app/a%3Fb%23c");
    }
}
