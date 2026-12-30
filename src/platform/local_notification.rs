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
        native_permission()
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

fn native_permission() -> LocalNotificationPermission {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        LocalNotificationPermission::Granted
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        LocalNotificationPermission::Denied
    }
}

#[cfg(any(target_os = "macos", test))]
fn applescript_notification_script(notification: &LocalNotification) -> String {
    let mut script = format!(
        "display notification \"{}\" with title \"{}\"",
        super::escape_applescript_string(&notification.body),
        super::escape_applescript_string(&notification.title)
    );
    if let Some(channel) = &notification.channel {
        script.push_str(&format!(
            " subtitle \"{}\"",
            super::escape_applescript_string(channel)
        ));
    }
    script
}

#[cfg(any(target_os = "windows", test))]
fn powershell_toast_script(notification: &LocalNotification) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'; [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; $t = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); $x = $t.GetElementsByTagName('text'); $x.Item(0).AppendChild($t.CreateTextNode('{}')) | Out-Null; $x.Item(1).AppendChild($t.CreateTextNode('{}')) | Out-Null; $toast = [Windows.UI.Notifications.ToastNotification]::new($t); [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('AmeUI').Show($toast); 'OK'",
        super::escape_powershell_single_quoted(&notification.title),
        super::escape_powershell_single_quoted(&notification.body)
    )
}

#[cfg(any(target_os = "linux", test))]
fn notify_send_args(notification: &LocalNotification) -> Vec<String> {
    let mut args = vec!["--app-name".to_string(), "AmeUI".to_string()];
    if let Some(channel) = notification.channel.as_deref() {
        match channel {
            "low" | "normal" | "critical" => {
                args.push("--urgency".to_string());
                args.push(channel.to_string());
            }
            other => args.push(format!("--category={other}")),
        }
    }
    args.push("--".to_string());
    args.push(notification.title.clone());
    args.push(notification.body.clone());
    args
}

fn send_native(notification: &LocalNotification) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let script = applescript_notification_script(notification);
        let output = std::process::Command::new("osascript")
            .arg("-e")
            .arg(&script)
            .output()
            .map_err(|error| format!("osascript could not be launched: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "macOS notification failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let script = powershell_toast_script(notification);
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Sta", "-Command", &script])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|error| format!("powershell could not be launched: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "Windows toast failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }
    #[cfg(target_os = "linux")]
    {
        let output = std::process::Command::new("notify-send")
            .args(notify_send_args(notification))
            .output()
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    "notify-send (libnotify) is not installed on this host".to_string()
                } else {
                    format!("notify-send could not be launched: {error}")
                }
            })?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "notify-send failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = notification;
        Err("native local notifications are unavailable on this platform".to_string())
    }
}

fn cancel_native(id: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let numeric: u32 = id
            .parse()
            .map_err(|_| "cancelling a desktop notification requires its numeric id".to_string())?;
        let output = std::process::Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply",
                "--dest=org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications.CloseNotification",
                &format!("uint32:{numeric}"),
            ])
            .output()
            .map_err(|error| format!("dbus-send could not be launched: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "CloseNotification failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = id;
        Err(
            "cancelling notifications is not supported by the macOS script notification bridge"
                .to_string(),
        )
    }
    #[cfg(target_os = "windows")]
    {
        let _ = id;
        Err("cancelling notifications is not supported by the Windows toast bridge".to_string())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = id;
        Err("notification cancellation is unavailable on this platform".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static BACKEND_LOCK: Mutex<()> = Mutex::new(());

    struct Rec {
        sent: Mutex<Vec<String>>,
        cancelled: Mutex<Vec<String>>,
        permission: LocalNotificationPermission,
    }

    impl Rec {
        fn new(permission: LocalNotificationPermission) -> Self {
            Self {
                sent: Mutex::new(Vec::new()),
                cancelled: Mutex::new(Vec::new()),
                permission,
            }
        }
    }

    impl LocalNotificationBackend for Rec {
        fn send(&self, n: &LocalNotification) -> Result<(), String> {
            self.sent.lock().unwrap().push(n.id.clone());
            Ok(())
        }

        fn request_permission(&self) -> LocalNotificationPermission {
            self.permission
        }

        fn permission(&self) -> LocalNotificationPermission {
            self.permission
        }

        fn cancel(&self, id: &str) -> Result<(), String> {
            self.cancelled.lock().unwrap().push(id.to_string());
            Ok(())
        }
    }

    #[test]
    fn validates_and_sends_notification() {
        let b = Rec::new(LocalNotificationPermission::Granted);
        let bad = LocalNotification::new("", "Hi", "");
        assert!(send_local_notification_with(&bad, &b).is_err());
        let ok = LocalNotification {
            channel: Some("downloads".into()),
            ..LocalNotification::new("dl-1", "Done", "Download finished")
        };
        assert!(send_local_notification_with(&ok, &NoopLocalNotificationBackend).is_err());
        send_local_notification_with(&ok, &b).unwrap();
        assert_eq!(b.sent.lock().unwrap().as_slice(), &["dl-1"]);
    }

    #[test]
    fn denies_when_permission_is_denied() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::Denied));
        let mut manager = LocalNotificationManager::with_backend(backend.clone());
        let error = manager
            .send(LocalNotification::new("n1", "Title", "Body"))
            .unwrap_err();
        assert!(error.contains("denied"));
        assert!(backend.sent.lock().unwrap().is_empty());
        assert!(manager.delivered().is_empty());
        assert_eq!(
            manager.events(),
            &[LocalNotificationEvent::Failed {
                id: "n1".into(),
                reason: "local notification permission was denied".into(),
            }]
        );
    }

    #[test]
    fn requests_permission_transitions_and_delivers() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::NotDetermined));
        let mut manager = LocalNotificationManager::with_backend(backend.clone());
        assert_eq!(
            manager.permission(),
            LocalNotificationPermission::NotDetermined
        );

        manager.apply_permission_result(LocalNotificationPermission::Granted);
        assert_eq!(manager.permission(), LocalNotificationPermission::Granted);
        assert!(
            !manager
                .send(LocalNotification::new("n1", "Title", "Body"))
                .unwrap()
        );
        assert!(manager.is_delivered("n1"));
        assert_eq!(
            manager.events(),
            &[
                LocalNotificationEvent::PermissionChanged(LocalNotificationPermission::Granted),
                LocalNotificationEvent::Delivered { id: "n1".into() },
            ]
        );
        assert_eq!(
            crate::window_lifecycle::NotificationPermission::from(manager.permission()),
            crate::window_lifecycle::NotificationPermission::Granted
        );
    }

    #[test]
    fn not_determined_requests_permission_and_stops_on_denial() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::NotDetermined));
        let mut manager = LocalNotificationManager::with_backend(backend);
        assert_eq!(
            manager.request_permission(),
            LocalNotificationPermission::NotDetermined
        );
        assert!(
            manager
                .send(LocalNotification::new("n1", "Title", "Body"))
                .is_err()
        );
        assert!(manager.delivered().is_empty());
    }

    #[test]
    fn replaces_notification_with_same_id() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::Granted));
        let mut manager = LocalNotificationManager::with_backend(backend.clone());
        assert!(
            !manager
                .send(LocalNotification::new("sync", "Syncing", "1/3"))
                .unwrap()
        );
        assert!(
            manager
                .send(LocalNotification::new("sync", "Syncing", "3/3"))
                .unwrap()
        );
        assert_eq!(manager.delivered().len(), 1);
        assert_eq!(manager.delivered()[0].body, "3/3");
        assert_eq!(
            manager.events().last(),
            Some(&LocalNotificationEvent::Replaced { id: "sync".into() })
        );
        assert_eq!(backend.sent.lock().unwrap().len(), 2);
    }

    #[test]
    fn cancels_and_handles_os_dismiss_callbacks() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::Granted));
        let mut manager = LocalNotificationManager::with_backend(backend.clone());
        manager
            .send(LocalNotification::new("n1", "Title", "Body"))
            .unwrap();
        assert!(!manager.cancel("missing").unwrap());
        assert!(manager.cancel("n1").unwrap());
        assert!(!manager.is_delivered("n1"));
        assert_eq!(backend.cancelled.lock().unwrap().as_slice(), &["n1"]);

        manager
            .send(LocalNotification::new("n2", "Title", "Body"))
            .unwrap();
        let dismissed = manager
            .handle_dismiss("n2")
            .expect("dismissed notification");
        assert_eq!(dismissed.id, "n2");
        assert!(!manager.is_delivered("n2"));
        assert!(
            manager
                .events()
                .contains(&LocalNotificationEvent::Cancelled { id: "n2".into() })
        );
    }

    #[test]
    fn host_bridge_overrides_default_backend() {
        let _guard = BACKEND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let backend = Arc::new(Rec::new(LocalNotificationPermission::Granted));
        set_local_notification_backend(backend.clone());
        send_local_notification(&LocalNotification::new("bridge", "Title", "Body")).unwrap();
        assert_eq!(backend.sent.lock().unwrap().as_slice(), &["bridge"]);
        clear_local_notification_backend();
        assert!(matches!(
            default_local_notification_backend().request_permission(),
            LocalNotificationPermission::Granted | LocalNotificationPermission::Denied
        ));
    }

    #[test]
    fn builds_platform_notification_payloads() {
        let notification =
            LocalNotification::new("n1", "Done", "Line1\nLine2").with_channel("downloads");
        assert!(applescript_notification_script(&notification).contains(
            "display notification \"Line1\\nLine2\" with title \"Done\" subtitle \"downloads\""
        ));
        let script = powershell_toast_script(&LocalNotification::new("n1", "It's", "Body"));
        assert!(script.contains("CreateToastNotifier('AmeUI')"));
        assert!(script.contains("It''s"));
        let hostile = powershell_toast_script(&LocalNotification::new(
            "n2",
            "It\u{2019}s\nline",
            "Body\u{2018}",
        ));
        assert!(hostile.contains("It''s line"));
        assert!(!hostile.contains('\u{2019}'));
        assert!(!hostile.contains('\u{2018}'));
        assert!(!hostile.contains('\n'));
        assert_eq!(
            notify_send_args(&LocalNotification::new("n1", "T", "B").with_channel("critical")),
            vec!["--app-name", "AmeUI", "--urgency", "critical", "--", "T", "B"]
        );
        assert_eq!(
            notify_send_args(&LocalNotification::new("n2", "--title", "-body")),
            vec!["--app-name", "AmeUI", "--", "--title", "-body"]
        );
        assert!(notify_send_args(&notification).contains(&"--category=downloads".to_string()));
    }

    #[test]
    fn native_backend_smoke_runs_when_enabled() {
        if std::env::var_os("AMEUI_PLATFORM_SMOKE").is_none() {
            return;
        }
        let notification = LocalNotification::new("ameui-smoke", "AmeUI smoke", "hello");
        let _ = send_local_notification_with(&notification, &NativeLocalNotificationBackend);
    }
}
