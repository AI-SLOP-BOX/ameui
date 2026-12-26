//! Window user-attention request contract (taskbar flash / Dock bounce).
//!
//! Models cross-platform attention requests corresponding to winit's
//! `Window::request_user_attention` (`Informational`, `Critical`, or clearing
//! the request with `None`).

/// Urgency level for a user-attention request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UserAttentionLevel {
    /// Cancel any active attention request.
    #[default]
    None,
    /// Subtle notification (e.g. single Dock bounce or brief taskbar flash).
    Informational,
    /// Persistent attention request (e.g. repeated Dock bounce or flashing).
    Critical,
}

impl UserAttentionLevel {
    /// Returns `true` when this level actively requests user attention.
    #[must_use]
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }

    /// Returns `true` when this level represents a persistent critical request.
    #[must_use]
    pub const fn is_critical(self) -> bool {
        matches!(self, Self::Critical)
    }
}

/// Errors that can occur when forwarding an attention request to the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserAttentionError {
    /// The platform or backend does not support attention requests.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

/// Host backend contract for requesting user attention on a window.
pub trait UserAttentionBackend {
    /// Requests or clears user attention with the given urgency `level`.
    fn request_user_attention(&self, level: UserAttentionLevel) -> Result<(), UserAttentionError>;
}

/// Default no-op backend returning `Unsupported` for active requests.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopUserAttentionBackend;

impl UserAttentionBackend for NoopUserAttentionBackend {
    fn request_user_attention(&self, level: UserAttentionLevel) -> Result<(), UserAttentionError> {
        if level.is_active() {
            Err(UserAttentionError::Unsupported)
        } else {
            Ok(())
        }
    }
}

/// Dispatches a user-attention request through `backend`.
pub fn request_user_attention(
    backend: &dyn UserAttentionBackend,
    level: UserAttentionLevel,
) -> Result<(), UserAttentionError> {
    backend.request_user_attention(level)
}

/// Cancels any active user-attention request through `backend`.
pub fn cancel_user_attention(backend: &dyn UserAttentionBackend) -> Result<(), UserAttentionError> {
    backend.request_user_attention(UserAttentionLevel::None)
}

/// Deduplicating tracker that forwards attention requests only on level changes.
#[derive(Clone, Copy, Debug, Default)]
pub struct UserAttentionTracker {
    current: UserAttentionLevel,
}

impl UserAttentionTracker {
    /// Creates a new tracker initialized to `UserAttentionLevel::None`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            current: UserAttentionLevel::None,
        }
    }

    /// Returns the last applied attention level.
    #[must_use]
    pub const fn current(&self) -> UserAttentionLevel {
        self.current
    }

    /// Requests `level` only when it differs from the tracked state.
    pub fn request(
        &mut self,
        backend: &dyn UserAttentionBackend,
        level: UserAttentionLevel,
    ) -> Result<bool, UserAttentionError> {
        if self.current == level {
            return Ok(false);
        }
        backend.request_user_attention(level)?;
        self.current = level;
        Ok(true)
    }

    /// Clears any active attention request.
    pub fn clear(
        &mut self,
        backend: &dyn UserAttentionBackend,
    ) -> Result<bool, UserAttentionError> {
        self.request(backend, UserAttentionLevel::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingBackend {
        last: Cell<UserAttentionLevel>,
        calls: Cell<usize>,
    }

    impl UserAttentionBackend for RecordingBackend {
        fn request_user_attention(
            &self,
            level: UserAttentionLevel,
        ) -> Result<(), UserAttentionError> {
            self.last.set(level);
            self.calls.set(self.calls.get() + 1);
            Ok(())
        }
    }

    #[test]
    fn dispatches_and_clears_attention_requests() {
        let noop = NoopUserAttentionBackend;
        assert_eq!(
            request_user_attention(&noop, UserAttentionLevel::Informational),
            Err(UserAttentionError::Unsupported)
        );
        assert_eq!(cancel_user_attention(&noop), Ok(()));

        let rec = RecordingBackend {
            last: Cell::new(UserAttentionLevel::None),
            calls: Cell::new(0),
        };
        let mut tracker = UserAttentionTracker::new();
        assert_eq!(
            tracker.request(&rec, UserAttentionLevel::Critical),
            Ok(true)
        );
        assert_eq!(
            tracker.request(&rec, UserAttentionLevel::Critical),
            Ok(false)
        );
        assert_eq!(rec.calls.get(), 1);
        assert_eq!(tracker.current(), UserAttentionLevel::Critical);
        assert!(tracker.current().is_active());
        assert!(tracker.current().is_critical());
        assert_eq!(tracker.clear(&rec), Ok(true));
        assert_eq!(rec.last.get(), UserAttentionLevel::None);
    }
}
