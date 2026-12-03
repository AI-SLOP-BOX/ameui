use crate::event::KeyModifiers;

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
    // Mobile targets have no native message dialog yet; the stored message is
    // read by every desktop backend that implements `show`.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "windows", target_os = "linux")),
        allow(dead_code)
    )]
    message: String,
    level: MessageDialogLevel,
    buttons: MessageDialogButtons,
}

#[cfg(test)]
mod high_contrast_tests {
    use super::detect_os_high_contrast;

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
    fn detect_os_high_contrast_honors_env_override() {
        let previous = std::env::var("AMEUI_HIGH_CONTRAST").ok();
        unsafe {
            std::env::set_var("AMEUI_HIGH_CONTRAST", "1");
        }
        assert!(detect_os_high_contrast(), "env override should win");
        unsafe {
            match previous {
                Some(value) => std::env::set_var("AMEUI_HIGH_CONTRAST", value),
                None => std::env::remove_var("AMEUI_HIGH_CONTRAST"),
            }
        }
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

mod scroll_and_dialogs;
pub use scroll_and_dialogs::*;
mod native_dialogs_and_safe_area;
pub use native_dialogs_and_safe_area::*;
