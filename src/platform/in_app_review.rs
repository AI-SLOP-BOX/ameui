//! Best-effort mobile in-app review prompt hook.
//!
//! Covers iOS `SKStoreReviewController` and Android Play In-App Review API.
//! No-op on desktop and web platforms.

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

/// Invokes `request_review()` on the provided backend.
#[must_use]
pub fn request_in_app_review(backend: &dyn InAppReviewBackend) -> InAppReviewOutcome {
    backend.request_review()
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

#[cfg(test)]
mod tests {
    use super::*;

    struct StubReviewBackend;

    impl InAppReviewBackend for StubReviewBackend {
        fn request_review(&self) -> InAppReviewOutcome {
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
}
