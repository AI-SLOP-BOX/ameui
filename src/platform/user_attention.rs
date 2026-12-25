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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct RecordingBackend(Cell<UserAttentionLevel>);

    impl UserAttentionBackend for RecordingBackend {
        fn request_user_attention(
            &self,
            level: UserAttentionLevel,
        ) -> Result<(), UserAttentionError> {
            self.0.set(level);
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
        assert_eq!(
            request_user_attention(&noop, UserAttentionLevel::None),
            Ok(())
        );

        let rec = RecordingBackend(Cell::new(UserAttentionLevel::None));
        request_user_attention(&rec, UserAttentionLevel::Critical).unwrap();
        assert_eq!(rec.0.get(), UserAttentionLevel::Critical);
        assert!(rec.0.get().is_active());
    }
}
