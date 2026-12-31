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

/// Desktop notification systems do not expose a query API through these CLI
/// bridges, so the current authorization is reported as undetermined.
fn native_permission() -> LocalNotificationPermission {
    #[cfg(target_os = "ios")]
    {
        return ios::permission();
    }
    #[cfg(target_os = "android")]
    {
        return android::permission();
    }
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        LocalNotificationPermission::NotDetermined
    }
    #[cfg(not(any(
        target_os = "ios",
        target_os = "android",
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    )))]
    {
        LocalNotificationPermission::Denied
    }
}

/// Desktop hosts do not gate notification delivery behind a prompt.
fn native_request_permission() -> LocalNotificationPermission {
    #[cfg(target_os = "ios")]
    {
        return ios::request_permission();
    }
    #[cfg(target_os = "android")]
    {
        return android::request_permission();
    }
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        LocalNotificationPermission::NotDetermined
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        LocalNotificationPermission::Denied
    }
}

/// Desktop hosts do not gate notification delivery behind a prompt.
fn native_request_permission() -> LocalNotificationPermission {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        LocalNotificationPermission::Granted
    }
    #[cfg(not(any(
        target_os = "ios",
        target_os = "android",
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    )))]
    {
        LocalNotificationPermission::Denied
    }
}

#[cfg(any(target_os = "linux", test))]
static LINUX_NOTIFICATION_IDS: std::sync::LazyLock<std::sync::Mutex<BTreeMap<String, u32>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(BTreeMap::new()));

#[cfg(any(target_os = "linux", test))]
fn remember_linux_notification_id(app_id: &str, os_id: u32) {
    if let Ok(mut guard) = LINUX_NOTIFICATION_IDS.lock() {
        guard.insert(app_id.to_string(), os_id);
    }
}

#[cfg(any(target_os = "linux", test))]
fn linux_notification_id(app_id: &str) -> Option<u32> {
    LINUX_NOTIFICATION_IDS
        .lock()
        .ok()
        .and_then(|guard| guard.get(app_id).copied())
}

#[cfg(any(target_os = "linux", test))]
fn forget_linux_notification_id(app_id: &str) -> Option<u32> {
    LINUX_NOTIFICATION_IDS
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(app_id))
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
    let mut args = vec![
        "--print-id".to_string(),
        "--app-name".to_string(),
        "AmeUI".to_string(),
    ];
    if let Some(channel) = notification.channel.as_deref() {
        match channel {
            "low" | "normal" | "critical" => {
                args.push("--urgency".to_string());
                args.push(channel.to_string());
            }
            other => args.push(format!("--category={other}")),
        }
    }
    super::cli_runner::push_positional_args(
        &mut args,
        [notification.title.clone(), notification.body.clone()],
    );
    args
}

fn send_native(notification: &LocalNotification) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let script = applescript_notification_script(notification);
        super::cli_runner::osascript_command(&script)
            .timeout(std::time::Duration::from_secs(10))
            .run_checked()
            .map(|_| ())
            .map_err(|error| format!("macOS notification failed: {error}"))
    }
    #[cfg(target_os = "windows")]
    {
        let script = powershell_toast_script(notification);
        super::cli_runner::powershell_command(&script)
            .timeout(std::time::Duration::from_secs(10))
            .run_checked()
            .map(|_| ())
            .map_err(|error| format!("Windows toast failed: {error}"))
    }
    #[cfg(target_os = "linux")]
    {
        let output = super::cli_runner::CliCommand::new("notify-send")
            .args(notify_send_args(notification))
            .timeout(std::time::Duration::from_secs(10))
            .run_checked()
            .map_err(|error| {
                if matches!(error, super::cli_runner::CliError::Missing { .. }) {
                    "notify-send (libnotify) is not installed on this host".to_string()
                } else {
                    format!("notify-send failed: {error}")
                }
            })?;
        let printed = String::from_utf8_lossy(&output.stdout);
        if let Ok(os_id) = printed.trim().parse::<u32>() {
            remember_linux_notification_id(&notification.id, os_id);
        }
        Ok(())
    }
    #[cfg(target_os = "ios")]
    {
        return ios::send(notification);
    }
    #[cfg(target_os = "android")]
    {
        return android::send(notification);
    }
    #[cfg(not(any(
        target_os = "ios",
        target_os = "android",
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    )))]
    {
        let _ = notification;
        Err("native local notifications are unavailable on this platform".to_string())
    }
}

fn cancel_native(id: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let numeric: u32 = match id.parse::<u32>() {
            Ok(numeric) => numeric,
            Err(_) => forget_linux_notification_id(id).ok_or_else(|| {
                "the delivered desktop notification id is unknown; notify-send did not report a numeric id"
                    .to_string()
            })?,
        };
        super::cli_runner::CliCommand::new("dbus-send")
            .args([
                "--session",
                "--print-reply",
                "--dest=org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications.CloseNotification",
                &format!("uint32:{numeric}"),
            ])
            .timeout(std::time::Duration::from_secs(10))
            .run_checked()
            .map(|_| ())
            .map_err(|error| format!("CloseNotification failed: {error}"))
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
    #[cfg(target_os = "ios")]
    {
        return ios::cancel(id);
    }
    #[cfg(target_os = "android")]
    {
        return android::cancel(id);
    }
    #[cfg(not(any(
        target_os = "ios",
        target_os = "android",
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    )))]
    {
        let _ = id;
        Err("notification cancellation is unavailable on this platform".to_string())
    }
}

#[cfg(target_os = "ios")]
mod ios {
    use super::{
        LocalNotification, LocalNotificationPermission, local_notification_status_from_raw,
    };
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSString;
    use std::sync::mpsc;
    use std::time::Duration;

    #[link(name = "UserNotifications", kind = "framework")]
    unsafe extern "C" {}

    fn center() -> Option<*mut AnyObject> {
        let cls = AnyClass::get("UNUserNotificationCenter")?;
        let center: *mut AnyObject = unsafe { objc2::msg_send![cls, currentNotificationCenter] };
        (!center.is_null()).then_some(center)
    }

    pub(super) fn permission() -> LocalNotificationPermission {
        let Some(center) = center() else {
            return LocalNotificationPermission::NotDetermined;
        };
        let (tx, rx) = mpsc::sync_channel::<isize>(1);
        let block = block2::RcBlock::new(move |settings: *mut AnyObject| {
            let status = if settings.is_null() {
                0
            } else {
                unsafe { objc2::msg_send![settings, authorizationStatus] }
            };
            let _ = tx.send(status);
        });
        let block_ref: &block2::Block<dyn Fn(*mut AnyObject)> = &block;
        unsafe {
            let _: () = objc2::msg_send![
                center,
                getNotificationSettingsWithCompletionHandler: block_ref
            ];
        }
        rx.recv_timeout(Duration::from_secs(2))
            .map(local_notification_status_from_raw)
            .unwrap_or(LocalNotificationPermission::NotDetermined)
    }

    pub(super) fn request_permission() -> LocalNotificationPermission {
        let Some(center) = center() else {
            return LocalNotificationPermission::Denied;
        };
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = block2::RcBlock::new(move |granted: Bool, error: *mut AnyObject| {
            let _ = error;
            let _ = tx.send(granted.as_bool());
        });
        let block_ref: &block2::Block<dyn Fn(Bool, *mut AnyObject)> = &block;
        // UNAuthorizationOptionBadge | Sound | Alert
        let options: usize = 7;
        unsafe {
            let _: () = objc2::msg_send![
                center,
                requestAuthorizationWithOptions: options,
                completionHandler: block_ref
            ];
        }
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(true) => LocalNotificationPermission::Granted,
            Ok(false) => LocalNotificationPermission::Denied,
            Err(_) => LocalNotificationPermission::Denied,
        }
    }

    pub(super) fn send(notification: &LocalNotification) -> Result<(), String> {
        let center =
            center().ok_or_else(|| "UNUserNotificationCenter is unavailable".to_string())?;
        let content_cls = AnyClass::get("UNMutableNotificationContent")
            .ok_or_else(|| "UNMutableNotificationContent is unavailable".to_string())?;
        let request_cls = AnyClass::get("UNNotificationRequest")
            .ok_or_else(|| "UNNotificationRequest is unavailable".to_string())?;
        let identifier = NSString::from_str(&notification.id);
        let title = NSString::from_str(&notification.title);
        let body = NSString::from_str(&notification.body);
        let (tx, rx) = mpsc::sync_channel::<Option<String>>(1);
        unsafe {
            let content: *mut AnyObject = objc2::msg_send![content_cls, alloc];
            let content: *mut AnyObject = objc2::msg_send![content, init];
            if content.is_null() {
                return Err("failed to create UNMutableNotificationContent".to_string());
            }
            let _: () = objc2::msg_send![content, setTitle: &*title];
            let _: () = objc2::msg_send![content, setBody: &*body];
            let request: *mut AnyObject = objc2::msg_send![
                request_cls,
                requestWithIdentifier: &*identifier,
                content: content,
                trigger: std::ptr::null_mut::<AnyObject>()
            ];
            if request.is_null() {
                return Err("failed to create UNNotificationRequest".to_string());
            }
            let block = block2::RcBlock::new(move |error: *mut AnyObject| {
                let message = if error.is_null() {
                    None
                } else {
                    let text: *mut NSString = objc2::msg_send![error, localizedDescription];
                    if text.is_null() {
                        Some("UNUserNotificationCenter rejected the notification".to_string())
                    } else {
                        Some((*text).to_string())
                    }
                };
                let _ = tx.send(message);
            });
            let block_ref: &block2::Block<dyn Fn(*mut AnyObject)> = &block;
            let _: () = objc2::msg_send![
                center,
                addNotificationRequest: request,
                withCompletionHandler: block_ref
            ];
        }
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(None) => Ok(()),
            Ok(Some(message)) => Err(format!("UNUserNotificationCenter failed: {message}")),
            Err(_) => Err("timed out waiting for UNUserNotificationCenter".to_string()),
        }
    }

    pub(super) fn cancel(id: &str) -> Result<(), String> {
        let center =
            center().ok_or_else(|| "UNUserNotificationCenter is unavailable".to_string())?;
        let array_cls =
            AnyClass::get("NSArray").ok_or_else(|| "NSArray is unavailable".to_string())?;
        let identifier = NSString::from_str(id);
        unsafe {
            let array: *mut AnyObject = objc2::msg_send![array_cls, arrayWithObject: &*identifier];
            if array.is_null() {
                return Err("failed to build notification identifier list".to_string());
            }
            let _: () = objc2::msg_send![
                center,
                removePendingNotificationRequestsWithIdentifiers: array
            ];
            let _: () = objc2::msg_send![
                center,
                removeDeliveredNotificationsWithIdentifiers: array
            ];
        }
        Ok(())
    }
}

#[cfg(target_os = "android")]
mod android {
    use super::{LocalNotification, LocalNotificationPermission, android_notification_channel_id};
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    struct JniError(String);

    impl std::fmt::Display for JniError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(&self.0)
        }
    }

    impl From<jni::errors::Error> for JniError {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }

    fn attach<R>(
        work: impl FnOnce(&mut Env<'_>, &JObject) -> Result<R, JniError>,
    ) -> Result<R, String> {
        let app = crate::platform::android::android_app()
            .ok_or_else(|| "AndroidApp is not registered".to_string())?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return Err("Android JVM or activity pointer is null".to_string());
        }
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        vm.attach_current_thread(|env: &mut Env<'_>| -> Result<R, JniError> {
            let result = (|| {
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                work(env, &activity)
            })();
            if result.is_err() {
                env.exception_clear();
            }
            result
        })
        .map_err(|error| error.to_string())
    }

    fn sdk_int(env: &mut Env<'_>) -> Result<i32, JniError> {
        Ok(env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )?
            .i()?)
    }

    fn notification_manager(
        env: &mut Env<'_>,
        activity: &JObject,
    ) -> Result<jni::sys::jobject, JniError> {
        let service = env.new_string("notification")?;
        let manager = env
            .call_method(
                activity,
                jni_str!("getSystemService"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[JValue::Object(&service)],
            )?
            .l()?;
        Ok(manager.as_raw())
    }

    fn has_post_notifications(env: &mut Env<'_>, activity: &JObject) -> Result<bool, JniError> {
        let sdk = sdk_int(env)?;
        if sdk < 33 {
            return Ok(true);
        }
        let permission = env.new_string("android.permission.POST_NOTIFICATIONS")?;
        let result: i32 = env
            .call_method(
                activity,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission)],
            )?
            .i()?;
        Ok(result == 0)
    }

    pub(super) fn permission() -> LocalNotificationPermission {
        match attach(|env, activity| has_post_notifications(env, activity)) {
            Ok(true) => LocalNotificationPermission::Granted,
            Ok(false) => LocalNotificationPermission::Denied,
            Err(_) => LocalNotificationPermission::NotDetermined,
        }
    }

    pub(super) fn request_permission() -> LocalNotificationPermission {
        let result = attach(|env, activity| {
            if has_post_notifications(env, activity)? {
                return Ok(LocalNotificationPermission::Granted);
            }
            let permission = env.new_string("android.permission.POST_NOTIFICATIONS")?;
            let args = env.new_object_array(1, jni_str!("java/lang/String"), JObject::null())?;
            args.set_element(env, 0, &permission)?;
            env.call_method(
                activity,
                jni_str!("requestPermissions"),
                jni_sig!("([Ljava/lang/String;I)V"),
                &[JValue::Object(&args), JValue::Int(0x4201)],
            )?;
            Ok(LocalNotificationPermission::NotDetermined)
        });
        match result {
            Ok(status) => status,
            Err(_) => LocalNotificationPermission::Denied,
        }
    }

    pub(super) fn send(notification: &LocalNotification) -> Result<(), String> {
        let channel_id =
            android_notification_channel_id(notification.channel.as_deref()).to_string();
        attach(|env, activity| {
            let manager_raw = notification_manager(env, activity)?;
            if manager_raw.is_null() {
                return Err(JniError("NotificationManager is unavailable".to_string()));
            }
            let manager = ManuallyDrop::new(unsafe { JObject::from_raw(env, manager_raw) });
            let sdk = sdk_int(env)?;
            let channel = env.new_string(&channel_id)?;
            if sdk >= 26 {
                let importance = env
                    .get_static_field(
                        jni_str!("android/app/NotificationManager"),
                        jni_str!("IMPORTANCE_DEFAULT"),
                        jni_sig!("I"),
                    )
                    .ok()
                    .and_then(|value| value.i().ok())
                    .unwrap_or(3);
                let name = env.new_string(&channel_id)?;
                let native_channel = env.new_object(
                    jni_str!("android/app/NotificationChannel"),
                    jni_sig!("(Ljava/lang/String;Ljava/lang/CharSequence;I)V"),
                    &[
                        JValue::Object(&channel),
                        JValue::Object(&name),
                        JValue::Int(importance),
                    ],
                )?;
                env.call_method(
                    &*manager,
                    jni_str!("createNotificationChannel"),
                    jni_sig!("(Landroid/app/NotificationChannel;)V"),
                    &[JValue::Object(&native_channel)],
                )?;
            }
            let builder = if sdk >= 26 {
                env.new_object(
                    jni_str!("android/app/Notification$Builder"),
                    jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
                    &[JValue::Object(activity), JValue::Object(&channel)],
                )?
            } else {
                env.new_object(
                    jni_str!("android/app/Notification$Builder"),
                    jni_sig!("(Landroid/content/Context;)V"),
                    &[JValue::Object(activity)],
                )?
            };
            let title = env.new_string(&notification.title)?;
            let body = env.new_string(&notification.body)?;
            env.call_method(
                &builder,
                jni_str!("setContentTitle"),
                jni_sig!("(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;"),
                &[JValue::Object(&title)],
            )?;
            env.call_method(
                &builder,
                jni_str!("setContentText"),
                jni_sig!("(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;"),
                &[JValue::Object(&body)],
            )?;
            let mut icon = 0;
            if let Ok(app_info) = env
                .call_method(
                    activity,
                    jni_str!("getApplicationInfo"),
                    jni_sig!("()Landroid/content/pm/ApplicationInfo;"),
                    &[],
                )
                .and_then(|value| value.l())
            {
                if !app_info.is_null() {
                    icon = env
                        .get_field(&app_info, jni_str!("icon"), jni_sig!("I"))
                        .ok()
                        .and_then(|value| value.i().ok())
                        .unwrap_or(0);
                }
            }
            if icon == 0 {
                icon = env
                    .get_static_field(
                        jni_str!("android/R$drawable"),
                        jni_str!("ic_dialog_info"),
                        jni_sig!("I"),
                    )
                    .ok()
                    .and_then(|value| value.i().ok())
                    .unwrap_or(0);
            }
            env.call_method(
                &builder,
                jni_str!("setSmallIcon"),
                jni_sig!("(I)Landroid/app/Notification$Builder;"),
                &[JValue::Int(icon)],
            )?;
            let built = env
                .call_method(
                    &builder,
                    jni_str!("build"),
                    jni_sig!("()Landroid/app/Notification;"),
                    &[],
                )?
                .l()?;
            let tag = env.new_string(&notification.id)?;
            env.call_method(
                &*manager,
                jni_str!("notify"),
                jni_sig!("(Ljava/lang/String;ILandroid/app/Notification;)V"),
                &[JValue::Object(&tag), JValue::Int(0), JValue::Object(&built)],
            )?;
            Ok(())
        })
        .map_err(|error| error)
    }

    pub(super) fn cancel(id: &str) -> Result<(), String> {
        attach(|env, activity| {
            let manager_raw = notification_manager(env, activity)?;
            if manager_raw.is_null() {
                return Err(JniError("NotificationManager is unavailable".to_string()));
            }
            let manager = ManuallyDrop::new(unsafe { JObject::from_raw(env, manager_raw) });
            let tag = env.new_string(id)?;
            env.call_method(
                &*manager,
                jni_str!("cancel"),
                jni_sig!("(Ljava/lang/String;I)V"),
                &[JValue::Object(&tag), JValue::Int(0)],
            )?;
            Ok(())
        })
        .map_err(|error| error)
    }
}

/// Button shown on an interactive Windows toast notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastButton {
    pub id: String,
    pub label: String,
    /// Optional protocol URI launched when the button is pressed.
    pub activation_uri: Option<String>,
}

/// Inline text input (for example, an inline reply box) on a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastInput {
    pub id: String,
    pub placeholder: String,
}

/// Interactive toast actions attached to a Windows toast payload.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ToastActions {
    pub buttons: Vec<ToastButton>,
    pub input: Option<ToastInput>,
}

/// Action Center history management operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastHistoryOp {
    RemoveTag { tag: String, group: String },
    RemoveGroup { group: String },
    Clear,
}

fn xml_escape_toast(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn validate_toast_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 16
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("toast action id must be 1-16 ASCII letters, digits, '_' or '-'".to_string());
    }
    Ok(())
}

fn validate_toast_text(label: &str, what: &str) -> Result<(), String> {
    if label.trim().is_empty() || label.len() > 256 {
        return Err(format!("toast {what} must be 1-256 bytes"));
    }
    if label.chars().any(char::is_control) {
        return Err(format!("toast {what} must not contain control characters"));
    }
    Ok(())
}

/// Builds the Windows toast XML payload with optional action buttons and an
/// inline reply input. All text is XML-escaped before interpolation.
pub fn windows_toast_xml(
    title: &str,
    body: &str,
    actions: Option<&ToastActions>,
) -> Result<String, String> {
    validate_toast_text(title, "title")?;
    validate_toast_text(body, "body")?;
    let mut xml = String::from(
        "<toast activationType=\"foreground\"><visual><binding template=\"ToastGeneric\"><text>",
    );
    xml.push_str(&xml_escape_toast(title));
    xml.push_str("</text><text>");
    xml.push_str(&xml_escape_toast(body));
    xml.push_str("</text></binding></visual>");
    if let Some(actions) = actions {
        if actions.buttons.len() > 5 {
            return Err("at most 5 toast buttons are supported".to_string());
        }
        if actions.buttons.is_empty() && actions.input.is_none() {
            return Err("toast actions must contain a button or an input".to_string());
        }
        xml.push_str("<actions>");
        if let Some(input) = &actions.input {
            validate_toast_id(&input.id)?;
            validate_toast_text(&input.placeholder, "input placeholder")?;
            xml.push_str(&format!(
                "<input id=\"{}\" type=\"text\" placeHolderContent=\"{}\"/>",
                input.id,
                xml_escape_toast(&input.placeholder)
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for button in &actions.buttons {
            validate_toast_id(&button.id)?;
            validate_toast_text(&button.label, "button label")?;
            if !seen.insert(button.id.as_str()) {
                return Err("duplicate toast action id".to_string());
            }
            let mut attrs = format!(
                "content=\"{}\" arguments=\"{}\"",
                xml_escape_toast(&button.label),
                button.id
            );
            if let Some(uri) = &button.activation_uri {
                super::external_url::validate_external_url(uri)?;
                attrs.push_str(" activationType=\"protocol\"");
            }
            xml.push_str(&format!("<action {attrs}/>"));
        }
        xml.push_str("</actions>");
    }
    xml.push_str("</toast>");
    Ok(xml)
}

/// Builds the PowerShell script manipulating Action Center toast history.
pub fn windows_toast_history_script(op: &ToastHistoryOp) -> Result<String, String> {
    let validate_token = |value: &str, what: &str| -> Result<(), String> {
        if value.is_empty()
            || value.len() > 64
            || value.chars().any(|c| c.is_control() || c == '\'')
        {
            return Err(format!("toast {what} contains unsupported characters"));
        }
        Ok(())
    };
    let action = match op {
        ToastHistoryOp::RemoveTag { tag, group } => {
            validate_token(tag, "tag")?;
            validate_token(group, "group")?;
            format!(
                "History.Remove('{}', '{}')",
                super::cli_runner::escape_powershell_single_quoted(tag),
                super::cli_runner::escape_powershell_single_quoted(group)
            )
        }
        ToastHistoryOp::RemoveGroup { group } => {
            validate_token(group, "group")?;
            format!(
                "History.RemoveGroup('{}')",
                super::cli_runner::escape_powershell_single_quoted(group)
            )
        }
        ToastHistoryOp::Clear => "History.Clear()".to_string(),
    };
    Ok(format!(
        "$ErrorActionPreference = 'Stop'; [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; [Windows.UI.Notifications.ToastNotificationManager]::History.{action}; 'OK'"
    ))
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
            default_local_notification_backend().permission(),
            LocalNotificationPermission::NotDetermined | LocalNotificationPermission::Denied
        ));
        assert!(matches!(
            default_local_notification_backend().request_permission(),
            LocalNotificationPermission::Granted | LocalNotificationPermission::Denied
        ));
        #[cfg(any(target_os = "linux", test))]
        {
            remember_linux_notification_id("app-1", 42);
            assert_eq!(linux_notification_id("app-1"), Some(42));
            assert_eq!(forget_linux_notification_id("app-1"), Some(42));
            assert_eq!(linux_notification_id("app-1"), None);
        }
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
            vec![
                "--print-id",
                "--app-name",
                "AmeUI",
                "--urgency",
                "critical",
                "--",
                "T",
                "B"
            ]
        );
        assert_eq!(
            notify_send_args(&LocalNotification::new("n2", "--title", "-body")),
            vec![
                "--print-id",
                "--app-name",
                "AmeUI",
                "--",
                "--title",
                "-body"
            ]
        );
        assert!(notify_send_args(&notification).contains(&"--category=downloads".to_string()));
    }

    #[test]
    fn builds_interactive_toast_xml_and_history_scripts() {
        let actions = ToastActions {
            buttons: vec![
                ToastButton {
                    id: "reply".into(),
                    label: "Reply <&>".into(),
                    activation_uri: None,
                },
                ToastButton {
                    id: "open".into(),
                    label: "Open".into(),
                    activation_uri: Some("https://example.com".into()),
                },
            ],
            input: Some(ToastInput {
                id: "message".into(),
                placeholder: "Type a reply".into(),
            }),
        };
        let xml = windows_toast_xml("Title & <x>", "Body \"q\"", Some(&actions)).unwrap();
        assert!(xml.contains("<text>Title &amp; &lt;x&gt;</text>"));
        assert!(xml.contains("placeHolderContent=\"Type a reply\""));
        assert!(xml.contains("activationType=\"protocol\""));
        assert!(xml.contains("content=\"Reply &lt;&amp;&gt;\""));

        let bad_id = ToastActions {
            buttons: vec![ToastButton {
                id: "bad id".into(),
                label: "X".into(),
                activation_uri: None,
            }],
            input: None,
        };
        assert!(windows_toast_xml("T", "B", Some(&bad_id)).is_err());
        let dup = ToastActions {
            buttons: vec![
                ToastButton {
                    id: "a".into(),
                    label: "A".into(),
                    activation_uri: None,
                },
                ToastButton {
                    id: "a".into(),
                    label: "B".into(),
                    activation_uri: None,
                },
            ],
            input: None,
        };
        assert!(windows_toast_xml("T", "B", Some(&dup)).is_err());
        assert!(windows_toast_xml("T\n", "B", None).is_err());

        let script = windows_toast_history_script(&ToastHistoryOp::RemoveTag {
            tag: "msg".into(),
            group: "chat".into(),
        })
        .unwrap();
        assert!(script.contains("History.Remove('msg', 'chat')"));
        assert!(
            windows_toast_history_script(&ToastHistoryOp::Clear)
                .unwrap()
                .contains("History.Clear()")
        );
        assert!(
            windows_toast_history_script(&ToastHistoryOp::RemoveGroup {
                group: "a'b".into()
            })
            .is_err()
        );
    }

    #[test]
    fn native_backend_smoke_runs_when_enabled() {
        if std::env::var_os("AMEUI_PLATFORM_SMOKE").is_none() {
            return;
        }
        let notification = LocalNotification::new("ameui-smoke", "AmeUI smoke", "hello");
        let _ = send_local_notification_with(&notification, &NativeLocalNotificationBackend);
    }

    #[test]
    fn native_permission_helpers_map_platform_values() {
        use crate::platform::local_notification::{
            android_notification_channel_id, local_notification_status_from_raw,
        };
        assert_eq!(
            local_notification_status_from_raw(0),
            LocalNotificationPermission::NotDetermined
        );
        assert_eq!(
            local_notification_status_from_raw(1),
            LocalNotificationPermission::Denied
        );
        assert_eq!(
            local_notification_status_from_raw(2),
            LocalNotificationPermission::Granted
        );
        assert_eq!(android_notification_channel_id(None), "default");
        assert_eq!(android_notification_channel_id(Some("  ")), "default");
        assert_eq!(
            android_notification_channel_id(Some("downloads")),
            "downloads"
        );
    }
}
