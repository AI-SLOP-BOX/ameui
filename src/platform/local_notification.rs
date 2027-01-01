//! OS local notification contract (`UNUserNotificationCenter` / `NotificationChannel`) (#858).

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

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

    /// Assigns an OS notification channel (Android channel id or a routing hint).
    #[must_use]
    pub fn with_channel(mut self, channel: impl Into<String>) -> Self {
        self.channel = Some(channel.into());
        self
    }
}

/// Validates that a notification has non-empty `id` and `title`.
pub fn validate_local_notification(notification: &LocalNotification) -> Result<(), String> {
    if notification.id.trim().is_empty() || notification.title.trim().is_empty() {
        return Err("notification id and title must not be empty".to_string());
    }
    Ok(())
}

/// OS notification authorization state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalNotificationPermission {
    NotDetermined,
    Granted,
    Denied,
}

impl LocalNotificationPermission {
    /// Returns `true` only when the OS granted notification delivery.
    #[must_use]
    pub fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }
}

impl From<LocalNotificationPermission> for crate::window_lifecycle::NotificationPermission {
    fn from(permission: LocalNotificationPermission) -> Self {
        match permission {
            LocalNotificationPermission::Granted => Self::Granted,
            LocalNotificationPermission::NotDetermined | LocalNotificationPermission::Denied => {
                Self::Denied
            }
        }
    }
}

/// State transitions emitted by [`LocalNotificationManager`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalNotificationEvent {
    /// Permission was requested or updated from an OS callback.
    PermissionChanged(LocalNotificationPermission),
    /// A new notification was handed to the OS backend.
    Delivered { id: String },
    /// A notification with the same id replaced a previously delivered one.
    Replaced { id: String },
    /// A delivered notification was cancelled or dismissed.
    Cancelled { id: String },
    /// A backend call failed.
    Failed { id: String, reason: String },
}

pub trait LocalNotificationBackend: Send + Sync {
    fn send(&self, notification: &LocalNotification) -> Result<(), String>;

    /// Requests OS permission. Backends without a prompt report their state.
    fn request_permission(&self) -> LocalNotificationPermission {
        LocalNotificationPermission::Denied
    }

    /// Reads current authorization without prompting.
    fn permission(&self) -> LocalNotificationPermission {
        LocalNotificationPermission::NotDetermined
    }

    /// Cancels a delivered notification by id.
    fn cancel(&self, id: &str) -> Result<(), String> {
        let _ = id;
        Err("notification cancellation is not supported by this backend".to_string())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopLocalNotificationBackend;

impl LocalNotificationBackend for NoopLocalNotificationBackend {
    fn send(&self, _notification: &LocalNotification) -> Result<(), String> {
        Err("local_notification is not connected on this platform".to_string())
    }
}

/// Native local notification backend using `osascript` (macOS), the WinRT
/// toast API through PowerShell (Windows), and `notify-send` (Linux).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeLocalNotificationBackend;

impl LocalNotificationBackend for NativeLocalNotificationBackend {
    fn send(&self, notification: &LocalNotification) -> Result<(), String> {
        validate_local_notification(notification)?;
        send_native(notification)
    }

    fn request_permission(&self) -> LocalNotificationPermission {
        native_request_permission()
    }

    fn permission(&self) -> LocalNotificationPermission {
        native_permission()
    }

    fn cancel(&self, id: &str) -> Result<(), String> {
        cancel_native(id)
    }
}

static LOCAL_NOTIFICATION_BACKEND: RwLock<Option<Arc<dyn LocalNotificationBackend>>> =
    RwLock::new(None);

/// Registers a host-provided notification backend (used on mobile and embedded hosts).
pub fn set_local_notification_backend(backend: Arc<dyn LocalNotificationBackend>) {
    if let Ok(mut guard) = LOCAL_NOTIFICATION_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any host-registered notification backend.
pub fn clear_local_notification_backend() {
    if let Ok(mut guard) = LOCAL_NOTIFICATION_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered host backend, or the native desktop backend.
#[must_use]
pub fn default_local_notification_backend() -> Arc<dyn LocalNotificationBackend> {
    if let Some(backend) = LOCAL_NOTIFICATION_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
    {
        return backend;
    }
    Arc::new(NativeLocalNotificationBackend)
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
    let backend = default_local_notification_backend();
    send_local_notification_with(notification, backend.as_ref())
}

/// Permission-aware notification dispatcher with delivery/replacement/cancel
/// tracking and callback event history.
pub struct LocalNotificationManager {
    backend: Arc<dyn LocalNotificationBackend>,
    permission: LocalNotificationPermission,
    delivered: BTreeMap<String, LocalNotification>,
    events: Vec<LocalNotificationEvent>,
}

impl LocalNotificationManager {
    /// Creates a manager using the default platform backend.
    #[must_use]
    pub fn new() -> Self {
        Self::with_backend(default_local_notification_backend())
    }

    /// Creates a manager backed by `backend`.
    #[must_use]
    pub fn with_backend(backend: Arc<dyn LocalNotificationBackend>) -> Self {
        let permission = backend.permission();
        Self {
            backend,
            permission,
            delivered: BTreeMap::new(),
            events: Vec::new(),
        }
    }

    /// Current permission state.
    #[must_use]
    pub fn permission(&self) -> LocalNotificationPermission {
        self.permission
    }

    /// Notifications currently handed to the OS, ordered by id.
    #[must_use]
    pub fn delivered(&self) -> Vec<&LocalNotification> {
        self.delivered.values().collect()
    }

    /// Returns `true` when a notification with `id` is currently delivered.
    #[must_use]
    pub fn is_delivered(&self, id: &str) -> bool {
        self.delivered.contains_key(id)
    }

    /// Recorded state transitions and callback outcomes.
    #[must_use]
    pub fn events(&self) -> &[LocalNotificationEvent] {
        &self.events
    }

    /// Drains the recorded state transitions.
    pub fn take_events(&mut self) -> Vec<LocalNotificationEvent> {
        std::mem::take(&mut self.events)
    }

    /// Asks the backend to request permission and records the transition.
    pub fn request_permission(&mut self) -> LocalNotificationPermission {
        let result = self.backend.request_permission();
        self.apply_permission_result(result)
    }

    /// Applies an asynchronous permission callback from the OS.
    pub fn apply_permission_result(
        &mut self,
        permission: LocalNotificationPermission,
    ) -> LocalNotificationPermission {
        self.permission = permission;
        self.events
            .push(LocalNotificationEvent::PermissionChanged(permission));
        permission
    }

    /// Sends a notification when permission allows it. Returns `true` when an
    /// existing notification with the same id was replaced.
    pub fn send(&mut self, notification: LocalNotification) -> Result<bool, String> {
        validate_local_notification(&notification)?;
        match self.permission {
            LocalNotificationPermission::Granted => {}
            LocalNotificationPermission::Denied => {
                self.events.push(LocalNotificationEvent::Failed {
                    id: notification.id.clone(),
                    reason: "local notification permission was denied".to_string(),
                });
                return Err("local notification permission was denied".to_string());
            }
            LocalNotificationPermission::NotDetermined => {
                if !self.request_permission().is_granted() {
                    self.events.push(LocalNotificationEvent::Failed {
                        id: notification.id.clone(),
                        reason: "local notification permission was denied".to_string(),
                    });
                    return Err("local notification permission was denied".to_string());
                }
            }
        }
        let replaced = self.delivered.contains_key(&notification.id);
        if let Err(reason) = self.backend.send(&notification) {
            self.events.push(LocalNotificationEvent::Failed {
                id: notification.id.clone(),
                reason: reason.clone(),
            });
            return Err(reason);
        }
        let id = notification.id.clone();
        self.delivered.insert(id.clone(), notification);
        self.events.push(if replaced {
            LocalNotificationEvent::Replaced { id }
        } else {
            LocalNotificationEvent::Delivered { id }
        });
        Ok(replaced)
    }

    /// Cancels a delivered notification. Returns `true` if it was tracked.
    pub fn cancel(&mut self, id: &str) -> Result<bool, String> {
        if !self.delivered.contains_key(id) {
            return Ok(false);
        }
        if let Err(reason) = self.backend.cancel(id) {
            self.events.push(LocalNotificationEvent::Failed {
                id: id.to_string(),
                reason: reason.clone(),
            });
            return Err(reason);
        }
        self.delivered.remove(id);
        self.events
            .push(LocalNotificationEvent::Cancelled { id: id.to_string() });
        Ok(true)
    }

    /// Handles an OS dismiss/click callback, removing the delivered record.
    pub fn handle_dismiss(&mut self, id: &str) -> Option<LocalNotification> {
        let removed = self.delivered.remove(id);
        if removed.is_some() {
            self.events
                .push(LocalNotificationEvent::Cancelled { id: id.to_string() });
        }
        removed
    }
}

impl Default for LocalNotificationManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Maps a raw `UNAuthorizationStatus` value to [`LocalNotificationPermission`].
#[cfg(any(target_os = "ios", test))]
#[must_use]
pub(crate) const fn local_notification_status_from_raw(raw: isize) -> LocalNotificationPermission {
    match raw {
        0 => LocalNotificationPermission::NotDetermined,
        1 => LocalNotificationPermission::Denied,
        2 | 3 | 4 => LocalNotificationPermission::Granted,
        _ => LocalNotificationPermission::NotDetermined,
    }
}

/// Returns the Android notification channel id, falling back to `"default"`.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub(crate) fn android_notification_channel_id(channel: Option<&str>) -> &str {
    channel
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("default")
}

#[path = "local_notification/part01.rs"]
mod part01;
pub(crate) use part01::*;
#[path = "local_notification/part02.rs"]
mod part02;
#[allow(unused_imports)]
pub(crate) use part02::*;
#[path = "local_notification/part03.rs"]
mod part03;
#[allow(unused_imports)]
pub(crate) use part03::*;
#[path = "local_notification/part04.rs"]
mod part04;
pub use part04::*;
#[path = "local_notification/part05.rs"]
mod part05;
#[allow(unused_imports)]
pub(crate) use part05::*;
