//! OS local notification contract (`UNUserNotificationCenter` / `NotificationChannel`) (#858).

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalNotification {
    pub id: String,
    pub title: String,
    pub body: String,
    pub channel: Option<String>,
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
    if notification.id.trim().is_empty() || notification.title.trim().is_empty() {
        return Err("notification id and title must not be empty".to_string());
    }
    backend.send(notification)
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
        let bad = LocalNotification {
            id: "".into(),
            title: "Hi".into(),
            body: "".into(),
            channel: None,
        };
        assert!(send_local_notification_with(&bad, &b).is_err());
        let ok = LocalNotification {
            id: "dl-1".into(),
            title: "Done".into(),
            body: "Download finished".into(),
            channel: Some("downloads".into()),
        };
        send_local_notification_with(&ok, &b).unwrap();
        assert_eq!(b.0.borrow().as_slice(), &["dl-1"]);
    }
}
