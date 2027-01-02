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

mod scroll_and_dialogs;
pub use scroll_and_dialogs::*;
mod input_hints;
pub use input_hints::*;
mod keyboard_inset;
pub use keyboard_inset::*;
mod native_surface;
pub use native_surface::*;
mod reduced_transparency;
pub use reduced_transparency::*;
mod font_hinting;
pub use font_hinting::*;
mod lock_keys;
pub use lock_keys::*;
pub use ameui_platform_contracts::hdr_output::{self, *};
pub use ameui_platform_contracts::text_aa::{self, *};
mod gpu_recovery;
pub use gpu_recovery::*;
mod primary_selection;
pub use primary_selection::*;
pub use ameui_platform_contracts::window_ownership::{self, *};
mod font_fallback;
pub use font_fallback::*;
mod opentype_config;
pub use opentype_config::*;
pub use ameui_platform_contracts::window_tabbing::{self, *};
mod keyboard_layout;
pub use keyboard_layout::*;
mod display_events;
pub use display_events::*;
pub use ameui_platform_contracts::aspect_ratio::{self, *};
pub use ameui_platform_contracts::window_placement::{self, *};
mod taskbar_overlay;
pub use taskbar_overlay::*;
mod document_proxy;
pub use document_proxy::*;
mod dock_visibility;
pub use dock_visibility::*;
pub use ameui_platform_contracts::skip_taskbar::{self, *};
pub use ameui_platform_contracts::cursor_visibility::{self, *};
pub use ameui_platform_contracts::window_buttons::{self, *};
pub use ameui_platform_contracts::resize_increments::{self, *};
pub use ameui_platform_contracts::titlebar_action::{self, *};
pub use ameui_platform_contracts::refresh_rate::{self, *};
mod audio_route;
pub use audio_route::*;
#[cfg(any(target_os = "ios", target_os = "macos"))]
pub(crate) mod apple_objc;
mod calendar_store;
pub use calendar_store::*;
mod contacts_store;
pub use contacts_store::*;
mod fractional_scale;
pub use fractional_scale::*;
mod device_plugin;
pub use device_plugin::*;
mod app_menu;
pub use app_menu::*;
mod screen_capture_state;
pub use screen_capture_state::*;
mod increased_contrast;
pub use increased_contrast::*;
mod user_attention;
pub use user_attention::*;
mod gamepad_nav;
pub use gamepad_nav::*;
pub use ameui_platform_contracts::window_shadow::{self, *};
mod screen_reader_state;
pub use screen_reader_state::*;
mod live_activity;
pub use live_activity::*;
mod home_widget;
pub use home_widget::*;
mod in_app_purchase;
pub use in_app_purchase::*;
mod in_app_review;
pub use in_app_review::*;
mod picture_in_picture;
pub use picture_in_picture::*;
pub use ameui_platform_contracts::wide_gamut::{self, *};
mod barcode_scanner;
pub use barcode_scanner::*;
mod window_opacity;
pub use window_opacity::*;
mod pdf_render;
pub use pdf_render::*;
mod speech_recognition;
pub use speech_recognition::*;
pub mod cursor_hittest;
pub use cursor_hittest::*;
mod device_sensors;
pub use device_sensors::*;
mod webauthn;
pub use webauthn::*;
mod ble;
pub use ble::*;
mod geolocation;
pub use geolocation::*;
mod battery_status;
pub use battery_status::*;
mod clipboard_listener;
pub use clipboard_listener::*;
mod rich_clipboard;
pub use rich_clipboard::*;
mod media_controls;
pub use media_controls::*;
mod system_accent;
pub use system_accent::*;
mod recent_docs;
pub use recent_docs::*;
mod display_capture;
pub use display_capture::*;
mod taskbar_progress;
pub use taskbar_progress::*;
mod auto_update;
pub use auto_update::*;
mod system_proxy;
pub use system_proxy::*;
mod crash_report;
pub use crash_report::*;
mod idle_time;
pub use idle_time::*;
mod power_lifecycle;
pub use power_lifecycle::*;
mod reveal_file;
pub use reveal_file::*;
mod color_picker_dialog;
pub use color_picker_dialog::*;
mod trash;
pub use trash::*;
mod xdg_portal;
pub use xdg_portal::*;
mod spellcheck;
pub use spellcheck::*;
mod system_fonts;
pub use system_fonts::*;
mod screen_brightness;
pub use screen_brightness::*;
mod os_dirs;
pub use os_dirs::*;
mod text_to_speech;
pub use text_to_speech::*;
mod print_dialog;
pub use print_dialog::*;
mod file_drag;
pub use file_drag::*;
mod pointer_capture;
pub use pointer_capture::*;
pub use ameui_platform_contracts::window_backdrop::{self, *};
mod app_shortcuts;
pub use app_shortcuts::*;
mod frame_rate_hint;
pub use frame_rate_hint::*;
mod state_restoration;
pub use state_restoration::*;
mod foldable;
pub use foldable::*;
mod predictive_back;
pub use predictive_back::*;
mod memory_warning;
pub use memory_warning::*;
mod locale;
pub use locale::*;
mod external_url;
pub use external_url::*;
mod background_task;
pub use background_task::*;
mod content_protection;
pub use content_protection::*;
mod app_badge;
pub use app_badge::*;
mod thermal_state;
pub use thermal_state::*;
mod splash_screen;
pub use splash_screen::*;
mod audio_session;
pub use audio_session::*;
mod media_picker;
pub use media_picker::*;
mod system_bars;
pub use system_bars::*;
mod orientation_lock;
pub use orientation_lock::*;
mod keep_awake;
pub use keep_awake::*;
mod permissions;
pub use permissions::*;
mod network_reachability;
pub use network_reachability::*;
mod secure_store;
pub use secure_store::*;
mod local_notification;
pub use local_notification::*;
mod biometric;
pub use biometric::*;
mod pull_to_refresh;
pub use pull_to_refresh::*;
mod share_sheet;
pub use share_sheet::*;
pub use ameui_platform_contracts::font_scale::{self, *};
mod haptics;
pub use haptics::*;
pub mod winit_adapter;
pub use winit_adapter::*;
mod preferences;
pub use preferences::*;
mod app_settings;
pub use app_settings::*;
mod gallery_save;
pub use gallery_save::*;
mod audio_recorder;
pub use audio_recorder::*;
mod volume_controller;
pub use volume_controller::*;
mod timezone;
pub use timezone::*;
mod app_device_info;
pub use app_device_info::*;
mod sso_auth;
pub use sso_auth::*;
mod webview;
pub use webview::*;
mod maps;
pub use maps::*;
mod nfc;
pub use nfc::*;
mod health_data;
pub use health_data::*;
mod ar;
pub use ar::*;
mod wallet_pay;
pub use wallet_pay::*;

mod system_appearance;
pub use system_appearance::*;
mod native_dialogs_and_safe_area;
pub use native_dialogs_and_safe_area::*;
pub(crate) mod dialog_channel;
pub use dialog_channel::{DialogOutcome, FileDialogHandle};
mod mobile_and_wasm_dialogs;
pub use mobile_and_wasm_dialogs::{
    PlatformDialogHandler, clear_platform_dialog_handler, set_platform_dialog_handler,
};
#[cfg(target_os = "android")]
pub use mobile_and_wasm_dialogs::{
    cancel_all_android_file_dialogs, cancel_android_file_dialog, complete_android_file_dialog,
    fail_android_file_dialog, set_android_activity_result_bridge_enabled,
};
mod ios_scene_lifecycle;
pub use ios_scene_lifecycle::*;
mod carousel_snap;
pub use carousel_snap::*;

mod push_notifications;
pub use push_notifications::*;
mod incoming_share;
pub use incoming_share::*;
mod billing;
pub use billing::*;

mod camera;
pub use camera::*;
mod video_player;
pub use video_player::*;
mod audio_media;
pub use audio_media::*;
#[cfg(target_os = "android")]
pub(crate) mod android;
#[cfg(target_os = "ios")]
pub(crate) mod ios;
#[cfg(target_os = "android")]
pub(crate) use android::clear_and_describe_exception;

mod android_talkback;
pub use android_talkback::*;
mod android_ime;
pub use android_ime::*;

mod autostart;
pub use autostart::*;
mod file_association;
pub use file_association::*;
mod virtual_desktop;
pub use virtual_desktop::*;
mod quick_look;
pub use quick_look::*;
mod dock_menu;
pub mod jump_list;
pub use dock_menu::*;
mod mpris2;
pub use mpris2::*;
mod xdg_portal_adapters;
pub use xdg_portal_adapters::*;
mod secure_store_native;
pub use secure_store_native::*;
mod webrtc;
pub use webrtc::*;

mod smart_home;
pub use smart_home::*;
mod car_platform;
pub use car_platform::*;
mod wallet_pass;
pub use wallet_pass::*;
mod tracking_transparency;
pub use tracking_transparency::*;
mod vpn;
pub use vpn::*;
mod text_recognition;
pub use text_recognition::*;
mod screen_recording;
pub use screen_recording::*;
mod image_cropper;
pub use image_cropper::*;
mod geofence;
pub use geofence::*;
mod voip;
pub use voip::*;
mod usb_serial;
pub use usb_serial::*;
mod wifi;
pub use wifi::*;
mod android_system;
pub use android_system::*;
mod sqlite;
pub use sqlite::*;
