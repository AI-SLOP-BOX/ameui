use crate::event::KeyModifiers;

#[cfg(test)]
pub(crate) static INSET_TEST_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopPlatform {
    MacOs,
    Windows,
    Linux,
    /// iPad with a hardware keyboard follows macOS modifier conventions.
    Ios,
    Other,
}

/// Tunable parameters for scroll-wheel and touchpad motion.
///
/// Ame selects a platform-aware default, while an application can override any
/// field from [`crate::app::App::scroll_physics`] without changing its UI tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollPhysics {
    /// Scales the logical-pixel delta reported by the OS.
    pub delta_scale: f32,
    /// Weight given to the newest precise-scroll velocity sample (0–1).
    pub velocity_blend: f32,
    /// Exponential velocity-decay time constant in seconds. Larger values glide longer.
    pub decay_seconds: f32,
    /// Motion below this speed stops, in logical pixels per second.
    pub stop_velocity: f32,
    /// Upper bound for estimated touchpad velocity.
    pub max_velocity: f32,
}

/// A filter specification for native file dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

/// Platform-native file picker and saver dialog.
#[derive(Debug, Default, Clone)]
pub struct NativeFileDialog {
    title: Option<String>,
    directory: Option<std::path::PathBuf>,
    file_name: Option<String>,
    filters: Vec<FileDialogFilter>,
}

/// The severity level of a message dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MessageDialogLevel {
    #[default]
    Info,
    Warning,
    Error,
}

/// Buttons to display in a message dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MessageDialogButtons {
    #[default]
    Ok,
    OkCancel,
    YesNo,
}

/// Platform-native message box / confirmation alert.
#[derive(Debug, Default, Clone)]
pub struct NativeMessageDialog {
    title: Option<String>,
    message: String,
    level: MessageDialogLevel,
    buttons: MessageDialogButtons,
}

#[cfg(test)]
mod high_contrast_tests {

    #[test]
    fn applescript_file_types_skip_empty_and_escape_extensions() {
        use super::{FileDialogFilter, format_applescript_file_types};
        let filters = vec![
            FileDialogFilter {
                name: "Empty".to_owned(),
                extensions: vec!["".to_owned(), ".".to_owned(), "   ".to_owned()],
            },
            FileDialogFilter {
                name: "Images".to_owned(),
                extensions: vec![".png".to_owned(), "jp\"g".to_owned()],
            },
        ];
        assert_eq!(
            format_applescript_file_types(&filters).as_deref(),
            Some("\"png\", \"jp\\\"g\"")
        );
        assert_eq!(format_applescript_file_types(&[]), None);
    }

    #[test]
    fn applescript_escape_neutralizes_trailing_backslash_and_quotes() {
        use super::escape_applescript_string;
        assert_eq!(escape_applescript_string("foo\\"), "foo\\\\");
        assert_eq!(
            escape_applescript_string("\"; do shell script \"id\"; --"),
            "\\\"; do shell script \\\"id\\\"; --"
        );
        assert_eq!(escape_applescript_string("a\nb\tc\0d"), "a\\nb\\tc d");
    }

    #[test]
    fn linux_file_filters_sanitize_delimiters_and_skip_empty_extensions() {
        use super::{FileDialogFilter, format_kdialog_filter, format_zenity_file_filters};
        let filters = vec![
            FileDialogFilter {
                name: "Images|Photos".to_owned(),
                extensions: vec![
                    ".png".to_owned(),
                    " ".to_owned(),
                    ".".to_owned(),
                    "jp|g".to_owned(),
                ],
            },
            FileDialogFilter {
                name: "Empty".to_owned(),
                extensions: vec![".".to_owned(), "".to_owned()],
            },
        ];
        assert_eq!(
            format_zenity_file_filters(&filters),
            vec!["--file-filter=Images Photos | *.png *.jpg".to_owned()]
        );
        assert_eq!(
            format_kdialog_filter(&filters),
            Some("*.png *.jpg".to_owned())
        );
        assert_eq!(
            format_kdialog_filter(&[FileDialogFilter {
                name: "Empty".to_owned(),
                extensions: vec![".".to_owned(), "   ".to_owned()],
            }]),
            None
        );
    }

    #[test]
    fn windows_file_filter_sanitizes_delimiters_and_skips_empty_extensions() {
        use super::{FileDialogFilter, format_windows_file_filter};
        let filters = vec![
            FileDialogFilter {
                name: "Empty".to_owned(),
                extensions: vec!["".to_owned(), "...".to_owned()],
            },
            FileDialogFilter {
                name: "Bob's|Images".to_owned(),
                extensions: vec![".png".to_owned(), "jp|eg;".to_owned()],
            },
        ];
        assert_eq!(
            format_windows_file_filter(&filters).as_deref(),
            Some("Bob''s Images|*.png;*.jpeg")
        );
        let unicode_quote = vec![FileDialogFilter {
            name: "A\u{2019}B".to_owned(),
            extensions: vec![".png".to_owned()],
        }];
        assert_eq!(
            format_windows_file_filter(&unicode_quote).as_deref(),
            Some("A''B|*.png")
        );
        assert_eq!(format_windows_file_filter(&[]), None);
    }

    #[test]
    fn escape_powershell_single_quoted_handles_unicode_terminators_and_controls() {
        assert_eq!(
            super::escape_powershell_single_quoted(
                "a'b\u{2018}c\u{2019}d\u{201A}e\u{201B}f\n\r\0g"
            ),
            "a''b''c''d''e''f   g"
        );
    }

    #[test]
    fn detect_os_high_contrast_honors_env_override() {
        assert!(super::native_dialogs_and_safe_area::parse_high_contrast_override("1"));
        assert!(super::native_dialogs_and_safe_area::parse_high_contrast_override(" true "));
        assert!(!super::native_dialogs_and_safe_area::parse_high_contrast_override("0"));
    }
}

/// Escape a string for safe interpolation inside an AppleScript `"..."` literal.
/// Escapes backslashes before quotes so trailing `\` cannot break out of quotes,
/// and neutralizes control characters.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn escape_applescript_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[path = "platform/core/cli_runner.rs"]
mod cli_runner;
pub(crate) use cli_runner::escape_powershell_single_quoted;

/// Build a Windows Forms `FileDialog.Filter` string escaped for interpolation
/// inside a PowerShell single-quoted literal. Strips delimiter characters from
/// labels/extensions and omits filters with no valid extensions so Windows Forms
/// never raises `ArgumentException`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn format_windows_file_filter(filters: &[FileDialogFilter]) -> Option<String> {
    let mut parts = Vec::new();
    for filter in filters {
        let patterns: Vec<String> = filter
            .extensions
            .iter()
            .map(|ext| ext.trim().trim_start_matches('.').replace(['|', ';'], ""))
            .filter(|ext| !ext.is_empty())
            .map(|ext| format!("*.{ext}"))
            .collect();
        if patterns.is_empty() {
            continue;
        }
        let label = filter.name.replace('|', " ");
        parts.push(format!("{}|{}", label, patterns.join(";")));
    }
    (!parts.is_empty()).then(|| escape_powershell_single_quoted(&parts.join("|")))
}

/// Build Linux `zenity --file-filter=...` arguments, sanitizing `|` in labels
/// and extensions and skipping filters with no valid non-empty extensions.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn format_zenity_file_filters(filters: &[FileDialogFilter]) -> Vec<String> {
    let mut args = Vec::new();
    for filter in filters {
        let patterns: Vec<String> = filter
            .extensions
            .iter()
            .map(|ext| ext.trim().trim_start_matches('.').replace('|', ""))
            .filter(|ext| !ext.is_empty())
            .map(|ext| format!("*.{ext}"))
            .collect();
        if patterns.is_empty() {
            continue;
        }
        let label = filter.name.replace('|', " ");
        args.push(format!("--file-filter={} | {}", label, patterns.join(" ")));
    }
    args
}

/// Build a Linux `kdialog` space-separated glob filter string, skipping empty
/// extensions so `""` or `"."` never turns into a stray `*.` pattern.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn format_kdialog_filter(filters: &[FileDialogFilter]) -> Option<String> {
    let patterns: Vec<String> = filters
        .iter()
        .flat_map(|f| f.extensions.iter())
        .map(|ext| ext.trim().trim_start_matches('.').replace('|', ""))
        .filter(|ext| !ext.is_empty())
        .map(|ext| format!("*.{ext}"))
        .collect();
    (!patterns.is_empty()).then(|| patterns.join(" "))
}

/// Format macOS AppleScript `choose file ... of type { ... }` items, skipping
/// empty/dot-only entries and escaping each extension for safe string interpolation.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn format_applescript_file_types(filters: &[FileDialogFilter]) -> Option<String> {
    let exts: Vec<String> = filters
        .iter()
        .flat_map(|f| f.extensions.iter())
        .map(|ext| ext.trim().trim_start_matches('.'))
        .filter(|ext| !ext.is_empty())
        .map(|ext| format!("\"{}\"", escape_applescript_string(ext)))
        .collect();
    (!exts.is_empty()).then(|| exts.join(", "))
}

#[path = "platform/dialogs/scroll_and_dialogs.rs"]
mod scroll_and_dialogs;
pub use scroll_and_dialogs::*;
#[path = "platform/core/input_hints.rs"]
mod input_hints;
pub use input_hints::*;
#[path = "platform/mobile/keyboard_inset.rs"]
mod keyboard_inset;
pub use keyboard_inset::*;
#[path = "platform/core/native_surface.rs"]
mod native_surface;
pub use native_surface::*;
#[path = "platform/core/reduced_transparency.rs"]
mod reduced_transparency;
pub use reduced_transparency::*;
#[path = "platform/core/font_hinting.rs"]
mod font_hinting;
pub use font_hinting::*;
#[path = "platform/security/lock_keys.rs"]
mod lock_keys;
pub use lock_keys::*;
pub use ameui_platform_contracts::hdr_output::{self, *};
pub use ameui_platform_contracts::text_aa::{self, *};
#[path = "platform/core/gpu_recovery.rs"]
mod gpu_recovery;
pub use gpu_recovery::*;
#[path = "platform/core/primary_selection.rs"]
mod primary_selection;
pub use primary_selection::*;
pub use ameui_platform_contracts::window_ownership::{self, *};
#[path = "platform/core/font_fallback.rs"]
mod font_fallback;
pub use font_fallback::*;
#[path = "platform/core/opentype_config.rs"]
mod opentype_config;
pub use opentype_config::*;
pub use ameui_platform_contracts::window_tabbing::{self, *};
#[path = "platform/core/keyboard_layout.rs"]
mod keyboard_layout;
pub use keyboard_layout::*;
#[path = "platform/core/display_events.rs"]
mod display_events;
pub use display_events::*;
pub use ameui_platform_contracts::aspect_ratio::{self, *};
pub use ameui_platform_contracts::window_placement::{self, *};
#[path = "platform/desktop/taskbar_overlay.rs"]
mod taskbar_overlay;
pub use taskbar_overlay::*;
#[path = "platform/core/document_proxy.rs"]
mod document_proxy;
pub use document_proxy::*;
#[path = "platform/desktop/dock_visibility.rs"]
mod dock_visibility;
pub use dock_visibility::*;
pub use ameui_platform_contracts::skip_taskbar::{self, *};
pub use ameui_platform_contracts::cursor_visibility::{self, *};
pub use ameui_platform_contracts::window_buttons::{self, *};
pub use ameui_platform_contracts::resize_increments::{self, *};
pub use ameui_platform_contracts::titlebar_action::{self, *};
pub use ameui_platform_contracts::refresh_rate::{self, *};
#[path = "platform/media/audio_route.rs"]
mod audio_route;
pub use audio_route::*;
#[cfg(any(target_os = "ios", target_os = "macos"))]
#[path = "platform/host/apple_objc.rs"]
pub(crate) mod apple_objc;
#[path = "platform/core/calendar_store.rs"]
mod calendar_store;
pub use calendar_store::*;
#[path = "platform/core/contacts_store.rs"]
mod contacts_store;
pub use contacts_store::*;
#[path = "platform/core/fractional_scale.rs"]
mod fractional_scale;
pub use fractional_scale::*;
#[path = "platform/sensors/device_plugin.rs"]
mod device_plugin;
pub use device_plugin::*;
#[path = "platform/desktop/app_menu.rs"]
mod app_menu;
pub use app_menu::*;
#[path = "platform/core/screen_capture_state.rs"]
mod screen_capture_state;
pub use screen_capture_state::*;
#[path = "platform/core/increased_contrast.rs"]
mod increased_contrast;
pub use increased_contrast::*;
#[path = "platform/core/user_attention.rs"]
mod user_attention;
pub use user_attention::*;
#[path = "platform/core/gamepad_nav.rs"]
mod gamepad_nav;
pub use gamepad_nav::*;
pub use ameui_platform_contracts::window_shadow::{self, *};
#[path = "platform/core/screen_reader_state.rs"]
mod screen_reader_state;
pub use screen_reader_state::*;
#[path = "platform/notifications/live_activity.rs"]
mod live_activity;
pub use live_activity::*;
#[path = "platform/notifications/home_widget.rs"]
mod home_widget;
pub use home_widget::*;
#[path = "platform/mobile/in_app_purchase.rs"]
mod in_app_purchase;
pub use in_app_purchase::*;
#[path = "platform/mobile/in_app_review.rs"]
mod in_app_review;
pub use in_app_review::*;
#[path = "platform/media/picture_in_picture.rs"]
mod picture_in_picture;
pub use picture_in_picture::*;
pub use ameui_platform_contracts::wide_gamut::{self, *};
#[path = "platform/media/barcode_scanner.rs"]
mod barcode_scanner;
pub use barcode_scanner::*;
#[path = "platform/desktop/window_opacity.rs"]
mod window_opacity;
pub use window_opacity::*;
#[path = "platform/media/pdf_render.rs"]
mod pdf_render;
pub use pdf_render::*;
#[path = "platform/media/speech_recognition.rs"]
mod speech_recognition;
pub use speech_recognition::*;
#[path = "platform/core/cursor_hittest.rs"]
pub mod cursor_hittest;
pub use cursor_hittest::*;
#[path = "platform/sensors/device_sensors.rs"]
mod device_sensors;
pub use device_sensors::*;
#[path = "platform/security/webauthn.rs"]
mod webauthn;
pub use webauthn::*;
#[path = "platform/sensors/ble.rs"]
mod ble;
pub use ble::*;
#[path = "platform/sensors/geolocation.rs"]
mod geolocation;
pub use geolocation::*;
#[path = "platform/sensors/battery_status.rs"]
mod battery_status;
pub use battery_status::*;
#[path = "platform/core/clipboard_listener.rs"]
mod clipboard_listener;
pub use clipboard_listener::*;
#[path = "platform/core/rich_clipboard.rs"]
mod rich_clipboard;
pub use rich_clipboard::*;
#[path = "platform/media/media_controls.rs"]
mod media_controls;
pub use media_controls::*;
#[path = "platform/core/system_accent.rs"]
mod system_accent;
pub use system_accent::*;
#[path = "platform/desktop/recent_docs.rs"]
mod recent_docs;
pub use recent_docs::*;
#[path = "platform/core/display_capture.rs"]
mod display_capture;
pub use display_capture::*;
#[path = "platform/desktop/taskbar_progress.rs"]
mod taskbar_progress;
pub use taskbar_progress::*;
#[path = "platform/core/auto_update.rs"]
mod auto_update;
pub use auto_update::*;
#[path = "platform/core/system_proxy.rs"]
mod system_proxy;
pub use system_proxy::*;
#[path = "platform/core/crash_report.rs"]
mod crash_report;
pub use crash_report::*;
#[path = "platform/core/idle_time.rs"]
mod idle_time;
pub use idle_time::*;
#[path = "platform/core/power_lifecycle.rs"]
mod power_lifecycle;
pub use power_lifecycle::*;
#[path = "platform/desktop/reveal_file.rs"]
mod reveal_file;
pub use reveal_file::*;
#[path = "platform/dialogs/color_picker_dialog.rs"]
mod color_picker_dialog;
pub use color_picker_dialog::*;
#[path = "platform/desktop/trash.rs"]
mod trash;
pub use trash::*;
#[path = "platform/host/xdg_portal.rs"]
mod xdg_portal;
pub use xdg_portal::*;
#[path = "platform/core/spellcheck.rs"]
mod spellcheck;
pub use spellcheck::*;
#[path = "platform/core/system_fonts.rs"]
mod system_fonts;
pub use system_fonts::*;
#[path = "platform/sensors/screen_brightness.rs"]
mod screen_brightness;
pub use screen_brightness::*;
#[path = "platform/core/os_dirs.rs"]
mod os_dirs;
pub use os_dirs::*;
#[path = "platform/media/text_to_speech.rs"]
mod text_to_speech;
pub use text_to_speech::*;
#[path = "platform/dialogs/print_dialog.rs"]
mod print_dialog;
pub use print_dialog::*;
#[path = "platform/core/file_drag.rs"]
mod file_drag;
pub use file_drag::*;
#[path = "platform/core/pointer_capture.rs"]
mod pointer_capture;
pub use pointer_capture::*;
pub use ameui_platform_contracts::window_backdrop::{self, *};
#[path = "platform/desktop/app_shortcuts.rs"]
mod app_shortcuts;
pub use app_shortcuts::*;
#[path = "platform/core/frame_rate_hint.rs"]
mod frame_rate_hint;
pub use frame_rate_hint::*;
#[path = "platform/core/state_restoration.rs"]
mod state_restoration;
pub use state_restoration::*;
#[path = "platform/mobile/foldable.rs"]
mod foldable;
pub use foldable::*;
#[path = "platform/mobile/predictive_back.rs"]
mod predictive_back;
pub use predictive_back::*;
#[path = "platform/core/memory_warning.rs"]
mod memory_warning;
pub use memory_warning::*;
#[path = "platform/core/locale.rs"]
mod locale;
pub use locale::*;
#[path = "platform/desktop/external_url.rs"]
mod external_url;
pub use external_url::*;
#[path = "platform/core/background_task.rs"]
mod background_task;
pub use background_task::*;
#[path = "platform/security/content_protection.rs"]
mod content_protection;
pub use content_protection::*;
#[path = "platform/notifications/app_badge.rs"]
mod app_badge;
pub use app_badge::*;
#[path = "platform/sensors/thermal_state.rs"]
mod thermal_state;
pub use thermal_state::*;
#[path = "platform/notifications/splash_screen.rs"]
mod splash_screen;
pub use splash_screen::*;
#[path = "platform/media/audio_session.rs"]
mod audio_session;
pub use audio_session::*;
#[path = "platform/dialogs/media_picker.rs"]
mod media_picker;
pub use media_picker::*;
#[path = "platform/mobile/system_bars.rs"]
mod system_bars;
pub use system_bars::*;
#[path = "platform/mobile/orientation_lock.rs"]
mod orientation_lock;
pub use orientation_lock::*;
#[path = "platform/core/keep_awake.rs"]
mod keep_awake;
pub use keep_awake::*;
#[path = "platform/security/permissions.rs"]
mod permissions;
pub use permissions::*;
#[path = "platform/core/network_reachability.rs"]
mod network_reachability;
pub use network_reachability::*;
#[path = "platform/security/secure_store.rs"]
mod secure_store;
pub use secure_store::*;
#[path = "platform/notifications/local_notification.rs"]
mod local_notification;
pub use local_notification::*;
#[path = "platform/security/biometric.rs"]
mod biometric;
pub use biometric::*;
#[path = "platform/mobile/pull_to_refresh.rs"]
mod pull_to_refresh;
pub use pull_to_refresh::*;
#[path = "platform/notifications/share_sheet.rs"]
mod share_sheet;
pub use share_sheet::*;
pub use ameui_platform_contracts::font_scale::{self, *};
#[path = "platform/mobile/haptics.rs"]
mod haptics;
pub use haptics::*;
#[path = "platform/host/winit_adapter.rs"]
pub mod winit_adapter;
pub use winit_adapter::*;
#[path = "platform/core/preferences.rs"]
mod preferences;
pub use preferences::*;
#[path = "platform/core/app_settings.rs"]
mod app_settings;
pub use app_settings::*;
#[path = "platform/dialogs/gallery_save.rs"]
mod gallery_save;
pub use gallery_save::*;
#[path = "platform/media/audio_recorder.rs"]
mod audio_recorder;
pub use audio_recorder::*;
#[path = "platform/media/volume_controller.rs"]
mod volume_controller;
pub use volume_controller::*;
#[path = "platform/core/timezone.rs"]
mod timezone;
pub use timezone::*;
#[path = "platform/core/app_device_info.rs"]
mod app_device_info;
pub use app_device_info::*;
#[path = "platform/security/sso_auth.rs"]
mod sso_auth;
pub use sso_auth::*;
#[path = "platform/mobile/webview.rs"]
mod webview;
pub use webview::*;
#[path = "platform/core/maps.rs"]
mod maps;
pub use maps::*;
#[path = "platform/mobile/nfc.rs"]
mod nfc;
pub use nfc::*;
#[path = "platform/mobile/health_data.rs"]
mod health_data;
pub use health_data::*;
#[path = "platform/mobile/ar.rs"]
mod ar;
pub use ar::*;
#[path = "platform/mobile/wallet_pay.rs"]
mod wallet_pay;
pub use wallet_pay::*;

#[path = "platform/core/system_appearance.rs"]
mod system_appearance;
pub use system_appearance::*;
#[path = "platform/dialogs/native_dialogs_and_safe_area.rs"]
mod native_dialogs_and_safe_area;
pub use native_dialogs_and_safe_area::*;
#[path = "platform/dialogs/dialog_channel.rs"]
pub(crate) mod dialog_channel;
pub use dialog_channel::{DialogOutcome, FileDialogHandle};
#[path = "platform/dialogs/mobile_and_wasm_dialogs.rs"]
mod mobile_and_wasm_dialogs;
pub use mobile_and_wasm_dialogs::{
    PlatformDialogHandler, clear_platform_dialog_handler, set_platform_dialog_handler,
};
#[cfg(target_os = "android")]
pub use mobile_and_wasm_dialogs::{
    cancel_all_android_file_dialogs, cancel_android_file_dialog, complete_android_file_dialog,
    fail_android_file_dialog, set_android_activity_result_bridge_enabled,
};
#[path = "platform/host/ios_scene_lifecycle.rs"]
mod ios_scene_lifecycle;
pub use ios_scene_lifecycle::*;
#[path = "platform/core/carousel_snap.rs"]
mod carousel_snap;
pub use carousel_snap::*;

#[path = "platform/notifications/push_notifications.rs"]
mod push_notifications;
pub use push_notifications::*;
#[path = "platform/notifications/incoming_share.rs"]
mod incoming_share;
pub use incoming_share::*;
#[path = "platform/mobile/billing.rs"]
mod billing;
pub use billing::*;

#[path = "platform/media/camera.rs"]
mod camera;
pub use camera::*;
#[path = "platform/media/video_player.rs"]
mod video_player;
pub use video_player::*;
#[path = "platform/media/audio_media.rs"]
mod audio_media;
pub use audio_media::*;
#[cfg(target_os = "android")]
#[path = "platform/host/android.rs"]
pub(crate) mod android;
#[cfg(target_os = "ios")]
#[path = "platform/host/ios.rs"]
pub(crate) mod ios;
#[cfg(target_os = "android")]
pub(crate) use android::clear_and_describe_exception;

#[path = "platform/host/android_talkback.rs"]
mod android_talkback;
pub use android_talkback::*;
#[path = "platform/host/android_ime.rs"]
mod android_ime;
pub use android_ime::*;

#[path = "platform/desktop/autostart.rs"]
mod autostart;
pub use autostart::*;
#[path = "platform/desktop/file_association.rs"]
mod file_association;
pub use file_association::*;
#[path = "platform/desktop/virtual_desktop.rs"]
mod virtual_desktop;
pub use virtual_desktop::*;
#[path = "platform/desktop/quick_look.rs"]
mod quick_look;
pub use quick_look::*;
#[path = "platform/desktop/dock_menu.rs"]
mod dock_menu;
#[path = "platform/desktop/jump_list.rs"]
pub mod jump_list;
pub use dock_menu::*;
#[path = "platform/desktop/mpris2.rs"]
mod mpris2;
pub use mpris2::*;
#[path = "platform/host/xdg_portal_adapters.rs"]
mod xdg_portal_adapters;
pub use xdg_portal_adapters::*;
#[path = "platform/security/secure_store_native.rs"]
mod secure_store_native;
pub use secure_store_native::*;
#[path = "platform/media/webrtc.rs"]
mod webrtc;
pub use webrtc::*;

#[path = "platform/core/smart_home.rs"]
mod smart_home;
pub use smart_home::*;
#[path = "platform/mobile/car_platform.rs"]
mod car_platform;
pub use car_platform::*;
#[path = "platform/mobile/wallet_pass.rs"]
mod wallet_pass;
pub use wallet_pass::*;
#[path = "platform/mobile/tracking_transparency.rs"]
mod tracking_transparency;
pub use tracking_transparency::*;
#[path = "platform/security/vpn.rs"]
mod vpn;
pub use vpn::*;
#[path = "platform/media/text_recognition.rs"]
mod text_recognition;
pub use text_recognition::*;
#[path = "platform/media/screen_recording.rs"]
mod screen_recording;
pub use screen_recording::*;
#[path = "platform/dialogs/image_cropper.rs"]
mod image_cropper;
pub use image_cropper::*;
#[path = "platform/sensors/geofence.rs"]
mod geofence;
pub use geofence::*;
#[path = "platform/media/voip.rs"]
mod voip;
pub use voip::*;
#[path = "platform/sensors/usb_serial.rs"]
mod usb_serial;
pub use usb_serial::*;
#[path = "platform/sensors/wifi.rs"]
mod wifi;
pub use wifi::*;
#[path = "platform/host/android_system.rs"]
mod android_system;
pub use android_system::*;
#[path = "platform/core/sqlite.rs"]
mod sqlite;
pub use sqlite::*;
