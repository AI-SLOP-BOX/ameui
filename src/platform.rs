//! Platform conventions used by Ame's shared desktop interaction layer.
//!
//! These are semantic policies (for example, “primary shortcut modifier”), not
//! rendering backends. UI and language code should ask for a policy instead of
//! branching on the operating system at each interaction site.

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

impl ScrollPhysics {
    /// A touch-oriented profile with a longer glide than desktop wheel input.
    /// The same profile is used on iOS and Android until device-specific
    /// measurements justify separate defaults.
    pub const fn mobile() -> Self {
        Self {
            delta_scale: 1.0,
            velocity_blend: 0.42,
            decay_seconds: 0.48,
            stop_velocity: 7.0,
            max_velocity: 6000.0,
        }
    }

    pub const fn for_platform(platform: DesktopPlatform) -> Self {
        match platform {
            DesktopPlatform::MacOs => Self {
                delta_scale: 1.0,
                velocity_blend: 0.58,
                decay_seconds: 0.38,
                stop_velocity: 8.0,
                max_velocity: 5000.0,
            },
            DesktopPlatform::Windows => Self {
                delta_scale: 1.0,
                velocity_blend: 0.68,
                decay_seconds: 0.22,
                stop_velocity: 14.0,
                max_velocity: 4200.0,
            },
            DesktopPlatform::Ios => Self::mobile(),
            DesktopPlatform::Linux | DesktopPlatform::Other => Self {
                delta_scale: 1.0,
                velocity_blend: 0.62,
                decay_seconds: 0.28,
                stop_velocity: 10.0,
                max_velocity: 4500.0,
            },
        }
    }

    pub const fn current() -> Self {
        #[cfg(any(target_os = "ios", target_os = "android"))]
        {
            Self::mobile()
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            Self::for_platform(DesktopPlatform::current())
        }
    }

    pub(crate) fn normalized(self) -> Self {
        Self {
            delta_scale: finite_clamp(self.delta_scale, 0.1, 4.0, 1.0),
            velocity_blend: finite_clamp(self.velocity_blend, 0.0, 1.0, 0.62),
            decay_seconds: finite_clamp(self.decay_seconds, 0.05, 2.0, 0.28),
            stop_velocity: finite_clamp(self.stop_velocity, 1.0, 200.0, 10.0),
            max_velocity: finite_clamp(self.max_velocity, 100.0, 20_000.0, 4500.0),
        }
    }
}

fn finite_clamp(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

impl DesktopPlatform {
    pub const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "ios")]
        {
            Self::Ios
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            Self::Other
        }
    }

    pub const fn is_primary_modifier(self, modifiers: KeyModifiers) -> bool {
        match self {
            Self::MacOs | Self::Ios => modifiers.super_key,
            Self::Windows | Self::Linux | Self::Other => modifiers.control,
        }
    }

    /// macOS users expect Option+Arrow for word movement; Windows and Linux
    /// conventionally use Control+Arrow.
    pub const fn is_word_modifier(self, modifiers: KeyModifiers) -> bool {
        match self {
            Self::MacOs | Self::Ios => modifiers.alt,
            Self::Windows | Self::Linux | Self::Other => modifiers.control,
        }
    }
}

/// A filter specification for native file dialogs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogFilter {
    pub name: String,
    pub extensions: Vec<String>,
}

impl FileDialogFilter {
    pub fn new(name: impl Into<String>, extensions: &[&str]) -> Self {
        Self {
            name: name.into(),
            extensions: extensions.iter().map(|s| s.to_string()).collect(),
        }
    }
}

/// Test-only one-shot overrides for the file and folder dialogs.
///
/// Setting an override makes the next matching native dialog return the
/// scripted result instead of prompting the user. Overrides are consumed
/// once: a second call without setting the override again uses the real
/// dialog. Intended for headless UI tests where blocking on a human-driven
/// dialog is not possible; do not rely on these in production code.
///
/// Tests that exercise dialogs in parallel within one process should set
/// their scripted result immediately before triggering the action that
/// opens the dialog.
pub mod test_hooks {
    use std::path::PathBuf;
    use std::sync::Mutex;

    static NEXT_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
    static NEXT_SAVE: Mutex<Option<PathBuf>> = Mutex::new(None);
    static NEXT_FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

    /// Next `pick_file` (or `pick_file_async`) returns `path` without prompting.
    pub fn set_next_file_dialog(path: impl Into<PathBuf>) {
        *NEXT_FILE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(path.into());
    }

    /// Next `save_file` (or `save_file_async`) returns `path` without prompting.
    pub fn set_next_save_dialog(path: impl Into<PathBuf>) {
        *NEXT_SAVE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(path.into());
    }

    /// Next `pick_folder` (or `pick_folder_async`) returns `path` without prompting.
    pub fn set_next_folder_dialog(path: impl Into<PathBuf>) {
        *NEXT_FOLDER
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(path.into());
    }

    /// Clear every scripted override. Useful between tests sharing a process.
    pub fn clear() {
        *NEXT_FILE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = None;
        *NEXT_SAVE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = None;
        *NEXT_FOLDER
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = None;
    }

    pub(crate) fn take_file() -> Option<PathBuf> {
        NEXT_FILE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }

    pub(crate) fn take_save() -> Option<PathBuf> {
        NEXT_SAVE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }

    pub(crate) fn take_folder() -> Option<PathBuf> {
        NEXT_FOLDER
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }
}

/// Platform-native file picker and saver dialog.
#[derive(Debug, Default, Clone)]
pub struct NativeFileDialog {
    title: Option<String>,
    directory: Option<std::path::PathBuf>,
    file_name: Option<String>,
    filters: Vec<FileDialogFilter>,
}

impl NativeFileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn set_directory(mut self, directory: impl Into<std::path::PathBuf>) -> Self {
        self.directory = Some(directory.into());
        self
    }

    pub fn set_file_name(mut self, file_name: impl Into<String>) -> Self {
        self.file_name = Some(file_name.into());
        self
    }

    pub fn add_filter(mut self, name: impl Into<String>, extensions: &[&str]) -> Self {
        self.filters.push(FileDialogFilter::new(name, extensions));
        self
    }

    /// Spawns the dialog asynchronously on a background thread and invokes `on_complete` with the chosen path on finish.
    pub fn pick_file_async<F>(self, on_complete: F)
    where
        F: FnOnce(Option<std::path::PathBuf>) + Send + 'static,
    {
        std::thread::spawn(move || {
            let result = self.pick_file();
            on_complete(result);
        });
    }

    /// Spawns the save dialog asynchronously on a background thread and invokes `on_complete` with the chosen destination path on finish.
    pub fn save_file_async<F>(self, on_complete: F)
    where
        F: FnOnce(Option<std::path::PathBuf>) + Send + 'static,
    {
        std::thread::spawn(move || {
            let result = self.save_file();
            on_complete(result);
        });
    }

    /// Spawns the folder-picker dialog asynchronously on a background thread and invokes `on_complete` with the chosen directory path on finish.
    pub fn pick_folder_async<F>(self, on_complete: F)
    where
        F: FnOnce(Option<std::path::PathBuf>) + Send + 'static,
    {
        std::thread::spawn(move || {
            let result = self.pick_folder();
            on_complete(result);
        });
    }

    /// Synchronously prompts the user to select an existing file.
    pub fn pick_file(&self) -> Option<std::path::PathBuf> {
        if let Some(path) = test_hooks::take_file() {
            return Some(path);
        }
        #[cfg(target_os = "macos")]
        {
            let mut script = String::from("choose file");
            if let Some(title) = &self.title {
                script.push_str(&format!(" with prompt \"{}\"", title.replace('\"', "\\\"")));
            }
            if !self.filters.is_empty() {
                let mut exts = Vec::new();
                for filter in &self.filters {
                    for ext in &filter.extensions {
                        exts.push(format!("\"{}\"", ext.trim_start_matches('.')));
                    }
                }
                if !exts.is_empty() {
                    script.push_str(&format!(" of type {{{}}}", exts.join(", ")));
                }
            }
            script.push_str(" as «class furl»");
            let output = std::process::Command::new("osascript")
                .arg("-e")
                .arg(format!("POSIX path of ({script})"))
                .output()
                .ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(target_os = "windows")]
        {
            // Windows PowerShell OpenFileDialog fallback
            let mut script = String::from(
                "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.OpenFileDialog;",
            );
            if let Some(title) = &self.title {
                script.push_str(&format!(" $f.Title = '{}';", title.replace('\'', "''")));
            }
            if let Some(dir) = &self.directory {
                script.push_str(&format!(
                    " $f.InitialDirectory = '{}';",
                    dir.display().to_string().replace('\'', "''")
                ));
            }
            if !self.filters.is_empty() {
                let filter_str = self
                    .filters
                    .iter()
                    .map(|f| {
                        format!(
                            "{}|{}",
                            f.name,
                            f.extensions
                                .iter()
                                .map(|e| format!("*.{}", e.trim_start_matches('.')))
                                .collect::<Vec<_>>()
                                .join(";")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("|");
                script.push_str(&format!(
                    " $f.Filter = '{}';",
                    filter_str.replace('\'', "''")
                ));
            }
            script.push_str(" if ($f.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $f.FileName }");
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .output()
                .ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(target_os = "linux")]
        {
            // Linux zenity fallback
            let mut cmd = std::process::Command::new("zenity");
            cmd.arg("--file-selection");
            if let Some(title) = &self.title {
                cmd.arg(format!("--title={title}"));
            }
            if let Some(dir) = &self.directory {
                cmd.arg(format!("--filename={}/", dir.display()));
            }
            for filter in &self.filters {
                let pattern = filter
                    .extensions
                    .iter()
                    .map(|e| format!("*.{}", e.trim_start_matches('.')))
                    .collect::<Vec<_>>()
                    .join(" ");
                cmd.arg(format!("--file-filter={} | {}", filter.name, pattern));
            }
            let output = cmd.output().ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            None
        }
    }

    /// Synchronously prompts the user to select an existing directory/folder.
    pub fn pick_folder(&self) -> Option<std::path::PathBuf> {
        if let Some(path) = test_hooks::take_folder() {
            return Some(path);
        }
        #[cfg(target_os = "macos")]
        {
            let mut script = String::from("choose folder");
            if let Some(title) = &self.title {
                script.push_str(&format!(" with prompt \"{}\"", title.replace('\"', "\\\"")));
            }
            if let Some(dir) = &self.directory {
                script.push_str(&format!(
                    " default location POSIX file \"{}\"",
                    dir.display().to_string().replace('\"', "\\\"")
                ));
            }
            script.push_str(" as «class furl»");
            let output = std::process::Command::new("osascript")
                .arg("-e")
                .arg(format!("POSIX path of ({script})"))
                .output()
                .ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(target_os = "windows")]
        {
            let mut script = String::from(
                "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.FolderBrowserDialog;",
            );
            if let Some(title) = &self.title {
                script.push_str(&format!(
                    " $f.Description = '{}';",
                    title.replace('\'', "''")
                ));
            }
            if let Some(dir) = &self.directory {
                script.push_str(&format!(
                    " $f.SelectedPath = '{}';",
                    dir.display().to_string().replace('\'', "''")
                ));
            }
            script.push_str(" if ($f.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $f.SelectedPath }");
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .output()
                .ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(target_os = "linux")]
        {
            let mut cmd = std::process::Command::new("zenity");
            cmd.arg("--file-selection").arg("--directory");
            if let Some(title) = &self.title {
                cmd.arg(format!("--title={title}"));
            }
            if let Some(dir) = &self.directory {
                cmd.arg(format!("--filename={}/", dir.display()));
            }
            let output = cmd.output().ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            None
        }
    }

    /// Synchronously prompts the user for a destination file path.
    pub fn save_file(&self) -> Option<std::path::PathBuf> {
        if let Some(path) = test_hooks::take_save() {
            return Some(path);
        }
        #[cfg(target_os = "macos")]
        {
            let mut script = String::from("choose file name");
            if let Some(title) = &self.title {
                script.push_str(&format!(" with prompt \"{}\"", title.replace('\"', "\\\"")));
            }
            if let Some(file_name) = &self.file_name {
                script.push_str(&format!(
                    " default name \"{}\"",
                    file_name.replace('\"', "\\\"")
                ));
            }
            script.push_str(" as «class furl»");
            let output = std::process::Command::new("osascript")
                .arg("-e")
                .arg(format!("POSIX path of ({script})"))
                .output()
                .ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(target_os = "windows")]
        {
            let mut script = String::from(
                "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.SaveFileDialog;",
            );
            if let Some(title) = &self.title {
                script.push_str(&format!(" $f.Title = '{}';", title.replace('\'', "''")));
            }
            if let Some(name) = &self.file_name {
                script.push_str(&format!(" $f.FileName = '{}';", name.replace('\'', "''")));
            }
            if let Some(dir) = &self.directory {
                script.push_str(&format!(
                    " $f.InitialDirectory = '{}';",
                    dir.display().to_string().replace('\'', "''")
                ));
            }
            script.push_str(" if ($f.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $f.FileName }");
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .output()
                .ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(target_os = "linux")]
        {
            let mut cmd = std::process::Command::new("zenity");
            cmd.arg("--file-selection")
                .arg("--save")
                .arg("--confirm-overwrite");
            if let Some(title) = &self.title {
                cmd.arg(format!("--title={title}"));
            }
            if let Some(file_name) = &self.file_name {
                cmd.arg(format!("--filename={file_name}"));
            }
            let output = cmd.output().ok()?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !path_str.is_empty() {
                    return Some(std::path::PathBuf::from(path_str));
                }
            }
            None
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            None
        }
    }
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

impl NativeMessageDialog {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            title: None,
            message: message.into(),
            level: MessageDialogLevel::Info,
            buttons: MessageDialogButtons::Ok,
        }
    }

    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn set_level(mut self, level: MessageDialogLevel) -> Self {
        self.level = level;
        self
    }

    pub fn set_buttons(mut self, buttons: MessageDialogButtons) -> Self {
        self.buttons = buttons;
        self
    }

    /// Spawns the dialog asynchronously on a background thread and invokes `on_complete` with true if confirmed (Ok/Yes) or false (Cancel/No/Dismissed).
    pub fn show_async<F>(self, on_complete: F)
    where
        F: FnOnce(bool) + Send + 'static,
    {
        std::thread::spawn(move || {
            let result = self.show();
            on_complete(result);
        });
    }

    /// Synchronously prompts the user with the message box. Returns true if confirmed (Ok/Yes), false otherwise.
    pub fn show(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            let title = self.title.as_deref().unwrap_or("Alert");
            let icon_str = match self.level {
                MessageDialogLevel::Info => "note",
                MessageDialogLevel::Warning => "caution",
                MessageDialogLevel::Error => "stop",
            };
            let buttons_str = match self.buttons {
                MessageDialogButtons::Ok => "buttons {\"OK\"} default button \"OK\"",
                MessageDialogButtons::OkCancel => {
                    "buttons {\"Cancel\", \"OK\"} default button \"OK\" cancel button \"Cancel\""
                }
                MessageDialogButtons::YesNo => {
                    "buttons {\"No\", \"Yes\"} default button \"Yes\" cancel button \"No\""
                }
            };
            let script = format!(
                "display dialog \"{}\" with title \"{}\" with icon {} {}",
                self.message.replace('\"', "\\\""),
                title.replace('\"', "\\\""),
                icon_str,
                buttons_str,
            );
            let output = std::process::Command::new("osascript")
                .arg("-e")
                .arg(&script)
                .output()
                .ok();
            if let Some(output) = output
                && output.status.success()
            {
                let out = String::from_utf8_lossy(&output.stdout);
                return out.contains("OK") || out.contains("Yes");
            }
            false
        }
        #[cfg(target_os = "windows")]
        {
            let title = self.title.as_deref().unwrap_or("Alert");
            let icon = match self.level {
                MessageDialogLevel::Info => "[System.Windows.Forms.MessageBoxIcon]::Information",
                MessageDialogLevel::Warning => "[System.Windows.Forms.MessageBoxIcon]::Warning",
                MessageDialogLevel::Error => "[System.Windows.Forms.MessageBoxIcon]::Error",
            };
            let buttons = match self.buttons {
                MessageDialogButtons::Ok => "[System.Windows.Forms.MessageBoxButtons]::OK",
                MessageDialogButtons::OkCancel => {
                    "[System.Windows.Forms.MessageBoxButtons]::OKCancel"
                }
                MessageDialogButtons::YesNo => "[System.Windows.Forms.MessageBoxButtons]::YesNo",
            };
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.MessageBox]::Show('{}', '{}', {}, {})",
                self.message.replace('\'', "''"),
                title.replace('\'', "''"),
                buttons,
                icon
            );
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .output()
                .ok();
            if let Some(output) = output {
                if output.status.success() {
                    let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    return out == "OK" || out == "Yes";
                }
            }
            false
        }
        #[cfg(target_os = "linux")]
        {
            let mut cmd = std::process::Command::new("zenity");
            match self.level {
                MessageDialogLevel::Info => cmd.arg("--info"),
                MessageDialogLevel::Warning => cmd.arg("--warning"),
                MessageDialogLevel::Error => cmd.arg("--error"),
            };
            cmd.arg(format!("--text={}", self.message));
            if let Some(title) = &self.title {
                cmd.arg(format!("--title={title}"));
            }
            if self.buttons == MessageDialogButtons::OkCancel
                || self.buttons == MessageDialogButtons::YesNo
            {
                cmd = std::process::Command::new("zenity");
                cmd.arg("--question")
                    .arg(format!("--text={}", self.message));
                if let Some(title) = &self.title {
                    cmd.arg(format!("--title={title}"));
                }
                if self.buttons == MessageDialogButtons::OkCancel {
                    cmd.arg("--ok-label=OK").arg("--cancel-label=Cancel");
                } else {
                    cmd.arg("--ok-label=Yes").arg("--cancel-label=No");
                }
            }
            let output = cmd.output().ok();
            if let Some(output) = output {
                return output.status.success();
            }
            false
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            false
        }
    }
}

/// OS-level safe area insets in logical pixels: the notch/Dynamic Island and
/// home indicator bands on iOS, zero on every other platform. Ame adds these
/// to the host's [`crate::app::App::viewport_insets`] automatically, so hosts
/// must not include the safe area in their own insets.
pub fn safe_area_insets() -> crate::view::EdgeInsets {
    #[cfg(target_os = "ios")]
    {
        crate::platform::ios::key_window_safe_area_insets().unwrap_or_default()
    }
    #[cfg(not(target_os = "ios"))]
    {
        crate::view::EdgeInsets::default()
    }
}

#[cfg(target_os = "ios")]
pub(crate) mod ios {
    //! UIKit bridge helpers. The types come from the same objc2 crates winit
    //! uses, so no second Objective-C runtime is introduced.

    use crate::view::EdgeInsets;

    /// Reads the key window's safe area insets in logical pixels. Returns
    /// `None` before UIKit has a key window (for example during launch).
    pub(crate) fn key_window_safe_area_insets() -> Option<EdgeInsets> {
        use objc2_ui_kit::UIApplication;

        use objc2_foundation::MainThreadMarker;

        let Some(marker) = MainThreadMarker::new() else {
            // Safe-area queries must run on the main thread; the event loop
            // guarantees this for every redraw.
            return None;
        };
        let application = UIApplication::sharedApplication(marker);
        #[allow(deprecated)] // keyWindow is the practical pre-scene API here.
        let key_window = unsafe { application.keyWindow() }?;
        let insets = key_window.safeAreaInsets();
        let scale = key_window.screen().scale();
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        Some(EdgeInsets {
            top: (insets.top / scale).ceil().max(0.0) as u32,
            right: (insets.right / scale).ceil().max(0.0) as u32,
            bottom: (insets.bottom / scale).ceil().max(0.0) as u32,
            left: (insets.left / scale).ceil().max(0.0) as u32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_platforms_map_primary_and_word_modifiers() {
        let command = KeyModifiers {
            super_key: true,
            ..Default::default()
        };
        let control = KeyModifiers {
            control: true,
            ..Default::default()
        };
        let option = KeyModifiers {
            alt: true,
            ..Default::default()
        };

        assert!(DesktopPlatform::MacOs.is_primary_modifier(command));
        assert!(!DesktopPlatform::MacOs.is_primary_modifier(control));
        assert!(DesktopPlatform::MacOs.is_word_modifier(option));
        for platform in [DesktopPlatform::Windows, DesktopPlatform::Linux] {
            assert!(platform.is_primary_modifier(control));
            assert!(!platform.is_primary_modifier(command));
            assert!(platform.is_word_modifier(control));
            assert!(!platform.is_word_modifier(option));
        }
    }

    #[test]
    fn desktop_scroll_profiles_have_os_specific_glide_decay() {
        let mac = ScrollPhysics::for_platform(DesktopPlatform::MacOs);
        let windows = ScrollPhysics::for_platform(DesktopPlatform::Windows);
        let linux = ScrollPhysics::for_platform(DesktopPlatform::Linux);
        assert!(mac.decay_seconds > linux.decay_seconds);
        assert!(linux.decay_seconds > windows.decay_seconds);
        assert!(mac.stop_velocity <= linux.stop_velocity);
        assert!(linux.stop_velocity <= windows.stop_velocity);
    }

    #[test]
    fn custom_scroll_physics_are_kept_inside_safe_ranges() {
        let physics = ScrollPhysics {
            delta_scale: f32::NAN,
            velocity_blend: 4.0,
            decay_seconds: -1.0,
            stop_velocity: 0.0,
            max_velocity: f32::INFINITY,
        }
        .normalized();
        assert_eq!(physics.delta_scale, 1.0);
        assert_eq!(physics.velocity_blend, 1.0);
        assert_eq!(physics.decay_seconds, 0.05);
        assert_eq!(physics.stop_velocity, 1.0);
        assert_eq!(physics.max_velocity, 4500.0);
    }

    #[test]
    fn file_dialog_builder_stores_properties() {
        let dialog = NativeFileDialog::new()
            .set_title("Open Project")
            .set_directory(std::path::PathBuf::from("/tmp"))
            .set_file_name("config.json")
            .add_filter("JSON Files", &["json"]);
        assert_eq!(dialog.title.as_deref(), Some("Open Project"));
        assert_eq!(
            dialog.directory.as_deref(),
            Some(std::path::Path::new("/tmp"))
        );
        assert_eq!(dialog.file_name.as_deref(), Some("config.json"));
        assert_eq!(dialog.filters.len(), 1);
        assert_eq!(dialog.filters[0].name, "JSON Files");
        assert_eq!(dialog.filters[0].extensions, vec!["json".to_string()]);
    }

    #[test]
    fn test_hooks_inject_scripted_file_results() {
        use std::path::PathBuf;
        test_hooks::clear();
        test_hooks::set_next_file_dialog(PathBuf::from("/tmp/scripted-open.ame"));
        assert_eq!(
            NativeFileDialog::new().pick_file(),
            Some(PathBuf::from("/tmp/scripted-open.ame"))
        );
        // One-shot: the override is consumed.
        assert_eq!(test_hooks::take_file(), None);
        test_hooks::set_next_save_dialog(PathBuf::from("/tmp/scripted-save.ameproj"));
        assert_eq!(
            NativeFileDialog::new().save_file(),
            Some(PathBuf::from("/tmp/scripted-save.ameproj"))
        );
        test_hooks::set_next_folder_dialog(PathBuf::from("/tmp/scripted-folder"));
        assert_eq!(
            NativeFileDialog::new().pick_folder(),
            Some(PathBuf::from("/tmp/scripted-folder"))
        );
        test_hooks::clear();
    }

    #[test]
    fn message_dialog_builder_stores_properties() {
        let dialog = NativeMessageDialog::new("Are you sure?")
            .set_title("Confirm Exit")
            .set_level(MessageDialogLevel::Warning)
            .set_buttons(MessageDialogButtons::OkCancel);
        assert_eq!(dialog.message, "Are you sure?");
        assert_eq!(dialog.title.as_deref(), Some("Confirm Exit"));
        assert_eq!(dialog.level, MessageDialogLevel::Warning);
        assert_eq!(dialog.buttons, MessageDialogButtons::OkCancel);
    }
}

/// Detects whether the current OS theme requests high-contrast rendering.
///
/// On Linux/Freedesktop the signal is the `HighContrast` Xsettings property
/// exposed by GTK-based environments; on KDE Plasma the `kdeglobals`
/// `Contrast` value is ≥ 3 when high contrast is enabled. On Windows the
/// registry flag under `HKCU\Control Panel\Accessibility\HighContrast` is
/// checked via a shell-out to `reg query` (the public API surface winit does
/// not yet expose). On macOS and iOS there is no public high-contrast API
/// detectable at build time.
///
/// The check is intentionally best-effort: any parse failure or missing
/// configuration falls back to `false` (non-high-contrast), matching the
/// default appearance.
pub fn detect_os_high_contrast() -> bool {
    use std::sync::OnceLock;
    static CACHED: OnceLock<bool> = OnceLock::new();
    if let Ok(value) = std::env::var("AMEUI_HIGH_CONTRAST") {
        let normalized = value.trim().to_ascii_lowercase();
        return matches!(normalized.as_str(), "1" | "true" | "yes" | "on");
    }
    if let Some(cached) = CACHED.get() {
        return *cached;
    }
    let detected = detect_os_high_contrast_uncached();
    let _ = CACHED.set(detected);
    detected
}

fn detect_os_high_contrast_uncached() -> bool {
    #[cfg(target_os = "linux")]
    {
        // 2) Xsettings property used by GTK-based desktops (GNOME/MATE/Cinnamon/Budgie).
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let xdg_config = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".config")));
        if let Some(dir) = xdg_config {
            if let Ok(contents) = std::fs::read_to_string(dir.join("gtk-3.0/settings.ini")) {
                if parse_gtk_settings_bool(&contents, "gtk-application-prefer-dark-theme")
                    .unwrap_or(false)
                    && contents.contains("HighContrast")
                {
                    return true;
                }
            }
            // Plain settings.ini string used by many setups.
            for candidate in [
                dir.join("gtk-3.0/settings.ini"),
                dir.join("gtk-4.0/settings.ini"),
                dir.join("kdeglobals"),
                dir.join("xsettingsd.conf"),
            ] {
                if let Ok(contents) = std::fs::read_to_string(&candidate) {
                    if contents.contains("HighContrast")
                        || contents.contains("High-Contrast")
                        || contents.contains("HighContrastInverse")
                    {
                        return true;
                    }
                    // KDE Plasma: `[KDE]\nColorScheme=HighContrastWhite` etc.
                    if let Some(line) = contents.lines().find_map(|l| {
                        let trimmed = l.trim();
                        if trimmed.starts_with("ColorScheme=") {
                            Some(
                                trimmed
                                    .trim_start_matches("ColorScheme=")
                                    .to_ascii_lowercase(),
                            )
                        } else {
                            None
                        }
                    }) {
                        if line.contains("highcontrast") || line.contains("high-contrast") {
                            return true;
                        }
                    }
                    // KDE Plasma stores contrast as an integer in kdeglobals
                    // (1 = normal, 4 = maximum contrast).
                    if candidate.ends_with("kdeglobals") {
                        for line in contents.lines() {
                            if let Some(value) = line.trim().strip_prefix("Contrast=")
                                && let Ok(level) = value.trim().parse::<i32>()
                                && level >= 3
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        // 3) Xsettings via xprop if available — best-effort, only when present.
        if let Ok(output) = std::process::Command::new("xprop")
            .args(["-root", "_XSETTINGS_SETTINGS"])
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
            if stdout.contains("highcontrast") {
                return true;
            }
        }
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        // HKCU\Control Panel\Accessibility\HighContrast\Flags — bit 0x1 set
        // means high-contrast active. Shell out to `reg query` rather than
        // adding a registry dependency. Gated behind `cfg(windows)`.
        if let Ok(output) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Control Panel\Accessibility\HighContrast",
                "/v",
                "Flags",
            ])
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(line) = stdout.lines().find(|l| l.contains("Flags")) {
                let value = line
                    .split("REG_")
                    .nth(1)
                    .and_then(|s| s.split_whitespace().nth(1));
                if let Some(raw) = value {
                    if let Ok(flags) = u32::from_str_radix(raw.trim_start_matches("0x"), 16) {
                        return flags & 0x1 != 0;
                    }
                }
            }
        }
        return false;
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
fn parse_gtk_settings_bool(contents: &str, key: &str) -> Option<bool> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&format!("{key}=")) {
            let v = rest.trim().to_ascii_lowercase();
            return Some(matches!(v.as_str(), "1" | "true" | "yes"));
        }
    }
    None
}

#[cfg(test)]
mod high_contrast_tests {
    use super::detect_os_high_contrast;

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
