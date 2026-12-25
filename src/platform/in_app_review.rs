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
        assert_eq!(
            request_in_app_review(&NoopInAppReviewBackend),
            InAppReviewOutcome::Unsupported
        );
        assert_eq!(
            request_in_app_review(&StubReviewBackend),
            InAppReviewOutcome::Requested
        );
    }
}
