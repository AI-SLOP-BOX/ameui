pub use super::*;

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

pub fn finite_clamp(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() {
        return fallback;
    }
    let (lo, hi) = (min.min(max), min.max(max));
    value.clamp(lo, hi)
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
                script.push_str(&format!(" with prompt \"{}\"", super::escape_applescript_string(title)));
            }
            if let Some(dir) = &self.directory {
                script.push_str(&format!(
                    " default location POSIX file \"{}\"",
                    super::escape_applescript_string(&dir.display().to_string())
                ));
            }
            if !self.filters.is_empty() {
                let mut exts = Vec::new();
                for filter in &self.filters {
                    for ext in &filter.extensions {
                        exts.push(format!("\"{}\"", super::escape_applescript_string(ext.trim_start_matches('.'))));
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
            use std::os::windows::process::CommandExt;
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Sta", "-Command", &script])
                .creation_flags(0x0800_0000)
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
            let output = match cmd.output() {
                Ok(out) => out,
                Err(_) => {
                    let mut kcmd = std::process::Command::new("kdialog");
                    kcmd.arg("--getopenfilename");
                    kcmd.arg(
                        self.directory
                            .as_ref()
                            .map(|d| d.display().to_string())
                            .unwrap_or_else(|| ".".to_owned()),
                    );
                    if !self.filters.is_empty() {
                        let pats: Vec<String> = self
                            .filters
                            .iter()
                            .flat_map(|f| f.extensions.iter())
                            .map(|e| format!("*.{}", e.trim_start_matches('.')))
                            .collect();
                        if !pats.is_empty() {
                            kcmd.arg(pats.join(" "));
                        }
                    }
                    if let Some(title) = &self.title {
                        kcmd.arg("--title").arg(title);
                    }
                    kcmd.output().ok()?
                }
            };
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
                script.push_str(&format!(" with prompt \"{}\"", super::escape_applescript_string(title)));
            }
            if let Some(dir) = &self.directory {
                script.push_str(&format!(
                    " default location POSIX file \"{}\"",
                    super::escape_applescript_string(&dir.display().to_string())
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
            use std::os::windows::process::CommandExt;
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Sta", "-Command", &script])
                .creation_flags(0x0800_0000)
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
            let output = match cmd.output() {
                Ok(out) => out,
                Err(_) => {
                    let mut kcmd = std::process::Command::new("kdialog");
                    kcmd.arg("--getexistingdirectory");
                    kcmd.arg(
                        self.directory
                            .as_ref()
                            .map(|d| d.display().to_string())
                            .unwrap_or_else(|| ".".to_owned()),
                    );
                    if let Some(title) = &self.title {
                        kcmd.arg("--title").arg(title);
                    }
                    kcmd.output().ok()?
                }
            };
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
                script.push_str(&format!(" with prompt \"{}\"", super::escape_applescript_string(title)));
            }
            if let Some(dir) = &self.directory {
                script.push_str(&format!(
                    " default location POSIX file \"{}\"",
                    super::escape_applescript_string(&dir.display().to_string())
                ));
            }
            if let Some(file_name) = &self.file_name {
                script.push_str(&format!(
                    " default name \"{}\"",
                    super::escape_applescript_string(file_name)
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
            use std::os::windows::process::CommandExt;
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Sta", "-Command", &script])
                .creation_flags(0x0800_0000)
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
            match (&self.directory, &self.file_name) {
                (Some(dir), Some(file_name)) => {
                    cmd.arg(format!("--filename={}", dir.join(file_name).display()));
                }
                (Some(dir), None) => {
                    cmd.arg(format!("--filename={}/", dir.display()));
                }
                (None, Some(file_name)) => {
                    cmd.arg(format!("--filename={file_name}"));
                }
                (None, None) => {}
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
            let output = match cmd.output() {
                Ok(out) => out,
                Err(_) => {
                    let mut kcmd = std::process::Command::new("kdialog");
                    kcmd.arg("--getsavefilename");
                    let start = match (&self.directory, &self.file_name) {
                        (Some(d), Some(n)) => d.join(n).display().to_string(),
                        (Some(d), None) => d.display().to_string(),
                        (None, Some(n)) => n.clone(),
                        (None, None) => ".".to_owned(),
                    };
                    kcmd.arg(start);
                    if let Some(title) = &self.title {
                        kcmd.arg("--title").arg(title);
                    }
                    kcmd.output().ok()?
                }
            };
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
