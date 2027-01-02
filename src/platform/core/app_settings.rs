//! API to open OS and per-app settings screens (#2618).
//!
//! Backends map [`AppSettingsTarget`] to platform-native intents/URIs:
//! iOS `UIApplication.openSettingsURLString`-family URLs, Android
//! `Settings.ACTION_*` intents, macOS `x-apple.systempreferences:`, and
//! Windows `ms-settings:`. Unsupported targets report
//! [`AppSettingsError::Unsupported`].

/// A settings screen an application may request to open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppSettingsTarget {
    /// This application's page in system settings (permissions, notifications).
    AppDetails,
    Notifications,
    Location,
    Bluetooth,
    Wifi,
    Display,
    Battery,
    Sound,
    Privacy,
    Keyboard,
    DateAndTime,
}

impl AppSettingsTarget {
    /// Returns the stable identifier used in serialized configuration.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::AppDetails => "app_details",
            Self::Notifications => "notifications",
            Self::Location => "location",
            Self::Bluetooth => "bluetooth",
            Self::Wifi => "wifi",
            Self::Display => "display",
            Self::Battery => "battery",
            Self::Sound => "sound",
            Self::Privacy => "privacy",
            Self::Keyboard => "keyboard",
            Self::DateAndTime => "date_time",
        }
    }
}

/// Errors returned when opening a settings screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppSettingsError {
    /// The target is unavailable on this platform or OS version.
    Unsupported,
    /// The supplied package/bundle identifier is invalid.
    InvalidIdentifier(String),
    /// Host backend returned a sanitized error.
    Backend(String),
}

impl std::fmt::Display for AppSettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("settings screen is unsupported on this host"),
            Self::InvalidIdentifier(reason) => write!(f, "invalid identifier: {reason}"),
            Self::Backend(reason) => write!(f, "settings backend error: {reason}"),
        }
    }
}

impl std::error::Error for AppSettingsError {}

/// Backend contract for opening OS settings.
pub trait AppSettingsBackend: Send + Sync {
    /// Opens the requested settings screen for the current application.
    fn open(&self, target: AppSettingsTarget) -> Result<(), AppSettingsError>;
    /// Returns whether `target` can be opened on this host.
    fn is_supported(&self, target: AppSettingsTarget) -> bool;
}

/// Default backend for hosts without a settings adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAppSettingsBackend;

impl AppSettingsBackend for NoopAppSettingsBackend {
    fn open(&self, _target: AppSettingsTarget) -> Result<(), AppSettingsError> {
        Err(AppSettingsError::Unsupported)
    }

    fn is_supported(&self, _target: AppSettingsTarget) -> bool {
        false
    }
}

/// Validates an Android package name or Apple bundle identifier before it is
/// interpolated into a settings URI.
pub fn validate_app_identifier(identifier: &str) -> Result<(), AppSettingsError> {
    if identifier.is_empty() || identifier.len() > 255 {
        return Err(AppSettingsError::InvalidIdentifier(
            "identifier must be 1..=255 characters".to_string(),
        ));
    }
    if !identifier
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(AppSettingsError::InvalidIdentifier(
            "identifier contains disallowed characters".to_string(),
        ));
    }
    if !identifier.contains('.') {
        return Err(AppSettingsError::InvalidIdentifier(
            "identifier must contain at least one dot".to_string(),
        ));
    }
    Ok(())
}

/// Builds the Android `Settings` intent action plus data URI for `target`.
/// Returns `None` when the target has no Android settings entry.
#[must_use]
pub fn android_settings_intent(
    target: AppSettingsTarget,
    package_name: &str,
) -> Option<(&'static str, String)> {
    if target == AppSettingsTarget::AppDetails {
        if validate_app_identifier(package_name).is_err() {
            return None;
        }
        return Some((
            "android.settings.APPLICATION_DETAILS_SETTINGS",
            format!("package:{package_name}"),
        ));
    }
    let action = match target {
        AppSettingsTarget::AppDetails => unreachable!(),
        AppSettingsTarget::Notifications => "android.settings.APP_NOTIFICATION_SETTINGS",
        AppSettingsTarget::Location => "android.settings.LOCATION_SOURCE_SETTINGS",
        AppSettingsTarget::Bluetooth => "android.settings.BLUETOOTH_SETTINGS",
        AppSettingsTarget::Wifi => "android.settings.WIFI_SETTINGS",
        AppSettingsTarget::Display => "android.settings.DISPLAY_SETTINGS",
        AppSettingsTarget::Battery => "android.settings.BATTERY_SAVER_SETTINGS",
        AppSettingsTarget::Sound => "android.settings.SOUND_SETTINGS",
        AppSettingsTarget::Privacy => "android.settings.PRIVACY_SETTINGS",
        AppSettingsTarget::Keyboard => "android.settings.INPUT_METHOD_SETTINGS",
        AppSettingsTarget::DateAndTime => "android.settings.DATE_SETTINGS",
    };
    Some((action, String::new()))
}

/// Builds the iOS `UIApplication.openSettingsURLString`-style URL for
/// `target`. `AppDetails` opens the app's own settings page.
#[must_use]
pub fn ios_settings_url(target: AppSettingsTarget) -> Option<&'static str> {
    match target {
        AppSettingsTarget::AppDetails | AppSettingsTarget::Notifications => Some("app-settings:"),
        AppSettingsTarget::Privacy => Some("App-Prefs:Privacy"),
        AppSettingsTarget::Location => Some("App-Prefs:Privacy&path=LOCATION"),
        AppSettingsTarget::Wifi => Some("App-Prefs:WIFI"),
        AppSettingsTarget::Bluetooth => Some("App-Prefs:Bluetooth"),
        AppSettingsTarget::Battery => Some("App-Prefs:Battery"),
        AppSettingsTarget::Display => Some("App-Prefs:DISPLAY"),
        AppSettingsTarget::Sound => Some("App-Prefs:Sounds"),
        AppSettingsTarget::Keyboard => Some("App-Prefs:Keyboard"),
        AppSettingsTarget::DateAndTime => Some("App-Prefs:General&path=DATE_AND_TIME"),
    }
}

/// Builds the desktop system-settings URI for `target` on macOS (`.macos`) or
/// Windows. Linux desktops have no standard scheme and return `None`.
#[must_use]
pub fn desktop_settings_uri(target: AppSettingsTarget, is_macos: bool) -> Option<String> {
    if is_macos {
        let pane = match target {
            AppSettingsTarget::AppDetails | AppSettingsTarget::Privacy => "Privacy",
            AppSettingsTarget::Notifications => "Notifications",
            AppSettingsTarget::Location => "Privacy",
            AppSettingsTarget::Bluetooth => "Bluetooth",
            AppSettingsTarget::Wifi => "Network",
            AppSettingsTarget::Display => "Displays",
            AppSettingsTarget::Battery => "Battery",
            AppSettingsTarget::Sound => "Sound",
            AppSettingsTarget::Keyboard => "Keyboard",
            AppSettingsTarget::DateAndTime => "Date",
        };
        return Some(format!(
            "x-apple.systempreferences:com.apple.preference.{pane}"
        ));
    }
    let page = match target {
        AppSettingsTarget::AppDetails | AppSettingsTarget::Notifications => "notifications",
        AppSettingsTarget::Location => "privacy-location",
        AppSettingsTarget::Bluetooth => "bluetooth",
        AppSettingsTarget::Wifi => "network-wifi",
        AppSettingsTarget::Display => "display",
        AppSettingsTarget::Battery => "batterysaver",
        AppSettingsTarget::Sound => "sound",
        AppSettingsTarget::Privacy => "privacy",
        AppSettingsTarget::Keyboard => "inputkeyboard",
        AppSettingsTarget::DateAndTime => "dateandtime",
    };
    Some(format!("ms-settings:{page}"))
}

/// Native settings-screen backend backed by Android `Intent` /
/// `Activity.startActivity` or iOS `UIApplication.openURL:options:`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeAppSettingsBackend;

impl AppSettingsBackend for NativeAppSettingsBackend {
    fn open(&self, target: AppSettingsTarget) -> Result<(), AppSettingsError> {
        #[cfg(target_os = "android")]
        {
            android_open_settings(target)
        }
        #[cfg(target_os = "ios")]
        {
            let url = ios_settings_url(target).ok_or(AppSettingsError::Unsupported)?;
            ios_open_settings_url(url)
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let _ = target;
            Err(AppSettingsError::Unsupported)
        }
    }

    fn is_supported(&self, target: AppSettingsTarget) -> bool {
        #[cfg(target_os = "android")]
        {
            android_settings_intent(target, "dev.ameui.app").is_some()
        }
        #[cfg(target_os = "ios")]
        {
            ios_settings_url(target).is_some()
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let _ = target;
            false
        }
    }
}

/// Opens `target` with the default platform backend.
pub fn open_app_settings(target: AppSettingsTarget) -> Result<(), AppSettingsError> {
    NativeAppSettingsBackend.open(target)
}

#[cfg(target_os = "android")]
fn android_open_settings(target: AppSettingsTarget) -> Result<(), AppSettingsError> {
    use jni::objects::{JString, JValue};
    use jni::{Env, jni_sig, jni_str};

    struct JniErr(String);
    impl From<jni::errors::Error> for JniErr {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }

    let app = crate::platform::android::android_app()
        .ok_or_else(|| AppSettingsError::Backend("AndroidApp is not registered".to_string()))?;
    let Some((vm, act_ptr)) = crate::platform::android::jni_vm_and_activity(app) else {
        return Err(AppSettingsError::Backend(
            "Android JVM or activity pointer is null".to_string(),
        ));
    };
    vm.attach_current_thread(|env: &mut Env<'_>| -> Result<(), JniErr> {
        let outcome = (|| -> Result<(), JniErr> {
            let activity = crate::platform::android::activity_ref(env, act_ptr);
            let package = env
                .call_method(
                    &*activity,
                    jni_str!("getPackageName"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            let package = if package.is_null() {
                String::new()
            } else {
                JString::cast_local(env, package)?.try_to_string(env)?
            };
            let (action, data) = android_settings_intent(target, &package)
                .ok_or_else(|| JniErr("invalid Android package identifier".to_string()))?;
            let action_string = env.new_string(action)?;
            let intent = env.new_object(
                jni_str!("android/content/Intent"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&action_string)],
            )?;
            if !data.is_empty() {
                let data_string = env.new_string(&data)?;
                let uri = env
                    .call_static_method(
                        jni_str!("android/net/Uri"),
                        jni_str!("parse"),
                        jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                        &[JValue::Object(&data_string)],
                    )?
                    .l()?;
                env.call_method(
                    &intent,
                    jni_str!("setData"),
                    jni_sig!("(Landroid/net/Uri;)Landroid/content/Intent;"),
                    &[JValue::Object(&uri)],
                )?;
            }
            if target == AppSettingsTarget::Notifications {
                let extra = env.new_string("android.provider.extra.APP_PACKAGE")?;
                let value = env.new_string(&package)?;
                env.call_method(
                    &intent,
                    jni_str!("putExtra"),
                    jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
                    &[JValue::Object(&extra), JValue::Object(&value)],
                )?;
            }
            env.call_method(
                &*activity,
                jni_str!("startActivity"),
                jni_sig!("(Landroid/content/Intent;)V"),
                &[JValue::Object(&intent)],
            )?;
            Ok(())
        })();
        if outcome.is_err() {
            let _ = crate::platform::clear_and_describe_exception(env);
        }
        outcome
    })
    .map_err(|error| AppSettingsError::Backend(error.0))
}

#[cfg(target_os = "ios")]
fn ios_open_settings_url(url: &str) -> Result<(), AppSettingsError> {
    use objc2_foundation::{MainThreadMarker, NSDictionary, NSString, NSURL};
    use objc2_ui_kit::{UIApplication, UIApplicationOpenExternalURLOptionsKey};

    let Some(marker) = MainThreadMarker::new() else {
        return Err(AppSettingsError::Backend(
            "settings screens must be opened on the main thread on iOS".to_string(),
        ));
    };
    let text = NSString::from_str(url);
    let Some(ns_url) = NSURL::URLWithString(&text) else {
        return Err(AppSettingsError::Backend(
            "settings URL could not be represented as an NSURL".to_string(),
        ));
    };
    let app = UIApplication::sharedApplication(marker);
    let options: objc2::rc::Retained<
        NSDictionary<UIApplicationOpenExternalURLOptionsKey, objc2::runtime::AnyObject>,
    > = NSDictionary::from_slices::<UIApplicationOpenExternalURLOptionsKey>(&[], &[]);
    // SAFETY: the URL is valid, options is an empty NSDictionary, and no completion block is used.
    unsafe {
        app.openURL_options_completionHandler(&ns_url, &options, None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_identifiers() {
        assert!(validate_app_identifier("com.example.app").is_ok());
        assert!(validate_app_identifier("com.example-app_1").is_ok());
        assert!(validate_app_identifier("nodot").is_err());
        assert!(validate_app_identifier("com.exa mple").is_err());
        assert!(validate_app_identifier("com.example\r\n").is_err());
        assert!(validate_app_identifier("").is_err());
    }

    #[test]
    fn android_intents_map_targets() {
        let (action, data) =
            android_settings_intent(AppSettingsTarget::AppDetails, "com.example.app").unwrap();
        assert_eq!(action, "android.settings.APPLICATION_DETAILS_SETTINGS");
        assert_eq!(data, "package:com.example.app");
        assert!(android_settings_intent(AppSettingsTarget::AppDetails, "bad id").is_none());
        let (action, data) =
            android_settings_intent(AppSettingsTarget::Wifi, "com.example.app").unwrap();
        assert_eq!(action, "android.settings.WIFI_SETTINGS");
        assert!(data.is_empty());
    }

    #[test]
    fn ios_and_desktop_urls() {
        assert_eq!(
            ios_settings_url(AppSettingsTarget::AppDetails),
            Some("app-settings:")
        );
        assert!(ios_settings_url(AppSettingsTarget::Bluetooth).is_some());
        assert_eq!(
            desktop_settings_uri(AppSettingsTarget::Wifi, true).unwrap(),
            "x-apple.systempreferences:com.apple.preference.Network"
        );
        assert_eq!(
            desktop_settings_uri(AppSettingsTarget::Bluetooth, false).unwrap(),
            "ms-settings:bluetooth"
        );
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopAppSettingsBackend;
        assert!(!backend.is_supported(AppSettingsTarget::Wifi));
        assert_eq!(
            backend.open(AppSettingsTarget::Wifi),
            Err(AppSettingsError::Unsupported)
        );
    }

    #[test]
    fn native_backend_is_explicit_about_platform_support() {
        let backend = NativeAppSettingsBackend;
        if cfg!(any(target_os = "android", target_os = "ios")) {
            assert!(backend.is_supported(AppSettingsTarget::Wifi));
        } else {
            assert!(!backend.is_supported(AppSettingsTarget::Wifi));
            assert_eq!(
                backend.open(AppSettingsTarget::Wifi),
                Err(AppSettingsError::Unsupported)
            );
        }
    }
}
