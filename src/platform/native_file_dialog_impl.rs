use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

static FILE_DIALOG_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

pub(crate) struct FileDialogInFlightGuard;

impl FileDialogInFlightGuard {
    pub(crate) fn try_acquire() -> Option<Self> {
        FILE_DIALOG_IN_FLIGHT
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for FileDialogInFlightGuard {
    fn drop(&mut self) {
        FILE_DIALOG_IN_FLIGHT.store(false, Ordering::Release);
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

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn directory(&self) -> Option<&std::path::Path> {
        self.directory.as_deref()
    }

    pub fn file_name(&self) -> Option<&str> {
        self.file_name.as_deref()
    }

    pub fn filters(&self) -> &[FileDialogFilter] {
        &self.filters
    }

    /// Spawns the dialog asynchronously and invokes `on_complete` with the chosen path on finish.
    pub fn pick_file_async<F>(self, on_complete: F)
    where
        F: FnOnce(Option<std::path::PathBuf>) + Send + 'static,
    {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(path) = test_hooks::take_file() {
                on_complete(Some(path));
                return;
            }
            if let Some(res) =
                super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| h.pick_file(&self))
            {
                on_complete(res.ok().flatten());
                return;
            }
            wasm_bindgen_futures::spawn_local(async move {
                let result = super::mobile_and_wasm_dialogs::wasm::pick_file_async(&self)
                    .await
                    .ok()
                    .flatten();
                on_complete(result);
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(_guard) = FileDialogInFlightGuard::try_acquire() else {
                return;
            };
            std::thread::spawn(move || {
                let _guard = _guard;
                let result = self.pick_file();
                on_complete(result);
            });
        }
    }

    /// Spawns the save dialog asynchronously and invokes `on_complete` with the chosen destination path on finish.
    pub fn save_file_async<F>(self, on_complete: F)
    where
        F: FnOnce(Option<std::path::PathBuf>) + Send + 'static,
    {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(path) = test_hooks::take_save() {
                on_complete(Some(path));
                return;
            }
            if let Some(res) =
                super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| h.save_file(&self))
            {
                on_complete(res.ok().flatten());
                return;
            }
            wasm_bindgen_futures::spawn_local(async move {
                let result = super::mobile_and_wasm_dialogs::wasm::save_file_async(&self)
                    .await
                    .ok()
                    .flatten();
                on_complete(result);
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(_guard) = FileDialogInFlightGuard::try_acquire() else {
                return;
            };
            std::thread::spawn(move || {
                let _guard = _guard;
                let result = self.save_file();
                on_complete(result);
            });
        }
    }

    /// Spawns the folder-picker dialog asynchronously and invokes `on_complete` with the chosen directory path on finish.
    pub fn pick_folder_async<F>(self, on_complete: F)
    where
        F: FnOnce(Option<std::path::PathBuf>) + Send + 'static,
    {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(path) = test_hooks::take_folder() {
                on_complete(Some(path));
                return;
            }
            if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
                h.pick_folder(&self)
            }) {
                on_complete(res.ok().flatten());
                return;
            }
            wasm_bindgen_futures::spawn_local(async move {
                let result = super::mobile_and_wasm_dialogs::wasm::pick_folder_async(&self)
                    .await
                    .ok()
                    .flatten();
                on_complete(result);
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(_guard) = FileDialogInFlightGuard::try_acquire() else {
                return;
            };
            std::thread::spawn(move || {
                let _guard = _guard;
                let result = self.pick_folder();
                on_complete(result);
            });
        }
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
                script.push_str(&format!(
                    " with prompt \"{}\"",
                    super::escape_applescript_string(title)
                ));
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
                        exts.push(format!(
                            "\"{}\"",
                            super::escape_applescript_string(ext.trim_start_matches('.'))
                        ));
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
            self.pick_file_result().ok().flatten()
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
                script.push_str(&format!(
                    " with prompt \"{}\"",
                    super::escape_applescript_string(title)
                ));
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
            self.pick_folder_result().ok().flatten()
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
                script.push_str(&format!(
                    " with prompt \"{}\"",
                    super::escape_applescript_string(title)
                ));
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
            self.save_file_result().ok().flatten()
        }
    }
}
