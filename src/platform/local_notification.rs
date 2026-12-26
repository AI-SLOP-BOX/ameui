//! OS local notification contract (`UNUserNotificationCenter` / `NotificationChannel`) (#858).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalNotification {
    pub id: String,
    pub title: String,
    pub body: String,
    pub channel: Option<String>,
}

impl LocalNotification {
    /// Creates a notification with no explicit channel.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: body.into(),
            channel: None,
        }
    }
}

/// Validates that a notification has non-empty `id` and `title`.
pub fn validate_local_notification(notification: &LocalNotification) -> Result<(), String> {
    if notification.id.trim().is_empty() || notification.title.trim().is_empty() {
        return Err("notification id and title must not be empty".to_string());
    }
    Ok(())
}

pub trait LocalNotificationBackend {
    fn send(&self, notification: &LocalNotification) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopLocalNotificationBackend;

impl LocalNotificationBackend for NoopLocalNotificationBackend {
    fn send(&self, _notification: &LocalNotification) -> Result<(), String> {
        Err("local_notification is not connected on this platform".to_string())
    }
}

pub fn send_local_notification_with(
    notification: &LocalNotification,
    backend: &dyn LocalNotificationBackend,
) -> Result<(), String> {
    validate_local_notification(notification)?;
    backend.send(notification)
}

/// Validates and sends a local notification using the default platform backend.
pub fn send_local_notification(notification: &LocalNotification) -> Result<(), String> {
    send_local_notification_with(notification, &NoopLocalNotificationBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Rec(RefCell<Vec<String>>);

    impl LocalNotificationBackend for Rec {
        fn send(&self, n: &LocalNotification) -> Result<(), String> {
            self.0.borrow_mut().push(n.id.clone());
            Ok(())
        }
    }

    #[test]
    fn validates_and_sends_notification() {
        let b = Rec(RefCell::new(Vec::new()));
        let bad = LocalNotification::new("", "Hi", "");
        assert!(send_local_notification_with(&bad, &b).is_err());
        let ok = LocalNotification {
            channel: Some("downloads".into()),
            ..LocalNotification::new("dl-1", "Done", "Download finished")
        };
        assert!(send_local_notification(&ok).is_err());
        send_local_notification_with(&ok, &b).unwrap();
        assert_eq!(b.0.borrow().as_slice(), &["dl-1"]);
    }
}
