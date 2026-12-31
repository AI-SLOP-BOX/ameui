//! Best-effort mobile in-app review prompt hook.
//!
//! - iOS: native `SKStoreReviewController` (`requestReviewInScene:` on iOS 14+,
//!   `requestReview` fallback) guarded by the main thread.
//! - Android: register the reference Play In-App Review adapter
//!   (`kotlin/mobile/ame/AmeInAppReview.kt`) with
//!   [`set_in_app_review_host_backend`].
//! - No-op (`Unsupported`) on desktop and web platforms.

use std::sync::{Arc, RwLock};

/// Outcome of requesting an in-app review prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InAppReviewOutcome {
    /// The request was forwarded to the host review API (display is OS-controlled).
    Requested,
    /// In-app review prompts are unsupported on the current platform.
    Unsupported,
}

impl InAppReviewOutcome {
    /// Returns `true` when the request was forwarded to the host OS review API.
    #[must_use]
    pub const fn was_requested(self) -> bool {
        matches!(self, Self::Requested)
    }

    /// Returns `true` when in-app review prompts are unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Host backend contract for triggering an OS in-app review prompt.
pub trait InAppReviewBackend {
    /// Requests the host OS to present a review prompt when allowed.
    fn request_review(&self) -> InAppReviewOutcome;
}

/// Default no-op backend for desktop/web platforms.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopInAppReviewBackend;

impl InAppReviewBackend for NoopInAppReviewBackend {
    fn request_review(&self) -> InAppReviewOutcome {
        InAppReviewOutcome::Unsupported
    }
}

type HostReviewBackend = Arc<dyn InAppReviewBackend + Send + Sync>;

static REVIEW_HOST_BACKEND: RwLock<Option<HostReviewBackend>> = RwLock::new(None);

/// Registers a platform review host bridge (`SKStoreReviewController` /
/// Play In-App Review `ReviewManager`).
pub fn set_in_app_review_host_backend(backend: HostReviewBackend) {
    if let Ok(mut guard) = REVIEW_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered host review bridge.
pub fn clear_in_app_review_host_backend() {
    if let Ok(mut guard) = REVIEW_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered host review bridge, if any.
#[must_use]
pub fn in_app_review_host_backend() -> Option<HostReviewBackend> {
    REVIEW_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns `true` when the target supports a native in-app review prompt.
#[must_use]
pub const fn in_app_review_platform_supported() -> bool {
    cfg!(any(target_os = "ios", target_os = "android"))
}

/// Native in-app review backend delegating to a registered host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeInAppReviewBackend;

impl InAppReviewBackend for NativeInAppReviewBackend {
    fn request_review(&self) -> InAppReviewOutcome {
        #[cfg(target_os = "ios")]
        {
            if crate::platform::device_sensors::mobile_ios::review::request_review() {
                return InAppReviewOutcome::Requested;
            }
        }
        match in_app_review_host_backend() {
            Some(host) => host.request_review(),
            None => InAppReviewOutcome::Unsupported,
        }
    }
}

/// Invokes `request_review()` on the provided backend.
#[must_use]
pub fn request_in_app_review(backend: &dyn InAppReviewBackend) -> InAppReviewOutcome {
    backend.request_review()
}

/// Requests an in-app review through the platform host bridge.
#[must_use]
pub fn request_native_in_app_review() -> InAppReviewOutcome {
    request_in_app_review(&NativeInAppReviewBackend)
}

/// Simple once-per-threshold gate to avoid over-prompting users for reviews.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewPromptGate {
    min_events: u32,
    event_count: u32,
    requested: bool,
}

impl ReviewPromptGate {
    /// Creates a gate that triggers at most once after `min_events` recorded actions.
    #[must_use]
    pub const fn new(min_events: u32) -> Self {
        Self {
            min_events,
            event_count: 0,
            requested: false,
        }
    }

    /// Records a positive user action and requests review once the threshold is reached.
    pub fn record_event_and_maybe_request(
        &mut self,
        backend: &dyn InAppReviewBackend,
    ) -> Option<InAppReviewOutcome> {
        self.event_count = self.event_count.saturating_add(1);
        if self.requested || self.event_count < self.min_events {
            return None;
        }
        self.requested = true;
        Some(request_in_app_review(backend))
    }

    /// Returns `true` if a review prompt has already been attempted by this gate.
    #[must_use]
    pub const fn has_requested(&self) -> bool {
        self.requested
    }
}

/// Time- and count-based rate limiter for OS review prompts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReviewPromptLimiter {
    min_interval_ms: u64,
    max_requests: u32,
    requests: u32,
    last_request_ms: Option<u64>,
}

impl ReviewPromptLimiter {
    /// Creates a limiter allowing at most `max_requests` prompts spaced by
    /// `min_interval_ms`.
    #[must_use]
    pub const fn new(min_interval_ms: u64, max_requests: u32) -> Self {
        Self {
            min_interval_ms,
            max_requests,
            requests: 0,
            last_request_ms: None,
        }
    }

    /// Returns `true` when another prompt is not allowed at `now_ms`.
    #[must_use]
    pub fn is_throttled(&self, now_ms: u64) -> bool {
        if self.requests >= self.max_requests {
            return true;
        }
        self.last_request_ms
            .is_some_and(|last| now_ms < last.saturating_add(self.min_interval_ms))
    }

    /// Requests a review unless throttled, returning `None` when throttled.
    pub fn try_request(
        &mut self,
        now_ms: u64,
        backend: &dyn InAppReviewBackend,
    ) -> Option<InAppReviewOutcome> {
        if self.is_throttled(now_ms) {
            return None;
        }
        self.requests = self.requests.saturating_add(1);
        self.last_request_ms = Some(now_ms);
        Some(request_in_app_review(backend))
    }

    /// Number of prompts actually attempted.
    #[must_use]
    pub const fn request_count(&self) -> u32 {
        self.requests
    }

    /// Timestamp of the last attempted prompt, if any.
    #[must_use]
    pub const fn last_request_ms(&self) -> Option<u64> {
        self.last_request_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static HOST_LOCK: Mutex<()> = Mutex::new(());

    struct StubReviewBackend;

    impl InAppReviewBackend for StubReviewBackend {
        fn request_review(&self) -> InAppReviewOutcome {
            InAppReviewOutcome::Requested
        }
    }

    struct CountingReviewBackend(AtomicUsize);

    impl InAppReviewBackend for CountingReviewBackend {
        fn request_review(&self) -> InAppReviewOutcome {
            self.0.fetch_add(1, Ordering::SeqCst);
            InAppReviewOutcome::Requested
        }
    }

    #[test]
    fn dispatches_review_request_and_noops_by_default() {
        let noop = request_in_app_review(&NoopInAppReviewBackend);
        assert!(noop.is_unsupported());
        assert!(!noop.was_requested());

        let ok = request_in_app_review(&StubReviewBackend);
        assert!(ok.was_requested());
        assert!(!ok.is_unsupported());
    }

    #[test]
    fn gate_requests_review_once_after_threshold() {
        let mut gate = ReviewPromptGate::new(2);
        assert_eq!(
            gate.record_event_and_maybe_request(&StubReviewBackend),
            None
        );
        assert!(!gate.has_requested());
        assert_eq!(
            gate.record_event_and_maybe_request(&StubReviewBackend),
            Some(InAppReviewOutcome::Requested)
        );
        assert!(gate.has_requested());
        assert_eq!(
            gate.record_event_and_maybe_request(&StubReviewBackend),
            None
        );
    }

    #[test]
    fn limiter_throttles_by_interval_and_max_requests() {
        let backend = CountingReviewBackend(AtomicUsize::new(0));
        let mut limiter = ReviewPromptLimiter::new(1_000, 2);
        assert!(!limiter.is_throttled(0));
        assert_eq!(
            limiter.try_request(0, &backend),
            Some(InAppReviewOutcome::Requested)
        );
        assert!(limiter.is_throttled(999));
        assert_eq!(limiter.try_request(500, &backend), None);
        assert_eq!(
            limiter.try_request(1_000, &backend),
            Some(InAppReviewOutcome::Requested)
        );
        assert_eq!(limiter.try_request(10_000, &backend), None);
        assert_eq!(limiter.request_count(), 2);
        assert_eq!(limiter.last_request_ms(), Some(1_000));
        assert_eq!(backend.0.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn unsupported_platform_outcome_is_reported_through_limiter() {
        let mut limiter = ReviewPromptLimiter::new(0, 1);
        assert_eq!(
            limiter.try_request(0, &NoopInAppReviewBackend),
            Some(InAppReviewOutcome::Unsupported)
        );
        assert_eq!(limiter.try_request(1, &NoopInAppReviewBackend), None);
    }

    #[test]
    fn host_bridge_routes_review_request_and_falls_back() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_in_app_review_host_backend();
        assert_eq!(
            request_native_in_app_review(),
            InAppReviewOutcome::Unsupported
        );

        let backend = Arc::new(StubReviewBackend);
        set_in_app_review_host_backend(Arc::clone(&backend) as HostReviewBackend);
        assert_eq!(
            request_native_in_app_review(),
            InAppReviewOutcome::Requested
        );
        let mut limiter = ReviewPromptLimiter::new(100, 2);
        assert_eq!(
            limiter.try_request(10, &NativeInAppReviewBackend),
            Some(InAppReviewOutcome::Requested)
        );
        clear_in_app_review_host_backend();
        assert_eq!(
            request_native_in_app_review(),
            InAppReviewOutcome::Unsupported
        );
    }
}
