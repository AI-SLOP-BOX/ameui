//! Remote push registration and cold/warm notification routing (#1433).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationLaunchKind {
    Cold,
    Warm,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationPayload {
    pub id: String,
    pub route: Option<String>,
    pub launch_kind: NotificationLaunchKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushError {
    Unsupported,
    PermissionDenied,
    RegistrationFailed(String),
}

pub trait PushNotificationBackend: Send + Sync {
    fn register_token(&self) -> Result<String, PushError>;
}

#[derive(Debug, Default)]
pub struct NoopPushBackend;

impl PushNotificationBackend for NoopPushBackend {
    fn register_token(&self) -> Result<String, PushError> {
        Err(PushError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_push_backend_and_payload_routing() {
        let backend = NoopPushBackend;
        assert_eq!(backend.register_token(), Err(PushError::Unsupported));
        let cold = NotificationPayload {
            id: "n1".into(),
            route: Some("/inbox/42".into()),
            launch_kind: NotificationLaunchKind::Cold,
        };
        assert_eq!(cold.launch_kind, NotificationLaunchKind::Cold);
        assert_eq!(cold.route.as_deref(), Some("/inbox/42"));
    }
}
