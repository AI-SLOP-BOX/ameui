use super::parser::{
    AME_SCHEME, DEFAULT_SCHEME, DeepLink, DeepLinkError, parse_deep_link_for_scheme,
};
use std::{cell::RefCell, fmt, rc::Rc};

/// Identity of a launch attempt in the mock. The first launch gets pid `0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProcessId(u64);

impl ProcessId {
    pub(super) fn new(raw: u64) -> Self {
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
    /// Identifies the process holding the single-instance lock. This stays set
    /// while the handler closure is temporarily moved out to run, so
    /// re-entrant launches and URL relays still observe a live primary.
    primary_pid: Option<ProcessId>,
    process_count: usize,
    launch_count: usize,
    forward_count: usize,
    delivered: Vec<DeepLinkEvent>,
    forwarded: Vec<DeepLinkEvent>,
    next_pid: u64,
}

/// Holds the primary handler while it runs and restores it into the broker on
/// drop, including when the handler unwinds.
struct PrimaryHandlerGuard<'a> {
    state: &'a Rc<RefCell<MockIpcState>>,
    entry: Option<(ProcessId, UrlHandler)>,
}

impl Drop for PrimaryHandlerGuard<'_> {
    fn drop(&mut self) {
        if let Some((pid, handler)) = self.entry.take() {
            let mut state = self.state.borrow_mut();
            // Only restore the handler if the primary that installed it is
            // still alive: dropping the primary from inside its own handler
            // must release the lock instead of resurrecting it.
            if state.primary_pid == Some(pid) {
                state.primary = Some((pid, handler));
            }
        }
    }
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
        self.state.borrow().primary_pid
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
            .field("primary_pid", &state.primary_pid)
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

        let role = if state.primary_pid.is_none() {
            state.primary_pid = Some(pid);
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

    /// Handle or forward one `myapp://` URL. Parsing happens first, so a
    /// rejected URL is never recorded as delivered or forwarded.
    pub fn open_url(&self, url: &str) -> Result<Delivery, DeepLinkError> {
        self.open_url_for_scheme(url, DEFAULT_SCHEME)
    }

    /// Handle or forward one `ame://` URL using [`AME_SCHEME`].
    pub fn open_ame_url(&self, url: &str) -> Result<Delivery, DeepLinkError> {
        self.open_url_for_scheme(url, AME_SCHEME)
    }

    /// Handle or forward a URL validated against `expected_scheme`.
    /// Releases the broker borrow before invoking the primary handler so
    /// re-entrant reads of [`MockIpcBroker`] never panic.
    pub fn open_url_for_scheme(
        &self,
        url: &str,
        expected_scheme: &str,
    ) -> Result<Delivery, DeepLinkError> {
        let link = parse_deep_link_for_scheme(url, expected_scheme)?;
        let event = DeepLinkEvent {
            origin: self.pid,
            link,
        };
        let (delivery, primary_entry) = {
            let mut state = self.broker.state.borrow_mut();
            match self.role {
                LaunchRole::Primary => {
                    state.delivered.push(event.clone());
                    (Delivery::HandledLocally, state.primary.take())
                }
                LaunchRole::Secondary => {
                    if state.primary_pid.is_none() {
                        return Ok(Delivery::NoPrimary);
                    }
                    state.forwarded.push(event.clone());
                    state.delivered.push(event.clone());
                    state.forward_count += 1;
                    (Delivery::ForwardedToPrimary, state.primary.take())
                }
            }
        };
        if let Some(entry) = primary_entry {
            let mut guard = PrimaryHandlerGuard {
                state: &self.broker.state,
                entry: Some(entry),
            };
            if let Some((_, handler)) = guard.entry.as_mut() {
                handler(event);
            }
        }
        Ok(delivery)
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
            if state.primary_pid == Some(self.pid) {
                state.primary_pid = None;
                state.primary = None;
                state.process_count = 0;
            }
        }
    }
}
