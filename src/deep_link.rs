//! REQ-510: single-instance startup + deep-link IPC (`myapp://...`) — pure core.
//!
//! This module is the platform-agnostic slice of handling an OAuth return or a
//! custom-URL-scheme open without duplicating the resident process. It contains
//! no sockets, locks, Apple Events or registry keys: a host supplies the real
//! OS primitive, while [`MockIpcBroker`] is a deterministic in-process stand-in
//! that models the single-instance lock and the URL-forwarding channel.
//!
//! Flow:
//!
//! 1. [`SingleInstance::launch`] claims the lock. The first launch installs the
//!    URL handler and becomes primary; later launches never install a handler
//!    and never start a second process — they only relay the URL.
//! 2. [`SingleInstance::open_url`] parses the URL (scheme + host + path +
//!    percent-decoded query/fragment) and either handles it locally (primary)
//!    or forwards the parsed [`DeepLinkEvent`] to the primary handler.
//! 3. Dropping the primary releases the lock, so a later launch can become
//!    primary again. The mock keeps delivery/forward history for inspection.
//!
//! Honest scope note: there is no real OS IPC here. Named mutex / local socket
//! / `CFNotificationCenter` / `RegisterWindowMessage` wiring and the actual
//! window fronting call are pending; this module pins the protocol only.

use serde::{Deserialize, Serialize};
use std::{cell::RefCell, fmt, rc::Rc};

/// Default custom URL scheme (`myapp://...`) accepted by [`parse_deep_link`].
pub const DEFAULT_SCHEME: &str = "myapp";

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
                    _ => return Err(DeepLinkError::InvalidEncoding(input.to_owned())),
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
    String::from_utf8(out).map_err(|_| DeepLinkError::InvalidEncoding(input.to_owned()))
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
    let _ = writeln!(
        stderr,
        "AME_DEEP_LINK: raw={:?} scheme={:?} host={:?} path={:?} query={:?} fragment={:?}",
        link.raw, link.scheme, link.host, link.path, link.query, link.fragment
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
    if url
        .chars()
        .any(|char| char.is_control() || char.is_whitespace())
    {
        return Err(DeepLinkError::InvalidUrl(url.to_owned()));
    }
    let (scheme, after_scheme) =
        split_scheme(url).ok_or_else(|| DeepLinkError::InvalidUrl(url.to_owned()))?;
    if !scheme.eq_ignore_ascii_case(expected_scheme) {
        return Err(DeepLinkError::WrongScheme {
            expected: expected_scheme.to_owned(),
            found: scheme.to_owned(),
        });
    }
    let rest = after_scheme
        .strip_prefix("//")
        .ok_or_else(|| DeepLinkError::InvalidUrl(url.to_owned()))?;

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
        return Err(DeepLinkError::InvalidUrl(url.to_owned()));
    }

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

    Ok(DeepLink {
        raw: url.to_owned(),
        scheme: scheme.to_ascii_lowercase(),
        host: host.to_owned(),
        path,
        segments,
        query,
        fragment,
    })
}

/// Identity of a launch attempt in the mock. The first launch gets pid `0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProcessId(u64);

impl ProcessId {
    fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for ProcessId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "pid-{}", self.0)
    }
}

/// One URL delivery. `origin` is the process that opened the link (usually the
/// short-lived second launch), `link` is the parsed payload it carried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLinkEvent {
    pub origin: ProcessId,
    pub link: DeepLink,
}

/// Which side of the single-instance protocol a launch ended up on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchRole {
    /// Won the lock, installed the handler and owns the resident process.
    Primary,
    /// Lost the lock; its handler is discarded and it relays URLs instead.
    Secondary,
}

/// Result of [`SingleInstance::open_url`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    /// The primary handled its own URL directly; no IPC forward occurred.
    HandledLocally,
    /// A secondary relayed the URL to the primary handler over mock IPC.
    ForwardedToPrimary,
    /// A secondary tried to forward after the primary exited; nothing handled
    /// the URL (a real host would typically spawn a fresh primary here).
    NoPrimary,
}

type UrlHandler = Box<dyn FnMut(DeepLinkEvent) + 'static>;

/// Mutable state behind every clone of a [`MockIpcBroker`].
#[derive(Default)]
struct MockIpcState {
    primary: Option<(ProcessId, UrlHandler)>,
    process_count: usize,
    launch_count: usize,
    forward_count: usize,
    delivered: Vec<DeepLinkEvent>,
    forwarded: Vec<DeepLinkEvent>,
    next_pid: u64,
}

/// Deterministic, single-threaded stand-in for an OS single-instance lock and
/// deep-link channel. Clones share the same state, so a host can keep a handle
/// to the broker for diagnostics while instances come and go.
#[derive(Clone, Default)]
pub struct MockIpcBroker {
    state: Rc<RefCell<MockIpcState>>,
}

impl MockIpcBroker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of resident app processes (0 or 1; a second launch never adds).
    pub fn process_count(&self) -> usize {
        self.state.borrow().process_count
    }

    /// Number of `launch` attempts, including the ones that lost the lock.
    pub fn launch_count(&self) -> usize {
        self.state.borrow().launch_count
    }

    /// Number of URLs relayed by secondaries over the mock channel.
    pub fn forward_count(&self) -> usize {
        self.state.borrow().forward_count
    }

    /// The process currently holding the lock, if any.
    pub fn primary_pid(&self) -> Option<ProcessId> {
        self.state.borrow().primary.as_ref().map(|(pid, _)| *pid)
    }

    /// Every event the primary handler actually received, in order.
    pub fn delivered(&self) -> Vec<DeepLinkEvent> {
        self.state.borrow().delivered.clone()
    }

    /// Every event a secondary put on the IPC channel, in order.
    pub fn forwarded(&self) -> Vec<DeepLinkEvent> {
        self.state.borrow().forwarded.clone()
    }
}

impl fmt::Debug for MockIpcBroker {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state.borrow();
        formatter
            .debug_struct("MockIpcBroker")
            .field("process_count", &state.process_count)
            .field("launch_count", &state.launch_count)
            .field("forward_count", &state.forward_count)
            .field("primary_pid", &state.primary.as_ref().map(|(pid, _)| *pid))
            .field("forwarded", &state.forwarded)
            .finish_non_exhaustive()
    }
}

/// One app launch viewed through the single-instance protocol. Drop it to
/// simulate process exit; dropping the primary releases the lock.
pub struct SingleInstance {
    broker: MockIpcBroker,
    pid: ProcessId,
    role: LaunchRole,
}

impl SingleInstance {
    /// Enter the protocol. The first caller installs `handler`; every later
    /// caller discards its handler, so only the primary can ever receive URLs.
    pub fn launch<F>(broker: &MockIpcBroker, handler: F) -> Self
    where
        F: FnMut(DeepLinkEvent) + 'static,
    {
        let mut state = broker.state.borrow_mut();
        state.launch_count += 1;
        let pid = ProcessId::new(state.next_pid);
        state.next_pid = state.next_pid.saturating_add(1);

        let role = if state.primary.is_none() {
            state.primary = Some((pid, Box::new(handler)));
            state.process_count = 1;
            LaunchRole::Primary
        } else {
            // No handler installed and no process spawned for a second launch.
            LaunchRole::Secondary
        };
        Self {
            broker: broker.clone(),
            pid,
            role,
        }
    }

    /// Convenience for a cold start that already carries a deep link: launch,
    /// then deliver the URL to whichever instance won the lock.
    pub fn launch_and_open<F>(
        broker: &MockIpcBroker,
        url: &str,
        handler: F,
    ) -> Result<(Self, Delivery), DeepLinkError>
    where
        F: FnMut(DeepLinkEvent) + 'static,
    {
        let instance = Self::launch(broker, handler);
        let delivery = instance.open_url(url)?;
        Ok((instance, delivery))
    }

    /// Handle or forward one URL. Parsing happens first, so a rejected URL is
    /// never recorded as delivered or forwarded.
    pub fn open_url(&self, url: &str) -> Result<Delivery, DeepLinkError> {
        let link = parse_deep_link(url)?;
        let event = DeepLinkEvent {
            origin: self.pid,
            link,
        };
        let mut state = self.broker.state.borrow_mut();
        match self.role {
            LaunchRole::Primary => {
                state.delivered.push(event.clone());
                if let Some((_, handler)) = state.primary.as_mut() {
                    handler(event);
                }
                Ok(Delivery::HandledLocally)
            }
            LaunchRole::Secondary => {
                if state.primary.is_none() {
                    return Ok(Delivery::NoPrimary);
                }
                state.forwarded.push(event.clone());
                state.delivered.push(event.clone());
                state.forward_count += 1;
                if let Some((_, handler)) = state.primary.as_mut() {
                    handler(event);
                }
                Ok(Delivery::ForwardedToPrimary)
            }
        }
    }

    pub fn pid(&self) -> ProcessId {
        self.pid
    }

    pub fn role(&self) -> LaunchRole {
        self.role
    }

    pub fn is_primary(&self) -> bool {
        self.role == LaunchRole::Primary
    }

    /// Resident process count as seen through this instance's broker.
    pub fn process_count(&self) -> usize {
        self.broker.process_count()
    }

    pub fn broker(&self) -> &MockIpcBroker {
        &self.broker
    }
}

impl fmt::Debug for SingleInstance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SingleInstance")
            .field("pid", &self.pid)
            .field("role", &self.role)
            .field("process_count", &self.broker.process_count())
            .finish_non_exhaustive()
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if self.is_primary() {
            let mut state = self.broker.state.borrow_mut();
            if state
                .primary
                .as_ref()
                .is_some_and(|(pid, _)| *pid == self.pid)
            {
                state.primary = None;
                state.process_count = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Handler that appends to a shared log, so the primary's sink stays alive
    /// after the launch that installed it has been dropped.
    fn recorder() -> (
        Rc<RefCell<Vec<DeepLinkEvent>>>,
        impl FnMut(DeepLinkEvent) + 'static,
    ) {
        let events = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&events);
        (events, move |event| sink.borrow_mut().push(event))
    }

    #[test]
    fn parses_oauth_callback_and_rejects_bad_urls() {
        let link = parse_deep_link("myapp://oauth/callback?code=a%2Bb&tag=x+y&state=xyz#done")
            .expect("valid OAuth callback");
        assert_eq!(link.scheme, "myapp");
        assert_eq!(link.host, "oauth");
        assert_eq!(link.path, "/callback");
        assert_eq!(link.segments, vec!["callback".to_owned()]);
        assert_eq!(link.query_value("code"), Some("a+b"));
        assert_eq!(link.query_value("tag"), Some("x y"));
        assert_eq!(link.query_value("state"), Some("xyz"));
        assert_eq!(link.query_value("missing"), None);
        assert_eq!(link.fragment.as_deref(), Some("done"));
        assert_eq!(
            link.raw,
            "myapp://oauth/callback?code=a%2Bb&tag=x+y&state=xyz#done"
        );

        assert!(matches!(
            validate_deep_link("https://example.com/callback"),
            Err(DeepLinkError::WrongScheme { .. })
        ));
        assert!(matches!(
            validate_deep_link("myappevil://oauth/callback"),
            Err(DeepLinkError::WrongScheme { .. })
        ));
        assert!(matches!(
            validate_deep_link("myapp:/callback"),
            Err(DeepLinkError::InvalidUrl(_))
        ));
        assert!(matches!(
            validate_deep_link("myapp://"),
            Err(DeepLinkError::InvalidUrl(_))
        ));
        assert!(matches!(
            validate_deep_link("myapp://bad host/cb"),
            Err(DeepLinkError::InvalidUrl(_))
        ));
        assert!(matches!(
            validate_deep_link("myapp://oauth?code=%ZZ"),
            Err(DeepLinkError::InvalidEncoding(_))
        ));
        assert!(matches!(
            validate_deep_link("myapp://oauth?code=%FF"),
            Err(DeepLinkError::InvalidEncoding(_))
        ));

        assert!(validate_deep_link_for_scheme("tools://open/file", "tools").is_ok());
        assert!(parse_deep_link_for_scheme("MYAPP://oauth/cb", "myapp").is_ok());
    }

    // PIN (completion condition): the second launch's URL reaches the first
    // instance's handler with its parsed payload, while the resident process
    // count stays at 1. Removing the forward, the handler call, or the local
    // handler installation each fails a distinct assertion here.
    #[test]
    fn pin_second_launch_forwards_url_to_primary_handler_without_second_process() {
        let broker = MockIpcBroker::new();
        let (seen, sink) = recorder();
        let primary = SingleInstance::launch(&broker, sink);
        assert!(primary.is_primary());
        assert_eq!(broker.process_count(), 1);
        assert_eq!(broker.primary_pid(), Some(primary.pid()));
        assert_eq!(primary.process_count(), 1);

        let second = SingleInstance::launch(&broker, |_| {
            panic!("the second launch must never install a handler")
        });
        assert_eq!(second.role(), LaunchRole::Secondary);
        assert!(!second.is_primary());
        assert_eq!(broker.launch_count(), 2);
        assert_eq!(broker.process_count(), 1, "no duplicate resident process");
        assert_eq!(seen.borrow().len(), 0, "launching alone delivers nothing");

        let delivery = second
            .open_url("myapp://oauth/callback?code=token-42&state=s1")
            .expect("valid deep link");
        assert_eq!(delivery, Delivery::ForwardedToPrimary);

        {
            let events = seen.borrow();
            assert_eq!(
                events.len(),
                1,
                "the primary handler received the URL exactly once"
            );
            let event = &events[0];
            assert_eq!(event.origin, second.pid());
            assert_eq!(event.link.host, "oauth");
            assert_eq!(event.link.path, "/callback");
            assert_eq!(event.link.segments, vec!["callback".to_owned()]);
            assert_eq!(event.link.query_value("code"), Some("token-42"));
            assert_eq!(event.link.query_value("state"), Some("s1"));

            let delivered = broker.delivered();
            assert_eq!(delivered.len(), 1);
            assert_eq!(delivered[0], *event);
            let forwarded = broker.forwarded();
            assert_eq!(forwarded.len(), 1);
            assert_eq!(forwarded[0], *event);
        }
        assert_eq!(broker.forward_count(), 1);
        assert_eq!(broker.process_count(), 1);
    }

    #[test]
    fn pin_repeated_second_launches_deliver_every_link_in_order() {
        let broker = MockIpcBroker::new();
        let (seen, sink) = recorder();
        let _primary = SingleInstance::launch(&broker, sink);

        for index in 0..3 {
            let second = SingleInstance::launch(&broker, |_| {});
            let url = format!("myapp://oauth/cb?code=c{index}");
            assert_eq!(second.open_url(&url).unwrap(), Delivery::ForwardedToPrimary);
        }

        let codes: Vec<String> = seen
            .borrow()
            .iter()
            .map(|event| event.link.query_value("code").unwrap().to_owned())
            .collect();
        assert_eq!(codes, vec!["c0", "c1", "c2"]);
        assert_eq!(broker.launch_count(), 4);
        assert_eq!(broker.forward_count(), 3);
        assert_eq!(broker.delivered().len(), 3);
        assert_eq!(broker.process_count(), 1);
    }

    #[test]
    fn pin_primary_open_url_is_local_and_not_forwarded() {
        let broker = MockIpcBroker::new();
        let (seen, sink) = recorder();
        let primary = SingleInstance::launch(&broker, sink);

        assert_eq!(
            primary.open_url("myapp://open/doc?id=7").unwrap(),
            Delivery::HandledLocally
        );
        assert_eq!(seen.borrow().len(), 1);
        assert_eq!(seen.borrow()[0].link.query_value("id"), Some("7"));
        assert!(broker.forwarded().is_empty());
        assert_eq!(broker.forward_count(), 0);
        assert_eq!(broker.delivered().len(), 1);
        assert_eq!(broker.process_count(), 1);
    }

    #[test]
    fn pin_invalid_link_is_rejected_before_any_delivery() {
        let broker = MockIpcBroker::new();
        let (seen, sink) = recorder();
        let _primary = SingleInstance::launch(&broker, sink);
        let second = SingleInstance::launch(&broker, |_| {});

        assert!(matches!(
            second.open_url("https://evil.example/callback"),
            Err(DeepLinkError::WrongScheme { .. })
        ));
        assert!(matches!(
            second.open_url("myapp://oauth?code=%GG"),
            Err(DeepLinkError::InvalidEncoding(_))
        ));
        assert!(seen.borrow().is_empty());
        assert!(broker.forwarded().is_empty());
        assert!(broker.delivered().is_empty());
        assert_eq!(broker.forward_count(), 0);
        assert_eq!(broker.process_count(), 1);
    }

    #[test]
    fn pin_cold_start_with_url_delivers_once_to_the_primary() {
        let broker = MockIpcBroker::new();
        let (seen, sink) = recorder();
        let (instance, delivery) =
            SingleInstance::launch_and_open(&broker, "myapp://oauth/cb?code=cold", sink)
                .expect("valid cold-start link");

        assert!(instance.is_primary());
        assert_eq!(delivery, Delivery::HandledLocally);
        assert_eq!(seen.borrow().len(), 1);
        assert_eq!(seen.borrow()[0].link.query_value("code"), Some("cold"));
        assert_eq!(broker.forward_count(), 0);
        assert_eq!(broker.process_count(), 1);
    }

    #[test]
    fn pin_primary_exit_releases_the_lock_for_the_next_launch() {
        let broker = MockIpcBroker::new();
        let (old_seen, old_sink) = recorder();
        {
            let primary = SingleInstance::launch(&broker, old_sink);
            assert_eq!(broker.primary_pid(), Some(primary.pid()));
            assert_eq!(broker.process_count(), 1);
        }
        assert_eq!(broker.primary_pid(), None);
        assert_eq!(broker.process_count(), 0);

        let (seen, sink) = recorder();
        let next = SingleInstance::launch(&broker, sink);
        assert!(next.is_primary());
        assert_ne!(next.pid(), ProcessId::new(0));
        assert_eq!(broker.process_count(), 1);
        assert_eq!(
            next.open_url("myapp://oauth/cb?code=new").unwrap(),
            Delivery::HandledLocally
        );
        assert_eq!(seen.borrow().len(), 1);
        assert!(old_seen.borrow().is_empty(), "the old handler is gone");
        assert_eq!(broker.launch_count(), 2);
    }

    #[test]
    fn pin_secondary_after_primary_exit_reports_no_primary() {
        let broker = MockIpcBroker::new();
        let (seen, sink) = recorder();
        let primary = SingleInstance::launch(&broker, sink);
        let second = SingleInstance::launch(&broker, |_| {});
        drop(primary);

        assert_eq!(
            second.open_url("myapp://oauth/cb?code=x").unwrap(),
            Delivery::NoPrimary
        );
        assert!(seen.borrow().is_empty());
        assert!(broker.forwarded().is_empty());
        assert_eq!(broker.forward_count(), 0);
    }

    #[test]
    fn parses_ame_scheme_and_envelope_roundtrips() {
        let link = parse_ame_deep_link("ame://oauth/callback?code=a%2Bb&state=s#done").unwrap();
        assert_eq!(link.scheme, "ame");
        assert_eq!(link.host, "oauth");
        assert_eq!(link.query_value("code"), Some("a+b"));
        assert_eq!(link.query_value("state"), Some("s"));
        assert_eq!(link.fragment.as_deref(), Some("done"));
        assert!(matches!(
            parse_ame_deep_link("https://example.com/cb"),
            Err(DeepLinkError::WrongScheme { .. })
        ));

        let wire = encode_deep_link_message("ame://oauth/cb?code=1");
        assert_eq!(
            decode_deep_link_message(&wire),
            Some("ame://oauth/cb?code=1")
        );
        assert_eq!(decode_deep_link_message("ordinary host message"), None);
    }
}
