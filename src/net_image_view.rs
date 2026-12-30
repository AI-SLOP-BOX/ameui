//! REQ-558: connect `net_image` loader states to a View-facing image display.
//!
//! [`crate::net_image::NetImageLoader`] already owns the fetch/cache state machine, but
//! its [`crate::net_image::NetImageDisplay`] only distinguishes "placeholder" from
//! "ready": a failed fetch is indistinguishable from a not-yet-loaded one, so a
//! View has nothing to render as a retry affordance. This module is the pure
//! projection layer that closes that gap:
//!
//! * [`ImageViewState`] — the four states a View can actually paint:
//!   [`Placeholder`](ImageViewState::Placeholder),
//!   [`Loading`](ImageViewState::Loading),
//!   [`Ready`](ImageViewState::Ready) and
//!   [`Failed`](ImageViewState::Failed) (the last one carries a reason and a
//!   [`RetryId`] the View can turn into a retry action).
//! * [`NetImageViewBridge`] — wraps a `NetImageLoader<F>` for one URL and
//!   translates its load/finish outcomes into those view states. `load()`
//!   starts a fetch, `tick()` completes the in-flight one, `display_state()`
//!   is what the View reads, and `retry()` consumes the failed state's retry
//!   token and starts a fresh load.
//!
//! The discriminating pins prove both halves of the completion condition:
//! a fetch completion flips the displayed state to `Ready` with the fetched
//! bytes, and a fetch failure exposes a retry action token that `retry()`
//! consumes to go back to `Loading`. Removing the ready/failed translations or
//! the retry-token handoff fails those pins.
//!
//! HONEST SCOPE / RESIDUAL: this is a pure state bridge, not a renderer. There
//! is no real `View` variant, Vello paint path or `.ame` DSL binding here, and
//! no sockets/threads/clock are touched — the wrapped fetcher is the same
//! deterministic [`MockHttp`](crate::net_image::MockHttp) (or any host `NetFetcher`)
//! the loader uses. Host wiring of [`ImageViewState`] into an actual image View
//! and its retry button is still pending.

use crate::net_image::{
    FinishOutcome, LoadOutcome, MockHttp, NetFetchError, NetFetcher, NetImageDisplay,
    NetImageError, NetImageLoader, RequestId,
};

/// Opaque token identifying one retry action exposed by a failed view state.
/// Tokens are monotonic and never reused within a bridge, so a stale retry
/// action can never be mistaken for a fresh one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RetryId(u64);

impl RetryId {
    fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// Raw numeric value, useful for host event payloads and test pins.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for RetryId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "retry-{}", self.0)
    }
}

/// Why a View cannot display the image yet. This is the view-facing counterpart
/// of the loader's fetch error, widened with URL validation failures so a View
/// has a reason for every non-paint state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewFailure {
    /// The fetcher had no response for the URL (`NetFetchError::NoResponse`).
    NoResponse,
    /// The fetcher reported a transport-level failure.
    Transport,
    /// The URL was rejected before any fetch could start.
    InvalidUrl(String),
}

impl From<NetFetchError> for ViewFailure {
    fn from(error: NetFetchError) -> Self {
        match error {
            NetFetchError::NoResponse => Self::NoResponse,
            NetFetchError::Transport => Self::Transport,
        }
    }
}

impl From<NetImageError> for ViewFailure {
    fn from(error: NetImageError) -> Self {
        match error {
            // Oversized payloads are a transport-level failure in the loader
            // (`finish` reports `NetFetchError::Transport`), so the view
            // failure matches that classification.
            NetImageError::PayloadTooLarge(_) => Self::Transport,
            other => Self::InvalidUrl(other.to_string()),
        }
    }
}

impl std::fmt::Display for ViewFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoResponse => write!(formatter, "no image response"),
            Self::Transport => write!(formatter, "image transport failure"),
            Self::InvalidUrl(url) => write!(formatter, "invalid image URL: {url}"),
        }
    }
}

/// What a host paints for one network-image View slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageViewState {
    /// Nothing has been requested yet: paint the static placeholder.
    Placeholder,
    /// A request is in flight: paint the placeholder/progress treatment.
    Loading { request: RequestId },
    /// Fetch (or cache hit) completed: paint these bytes now.
    Ready(Vec<u8>),
    /// The load failed: paint an error treatment plus a retry action bearing
    /// `retry_id`. [`NetImageViewBridge::retry`] consumes that token.
    Failed {
        reason: ViewFailure,
        retry_id: RetryId,
    },
}

impl ImageViewState {
    /// The retry action token, present only in the `Failed` state.
    pub fn retry_action(&self) -> Option<RetryId> {
        match self {
            Self::Failed { retry_id, .. } => Some(*retry_id),
            _ => None,
        }
    }

    /// Bytes available for painting, if this state is `Ready`.
    pub fn ready_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Ready(bytes) => Some(bytes.as_slice()),
            _ => None,
        }
    }
}

/// Projects a `NetImageLoader<F>` for a single URL into an [`ImageViewState`].
/// All transitions are explicit and synchronous, so pins are deterministic.
pub struct NetImageViewBridge<F: NetFetcher> {
    loader: NetImageLoader<F>,
    url: String,
    state: ImageViewState,
    /// Loader request the current `Loading`/`Ready`/`Failed` state belongs to.
    active: Option<RequestId>,
    next_retry: u64,
}

impl NetImageViewBridge<MockHttp> {
    /// Convenience constructor for tests and mock-backed hosts.
    pub fn with_mock(url: impl Into<String>, mock: MockHttp) -> Self {
        Self::new(url, mock)
    }
}

impl<F: NetFetcher> NetImageViewBridge<F> {
    /// Creates a bridge in the `Placeholder` state. No fetch is started until
    /// [`load`](Self::load) is called, so the placeholder -> ready transition
    /// is observable by the host and by pins.
    pub fn new(url: impl Into<String>, fetcher: F) -> Self {
        Self {
            loader: NetImageLoader::new(fetcher),
            url: url.into(),
            state: ImageViewState::Placeholder,
            active: None,
            next_retry: 1,
        }
    }

    /// The URL this view slot is bound to.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Read-only access to the wrapped loader (for host inspection).
    pub fn loader(&self) -> &NetImageLoader<F> {
        &self.loader
    }

    /// Mutable access to the wrapped loader, e.g. to script a mock between a
    /// failure and a retry.
    pub fn loader_mut(&mut self) -> &mut NetImageLoader<F> {
        &mut self.loader
    }

    /// The state a View should currently display.
    pub fn display_state(&self) -> &ImageViewState {
        &self.state
    }

    /// The retry action currently exposed to a View, if the state is `Failed`.
    pub fn retry_action(&self) -> Option<RetryId> {
        self.state.retry_action()
    }

    /// Starts a load for the bound URL. A cache hit jumps straight to `Ready`;
    /// otherwise the state becomes `Loading`. A rejected URL becomes `Failed`
    /// with a retry token. Returns the loader request id when one was issued.
    pub fn load(&mut self) -> Option<RequestId> {
        match self.loader.load(self.url.clone()) {
            Ok(LoadOutcome::Ready(id)) => {
                self.state = ImageViewState::Ready(self.ready_bytes());
                self.active = Some(id);
                Some(id)
            }
            Ok(LoadOutcome::Pending(id)) => {
                self.state = ImageViewState::Loading { request: id };
                self.active = Some(id);
                Some(id)
            }
            Err(error) => {
                self.state = ImageViewState::Failed {
                    reason: error.into(),
                    retry_id: self.issue_retry(),
                };
                self.active = None;
                None
            }
        }
    }

    /// Drives the in-flight request one step: completes it into `Ready` when
    /// the fetcher has bytes, or into `Failed` (with a retry token) when it has
    /// none. Returns `false` when there was nothing in flight to drive.
    pub fn tick(&mut self) -> bool {
        let Some(id) = self.active else {
            return false;
        };
        if !matches!(self.state, ImageViewState::Loading { .. }) {
            return false;
        }
        match self.loader.finish(id) {
            FinishOutcome::Ready(_) => {
                self.state = ImageViewState::Ready(self.ready_bytes());
                true
            }
            FinishOutcome::Failed(error) => {
                self.state = ImageViewState::Failed {
                    reason: error.into(),
                    retry_id: self.issue_retry(),
                };
                true
            }
            FinishOutcome::Cancelled | FinishOutcome::Unknown => false,
        }
    }

    /// Host-injected fetch failure (e.g. a transport error reported by an OS
    /// callback) for the in-flight request. Mirrors `tick`'s failure branch so
    /// both failure paths expose the same retry state.
    pub fn fail_in_flight(&mut self, error: NetFetchError) -> bool {
        let Some(id) = self.active else {
            return false;
        };
        if !matches!(self.state, ImageViewState::Loading { .. }) {
            return false;
        }
        if self.loader.fail(id, error) == FinishOutcome::Failed(error) {
            self.state = ImageViewState::Failed {
                reason: error.into(),
                retry_id: self.issue_retry(),
            };
            true
        } else {
            false
        }
    }

    /// Consumes the `Failed` state's retry token and starts a fresh load,
    /// returning the new request id. A no-op (returning `None`) outside `Failed`.
    pub fn retry(&mut self) -> Option<RequestId> {
        self.retry_action()?;
        self.load()
    }

    fn ready_bytes(&self) -> Vec<u8> {
        match self.loader.display(&self.url) {
            NetImageDisplay::Ready(bytes) => bytes.to_vec(),
            NetImageDisplay::Placeholder => Vec::new(),
        }
    }

    fn issue_retry(&mut self) -> RetryId {
        let id = RetryId::new(self.next_retry);
        self.next_retry = self.next_retry.saturating_add(1);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "https://images.test/a.png";
    const B: &str = "https://images.test/b.png";

    fn mock_serving(url: &str, bytes: &[u8]) -> MockHttp {
        let mut mock = MockHttp::new();
        mock.serve(url, bytes.to_vec());
        mock
    }

    /// Discriminating pin for the completion condition: a slot starts on the
    /// placeholder, a fetch completion switches the displayed state to `Ready`
    /// with exactly the fetched bytes, and a second tick cannot re-deliver.
    /// Deleting the `FinishOutcome::Ready` -> `ImageViewState::Ready` branch
    /// fails this pin.
    #[test]
    fn fetch_completion_switches_displayed_state_to_ready() {
        let mut view = NetImageViewBridge::with_mock(A, mock_serving(A, &[9, 8, 7]));
        assert_eq!(view.display_state(), &ImageViewState::Placeholder);
        assert_eq!(view.retry_action(), None);

        let id = view.load().expect("valid https URL starts a load");
        assert_eq!(
            view.display_state(),
            &ImageViewState::Loading { request: id }
        );

        assert!(view.tick(), "the in-flight fetch completes");
        assert_eq!(view.display_state(), &ImageViewState::Ready(vec![9, 8, 7]));
        assert_eq!(view.display_state().ready_bytes(), Some(&[9, 8, 7][..]));
        assert_eq!(view.loader().display(A), NetImageDisplay::Ready(&[9, 8, 7]));
        assert!(!view.tick(), "a completed request is not delivered twice");
        assert_eq!(view.display_state(), &ImageViewState::Ready(vec![9, 8, 7]));
    }

    /// Discriminating pin for the retry half: a failed fetch exposes a retry
    /// action token, `retry()` consumes it and goes back to `Loading`, and a
    /// later successful completion of the retried load reaches `Ready`. Removing
    /// the `Failed` translation or the token handoff fails a distinct assertion.
    #[test]
    fn fetch_failure_exposes_retry_action_and_retry_recovers() {
        // No scripted response: `finish` reports `NoResponse` (a real fetch
        // failure), which must surface as a retryable view state.
        let mut view = NetImageViewBridge::with_mock(A, MockHttp::new());
        view.load().expect("load starts even without a response");

        assert!(view.tick(), "the fetch completes (with a failure)");
        let retry_id = match view.display_state() {
            ImageViewState::Failed { reason, retry_id } => {
                assert_eq!(reason, &ViewFailure::NoResponse);
                *retry_id
            }
            other => panic!("failed fetch must expose a Failed state, got {other:?}"),
        };
        assert_eq!(view.retry_action(), Some(retry_id));
        assert_eq!(view.display_state().ready_bytes(), None);

        // Script bytes for the retry, then consume the exposed token.
        view.loader_mut().fetcher_mut().serve(A, vec![4, 5, 6]);
        let retried = view.retry().expect("Failed exposes a retry action");
        assert_ne!(retried.get(), 0);
        assert_eq!(
            view.display_state(),
            &ImageViewState::Loading { request: retried }
        );
        assert_eq!(view.retry_action(), None, "the token is consumed by retry");
        assert_eq!(view.retry(), None, "a second retry is a no-op");

        assert!(view.tick());
        assert_eq!(view.display_state(), &ImageViewState::Ready(vec![4, 5, 6]));
    }

    /// A host-injected transport error produces the same retryable state and
    /// preserves the exact reason, keeping the two failure paths consistent.
    #[test]
    fn injected_transport_failure_keeps_reason_and_retry_token() {
        let mut view = NetImageViewBridge::with_mock(B, mock_serving(B, &[1]));
        view.load().unwrap();
        assert!(view.fail_in_flight(NetFetchError::Transport));
        match view.display_state() {
            ImageViewState::Failed { reason, retry_id } => {
                assert_eq!(reason, &ViewFailure::Transport);
                assert_eq!(view.retry_action(), Some(*retry_id));
            }
            other => panic!("transport failure must be Failed, got {other:?}"),
        }
        assert!(
            !view.fail_in_flight(NetFetchError::Transport),
            "no in-flight load"
        );
    }

    /// A rejected URL never starts a loader request but still leaves a View with
    /// a retryable failure, so the View cannot hang on a permanent placeholder.
    #[test]
    fn invalid_url_is_retryable_failure_not_placeholder() {
        let mut view = NetImageViewBridge::with_mock("http://images.test/a.png", MockHttp::new());
        assert_eq!(view.load(), None);
        match view.display_state() {
            ImageViewState::Failed { reason, retry_id } => {
                assert!(matches!(reason, ViewFailure::InvalidUrl(_)));
                assert!(view.retry_action().is_some());
                let _ = retry_id;
            }
            other => panic!("invalid URL must be Failed, got {other:?}"),
        }
        assert_eq!(view.active, None);
    }

    /// Retry ids are monotonic within a bridge, so a stale retry action can
    /// never be confused with the freshly exposed one.
    #[test]
    fn retry_ids_are_distinct_across_failures() {
        let mut view = NetImageViewBridge::with_mock(A, MockHttp::new());
        view.load().unwrap();
        view.tick();
        let first = view.retry_action().expect("first failure exposes retry");
        view.retry().unwrap();
        view.tick();
        let second = view.retry_action().expect("second failure exposes retry");
        assert_ne!(first, second);
        assert!(second.get() > first.get());
    }
}
