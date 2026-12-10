use std::path::PathBuf;

use super::*;

#[cfg(target_os = "linux")]
fn run_linux_dialog(
    zenity_args: &[String],
    kdialog_args: &[String],
) -> Result<std::process::Output, String> {
    match std::process::Command::new("zenity").args(zenity_args).output() {
        Ok(output) => Ok(output),
        Err(zenity_err) => std::process::Command::new("kdialog")
            .args(kdialog_args)
            .output()
            .map_err(|kdialog_err| {
                format!(
                    "failed to launch file dialog (`zenity`: {zenity_err}; `kdialog`: {kdialog_err})"
                )
            }),
    }
}

#[cfg(target_os = "linux")]
fn parse_linux_single(output: std::process::Output) -> Result<Option<PathBuf>, String> {
    if output.status.success() {
        let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok((!path_str.is_empty()).then(|| PathBuf::from(path_str)));
    }
    // Exit code 1 from zenity/kdialog is normal user cancellation.
    if output.status.code() == Some(1) {
        return Ok(None);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        Ok(None)
    } else {
        Err(stderr)
    }
}

#[cfg(target_os = "linux")]
fn parse_linux_multi(output: std::process::Output) -> Result<Vec<PathBuf>, String> {
    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Ok(stdout
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect());
    }
    if output.status.code() == Some(1) {
        return Ok(Vec::new());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        Ok(Vec::new())
    } else {
        Err(stderr)
    }
}

impl NativeFileDialog {
    /// Synchronously prompts the user to select one or more existing files (#127).
    pub fn pick_files(&self) -> Vec<PathBuf> {
        self.pick_files_result().unwrap_or_default()
    }

    pub(crate) fn pick_file_result(&self) -> Result<Option<PathBuf>, String> {
        if let Some(path) = test_hooks::take_file() {
            return Ok(Some(path));
        }
        if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
            h.pick_file(self)
        }) {
            return res;
        }
        #[cfg(target_os = "linux")]
        {
            let mut zargs = vec!["--file-selection".to_owned()];
            if let Some(title) = &self.title {
                zargs.push(format!("--title={title}"));
            }
            if let Some(dir) = &self.directory {
                zargs.push(format!("--filename={}/", dir.display()));
            }
            for filter in &self.filters {
                let pattern = filter
                    .extensions
                    .iter()
                    .map(|e| format!("*.{}", e.trim_start_matches('.')))
                    .collect::<Vec<_>>()
                    .join(" ");
                zargs.push(format!("--file-filter={} | {}", filter.name, pattern));
            }
            let mut kargs = vec![
                "--getopenfilename".to_owned(),
                self.directory
                    .as_ref()
                    .map(|d| d.display().to_string())
                    .unwrap_or_else(|| ".".to_owned()),
            ];
            if !self.filters.is_empty() {
                let pats: Vec<String> = self
                    .filters
                    .iter()
                    .flat_map(|f| f.extensions.iter())
                    .map(|e| format!("*.{}", e.trim_start_matches('.')))
                    .collect();
                if !pats.is_empty() {
                    kargs.push(pats.join(" "));
                }
            }
            if let Some(title) = &self.title {
                kargs.push("--title".to_owned());
                kargs.push(title.clone());
            }
            let output = run_linux_dialog(&zargs, &kargs)?;
            parse_linux_single(output)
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
                let exts: Vec<String> = self
                    .filters
                    .iter()
                    .flat_map(|f| f.extensions.iter())
                    .map(|e| {
                        format!(
                            "\"{}\"",
                            super::escape_applescript_string(e.trim_start_matches('.'))
                        )
                    })
                    .collect();
                if !exts.is_empty() {
                    script.push_str(&format!(" of type {{{}}}", exts.join(", ")));
                }
            }
            script.push_str(" as «class furl»");
            let output = std::process::Command::new("osascript")
                .arg("-e")
                .arg(format!("POSIX path of ({script})"))
                .output()
                .map_err(|e| format!("failed to launch osascript: {e}"))?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Ok((!path_str.is_empty()).then(|| PathBuf::from(path_str)));
            }
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.contains("-128") || stderr.is_empty() {
                Ok(None)
            } else {
                Err(stderr)
            }
        }
        #[cfg(target_os = "windows")]
        {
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
                .map_err(|e| format!("failed to launch powershell: {e}"))?;
            if output.status.success() {
                let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Ok((!path_str.is_empty()).then(|| PathBuf::from(path_str)));
            }
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.is_empty() {
                Ok(None)
            } else {
                Err(stderr)
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
                h.pick_file(self)
            }) {
                return res;
            }
            #[cfg(target_os = "android")]
            {
                let outcome = super::mobile_and_wasm_dialogs::android::run_file_dialog(
                    self,
                    super::mobile_and_wasm_dialogs::AndroidDialogKind::PickFile,
                )?;
                return super::mobile_and_wasm_dialogs::android::outcome_to_single(outcome);
            }
            #[cfg(target_os = "ios")]
            {
                return Err("iOS file dialog handler is not registered; call set_platform_dialog_handler from the UIKit host".to_owned());
            }
            #[cfg(target_arch = "wasm32")]
            {
                return Err("synchronous file picker is not supported on wasm32; use pick_file_async, pick_file_handle, or pick_file_ui".to_owned());
            }
            #[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
            {
                Err("native file dialog is not supported on this platform".to_owned())
            }
        }
    }

    pub(crate) fn pick_files_result(&self) -> Result<Vec<PathBuf>, String> {
        if let Some(path) = test_hooks::take_file() {
            return Ok(vec![path]);
        }
        if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
            h.pick_files(self)
        }) {
            return res;
        }
        #[cfg(target_os = "linux")]
        {
            let mut zargs = vec![
                "--file-selection".to_owned(),
                "--multiple".to_owned(),
                "--separator=\n".to_owned(),
            ];
            if let Some(title) = &self.title {
                zargs.push(format!("--title={title}"));
            }
            if let Some(dir) = &self.directory {
                zargs.push(format!("--filename={}/", dir.display()));
            }
            for filter in &self.filters {
                let pattern = filter
                    .extensions
                    .iter()
                    .map(|e| format!("*.{}", e.trim_start_matches('.')))
                    .collect::<Vec<_>>()
                    .join(" ");
                zargs.push(format!("--file-filter={} | {}", filter.name, pattern));
            }
            let mut kargs = vec![
                "--getopenfilename".to_owned(),
                "--multiple".to_owned(),
                "--separate-output".to_owned(),
                self.directory
                    .as_ref()
                    .map(|d| d.display().to_string())
                    .unwrap_or_else(|| ".".to_owned()),
            ];
            if let Some(title) = &self.title {
                kargs.push("--title".to_owned());
                kargs.push(title.clone());
            }
            let output = run_linux_dialog(&zargs, &kargs)?;
            parse_linux_multi(output)
        }
        #[cfg(target_os = "macos")]
        {
            let mut script = String::from("choose file with multiple selections allowed");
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
            let full_script = format!(
                "set items_ to ({script})\nset out_ to \"\"\nrepeat with f_ in items_\nset out_ to out_ & POSIX path of f_ & linefeed\nend repeat\nreturn out_"
            );
            let output = std::process::Command::new("osascript")
                .arg("-e")
                .arg(full_script)
                .output()
                .map_err(|e| format!("failed to launch osascript: {e}"))?;
            if output.status.success() {
                return Ok(String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(PathBuf::from)
                    .collect());
            }
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.contains("-128") || stderr.is_empty() {
                Ok(Vec::new())
            } else {
                Err(stderr)
            }
        }
        #[cfg(target_os = "windows")]
        {
            let mut script = String::from(
                "Add-Type -AssemblyName System.Windows.Forms; $f = New-Object System.Windows.Forms.OpenFileDialog; $f.Multiselect = $true;",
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
            script.push_str(" if ($f.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { $f.FileNames | ForEach-Object { Write-Output $_ } }");
            use std::os::windows::process::CommandExt;
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Sta", "-Command", &script])
                .creation_flags(0x0800_0000)
                .output()
                .map_err(|e| format!("failed to launch powershell: {e}"))?;
            if output.status.success() {
                return Ok(String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(PathBuf::from)
                    .collect());
            }
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if stderr.is_empty() {
                Ok(Vec::new())
            } else {
                Err(stderr)
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
                h.pick_files(self)
            }) {
                return res;
            }
            #[cfg(target_os = "android")]
            {
                let outcome = super::mobile_and_wasm_dialogs::android::run_file_dialog(
                    self,
                    super::mobile_and_wasm_dialogs::AndroidDialogKind::PickFiles,
                )?;
                return super::mobile_and_wasm_dialogs::android::outcome_to_multiple(outcome);
            }
            #[cfg(target_os = "ios")]
            {
                return Err("iOS multi-file dialog handler is not registered; call set_platform_dialog_handler from the UIKit host".to_owned());
            }
            #[cfg(target_arch = "wasm32")]
            {
                return Err("synchronous multi-file picker is not supported on wasm32; use pick_files_handle or pick_files_ui".to_owned());
            }
            #[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
            {
                Err("native multi-file dialog is not supported on this platform".to_owned())
            }
        }
    }

    pub(crate) fn pick_folder_result(&self) -> Result<Option<PathBuf>, String> {
        if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
            h.pick_folder(self)
        }) {
            return res;
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            if let Some(path) = test_hooks::take_folder() {
                return Ok(Some(path));
            }
            if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
                h.pick_folder(self)
            }) {
                return res;
            }
            #[cfg(target_os = "android")]
            {
                let outcome = super::mobile_and_wasm_dialogs::android::run_file_dialog(
                    self,
                    super::mobile_and_wasm_dialogs::AndroidDialogKind::PickFolder,
                )?;
                return super::mobile_and_wasm_dialogs::android::outcome_to_single(outcome);
            }
            #[cfg(target_os = "ios")]
            {
                return Err("iOS folder dialog handler is not registered; call set_platform_dialog_handler from the UIKit host".to_owned());
            }
            #[cfg(target_arch = "wasm32")]
            {
                return Err("synchronous folder picker is not supported on wasm32; use pick_folder_async, pick_folder_handle, or pick_folder_ui".to_owned());
            }
            #[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
            {
                return Err("native folder dialog is not supported on this platform".to_owned());
            }
        }
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            Ok(self.pick_folder())
        }
    }

    pub(crate) fn save_file_result(&self) -> Result<Option<PathBuf>, String> {
        if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
            h.save_file(self)
        }) {
            return res;
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            if let Some(path) = test_hooks::take_save() {
                return Ok(Some(path));
            }
            if let Some(res) = super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| {
                h.save_file(self)
            }) {
                return res;
            }
            #[cfg(target_os = "android")]
            {
                let outcome = super::mobile_and_wasm_dialogs::android::run_file_dialog(
                    self,
                    super::mobile_and_wasm_dialogs::AndroidDialogKind::SaveFile,
                )?;
                return super::mobile_and_wasm_dialogs::android::outcome_to_single(outcome);
            }
            #[cfg(target_os = "ios")]
            {
                return Err("iOS save dialog handler is not registered; call set_platform_dialog_handler from the UIKit host".to_owned());
            }
            #[cfg(target_arch = "wasm32")]
            {
                return super::mobile_and_wasm_dialogs::wasm::save_file_prompt(self);
            }
            #[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
            {
                return Err("native save dialog is not supported on this platform".to_owned());
            }
        }
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        {
            Ok(self.save_file())
        }
    }
}
