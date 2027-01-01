use super::*;

/// Desktop notification systems do not expose a query API through these CLI
/// bridges, so the current authorization is reported as undetermined.
pub(crate) fn native_permission() -> LocalNotificationPermission {
    #[cfg(target_os = "ios")]
    {
        return ios_backend::permission();
    }
    #[cfg(target_os = "android")]
    {
        return android_backend::permission();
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
pub(crate) fn native_request_permission() -> LocalNotificationPermission {
    #[cfg(target_os = "ios")]
    {
        return ios_backend::request_permission();
    }
    #[cfg(target_os = "android")]
    {
        return android_backend::request_permission();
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

#[cfg(any(target_os = "linux", test))]
pub(crate) static LINUX_NOTIFICATION_IDS: std::sync::LazyLock<
    std::sync::Mutex<BTreeMap<String, u32>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(BTreeMap::new()));

#[cfg(any(target_os = "linux", test))]
pub(crate) fn remember_linux_notification_id(app_id: &str, os_id: u32) {
    if let Ok(mut guard) = LINUX_NOTIFICATION_IDS.lock() {
        guard.insert(app_id.to_string(), os_id);
    }
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn linux_notification_id(app_id: &str) -> Option<u32> {
    LINUX_NOTIFICATION_IDS
        .lock()
        .ok()
        .and_then(|guard| guard.get(app_id).copied())
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn forget_linux_notification_id(app_id: &str) -> Option<u32> {
    LINUX_NOTIFICATION_IDS
        .lock()
        .ok()
        .and_then(|mut guard| guard.remove(app_id))
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn applescript_notification_script(notification: &LocalNotification) -> String {
    let mut script = format!(
        "display notification \"{}\" with title \"{}\"",
        crate::platform::escape_applescript_string(&notification.body),
        crate::platform::escape_applescript_string(&notification.title)
    );
    if let Some(channel) = &notification.channel {
        script.push_str(&format!(
            " subtitle \"{}\"",
            crate::platform::escape_applescript_string(channel)
        ));
    }
    script
}

#[cfg(any(target_os = "windows", test))]
pub(crate) fn powershell_toast_script(notification: &LocalNotification) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'; [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; $t = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); $x = $t.GetElementsByTagName('text'); $x.Item(0).AppendChild($t.CreateTextNode('{}')) | Out-Null; $x.Item(1).AppendChild($t.CreateTextNode('{}')) | Out-Null; $toast = [Windows.UI.Notifications.ToastNotification]::new($t); [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('AmeUI').Show($toast); 'OK'",
        crate::platform::escape_powershell_single_quoted(&notification.title),
        crate::platform::escape_powershell_single_quoted(&notification.body)
    )
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn notify_send_args(notification: &LocalNotification) -> Vec<String> {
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
    crate::platform::cli_runner::push_positional_args(
        &mut args,
        [notification.title.clone(), notification.body.clone()],
    );
    args
}

pub(crate) fn send_native(notification: &LocalNotification) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let script = applescript_notification_script(notification);
        crate::platform::cli_runner::osascript_command(&script)
            .timeout(std::time::Duration::from_secs(10))
            .run_checked()
            .map(|_| ())
            .map_err(|error| format!("macOS notification failed: {error}"))
    }
    #[cfg(target_os = "windows")]
    {
        let script = powershell_toast_script(notification);
        crate::platform::cli_runner::powershell_command(&script)
            .timeout(std::time::Duration::from_secs(10))
            .run_checked()
            .map(|_| ())
            .map_err(|error| format!("Windows toast failed: {error}"))
    }
    #[cfg(target_os = "linux")]
    {
        let output = crate::platform::cli_runner::CliCommand::new("notify-send")
            .args(notify_send_args(notification))
            .timeout(std::time::Duration::from_secs(10))
            .run_checked()
            .map_err(|error| {
                if matches!(error, crate::platform::cli_runner::CliError::Missing { .. }) {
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
        return ios_backend::send(notification);
    }
    #[cfg(target_os = "android")]
    {
        return android_backend::send(notification);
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

pub(crate) fn cancel_native(id: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let numeric: u32 = match id.parse::<u32>() {
            Ok(numeric) => numeric,
            Err(_) => forget_linux_notification_id(id).ok_or_else(|| {
                "the delivered desktop notification id is unknown; notify-send did not report a numeric id"
                    .to_string()
            })?,
        };
        crate::platform::cli_runner::CliCommand::new("dbus-send")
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
        return ios_backend::cancel(id);
    }
    #[cfg(target_os = "android")]
    {
        return android_backend::cancel(id);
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
