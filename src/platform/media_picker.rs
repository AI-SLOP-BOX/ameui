//! Mobile photo/camera picker contract (`PHPickerViewController` / `PickVisualMedia`) (#866).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPickerSource {
    Photos,
    Camera,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaPickerRequest {
    pub source: MediaPickerSource,
    pub multiple: bool,
    pub mime_types: Vec<String>,
}

impl MediaPickerRequest {
    /// Creates a photo library picker request targeting `image/*`.
    #[must_use]
    pub fn photos(multiple: bool) -> Self {
        Self {
            source: MediaPickerSource::Photos,
            multiple,
            mime_types: vec!["image/*".to_string()],
        }
    }

    /// Creates a single-shot camera capture request targeting `image/*`.
    #[must_use]
    pub fn camera() -> Self {
        Self {
            source: MediaPickerSource::Camera,
            multiple: false,
            mime_types: vec!["image/*".to_string()],
        }
    }
}

/// Validates a media picker request before dispatching it to a platform backend.
pub fn validate_media_picker_request(request: &MediaPickerRequest) -> Result<(), String> {
    if request.source == MediaPickerSource::Camera && request.multiple {
        return Err("camera source does not support multiple capture".to_string());
    }
    if request.mime_types.iter().any(|mime| mime.trim().is_empty()) {
        return Err("mime_types must not contain empty entries".to_string());
    }
    Ok(())
}

/// Translates MIME patterns into the file extensions accepted by native pickers.
#[must_use]
pub fn extensions_for_mime_types(mime_types: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for mime in mime_types {
        let normalized = mime.trim().to_ascii_lowercase();
        let exts: &[&str] = match normalized.as_str() {
            "image/*" => &["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif"],
            "video/*" => &["mp4", "mov", "webm", "mkv", "avi"],
            "audio/*" => &["mp3", "wav", "m4a", "flac", "ogg"],
            "application/pdf" => &["pdf"],
            "*/*" | "" => &[],
            other => match other.split_once('/') {
                Some(("image", "jpeg")) => &["jpg", "jpeg"],
                Some((_, "png")) => &["png"],
                Some((_, "jpg")) => &["jpg"],
                Some((_, "jpeg")) => &["jpg", "jpeg"],
                Some((_, "gif")) => &["gif"],
                Some((_, "webp")) => &["webp"],
                Some((_, "svg+xml")) => &["svg"],
                Some((_, "mp4")) => &["mp4"],
                Some((_, "mpeg")) => &["mp3", "mpeg"],
                Some((_, "pdf")) => &["pdf"],
                Some((_, "plain")) => &["txt"],
                _ => &[],
            },
        };
        for ext in exts {
            if !out.iter().any(|e| e == ext) {
                out.push((*ext).to_string());
            }
        }
    }
    out
}

/// Returns `true` when the picker returned an empty selection (the user cancelled).
#[must_use]
pub fn selection_was_cancelled(selected: &[String]) -> bool {
    selected.is_empty()
}

/// Maps native picker stderr/exit information into a consistent error.
///
/// Cancellation is represented as an empty selection, so only permission and
/// hard failures reach this function.
pub fn classify_media_picker_failure(stderr: &str, exit_code: i32) -> String {
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("not authorized")
        || lower.contains("permission")
        || lower.contains("operation not permitted")
        || lower.contains("access denied")
    {
        return format!("permission denied: {}", stderr.trim());
    }
    if exit_code == 1 && (lower.contains("cancel") || stderr.trim().is_empty()) {
        return String::new();
    }
    if stderr.trim().is_empty() {
        format!("media picker failed with exit code {exit_code}")
    } else {
        format!("media picker failed: {}", stderr.trim())
    }
}

/// Builds the macOS AppleScript used to pick media files.
pub fn macos_media_picker_script(request: &MediaPickerRequest) -> Result<String, String> {
    validate_media_picker_request(request)?;
    if request.source == MediaPickerSource::Camera {
        return Err("camera capture is not supported by the desktop picker".to_string());
    }
    let multiple = if request.multiple {
        " with multiple selections allowed"
    } else {
        ""
    };
    Ok(format!(
        "set picked to choose file with prompt \"Select media\"{multiple}\n\
         set out to \"\"\n\
         if class of picked is list then\n\
           repeat with f in picked\n\
             set out to out & POSIX path of f & linefeed\n\
           end repeat\n\
         else\n\
           set out to POSIX path of picked\n\
         end if\n\
         return out"
    ))
}

/// Builds the Windows PowerShell script used to pick media files.
pub fn windows_media_picker_script(request: &MediaPickerRequest) -> Result<String, String> {
    validate_media_picker_request(request)?;
    if request.source == MediaPickerSource::Camera {
        return Err("camera capture is not supported by the desktop picker".to_string());
    }
    let exts = extensions_for_mime_types(&request.mime_types);
    let filter = if exts.is_empty() {
        "All files (*.*)|*.*".to_string()
    } else {
        let patterns = exts
            .iter()
            .map(|ext| format!("*.{ext}"))
            .collect::<Vec<_>>()
            .join(";");
        format!("Media files|{patterns}|All files (*.*)|*.*")
    };
    Ok(format!(
        "Add-Type -AssemblyName System.Windows.Forms; \
         $d = New-Object System.Windows.Forms.OpenFileDialog; \
         $d.Multiselect = ${0}; \
         $d.Filter = '{1}'; \
         if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ $d.FileNames -join \"`n\" }}",
        if request.multiple { "true" } else { "false" },
        super::escape_powershell_single_quoted(&filter)
    ))
}

/// Builds the Linux zenity argument list used to pick media files.
pub fn linux_media_picker_args(request: &MediaPickerRequest) -> Result<Vec<String>, String> {
    validate_media_picker_request(request)?;
    if request.source == MediaPickerSource::Camera {
        return Err("camera capture is not supported by the desktop picker".to_string());
    }
    let mut args = vec![
        "--file-selection".to_string(),
        "--title=Select media".to_string(),
        "--separator=\n".to_string(),
    ];
    if request.multiple {
        args.push("--multiple".to_string());
    }
    let exts = extensions_for_mime_types(&request.mime_types);
    if !exts.is_empty() {
        let patterns = exts
            .iter()
            .map(|ext| format!("*.{ext}"))
            .collect::<Vec<_>>()
            .join(" ");
        args.push(format!("--file-filter=Media | {patterns}"));
    }
    Ok(args)
}

pub trait MediaPickerBackend {
    fn pick(&self, request: &MediaPickerRequest) -> Result<Vec<String>, String>;
}

/// Native desktop media picker backend.
///
/// macOS uses `osascript` (`choose file`), Windows uses an OpenFileDialog
/// PowerShell bridge, and Linux uses `zenity` with a `kdialog` fallback.
/// Cancellation is represented as an empty selection.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeMediaPickerBackend;

impl MediaPickerBackend for NativeMediaPickerBackend {
    fn pick(&self, request: &MediaPickerRequest) -> Result<Vec<String>, String> {
        validate_media_picker_request(request)?;
        #[cfg(target_os = "macos")]
        {
            let script = macos_media_picker_script(request)?;
            let output = super::cli_runner::osascript_command(&script)
                .no_timeout()
                .run()
                .map_err(|e| format!("failed to launch osascript: {e}"))?;
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                return Ok(raw
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect());
            }
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let message = classify_media_picker_failure(&stderr, output.status.code().unwrap_or(1));
            if message.is_empty() {
                return Ok(Vec::new());
            }
            Err(message)
        }
        #[cfg(target_os = "windows")]
        {
            let script = windows_media_picker_script(request)?;
            let output = super::cli_runner::powershell_command(&script)
                .no_timeout()
                .run()
                .map_err(|e| format!("failed to launch powershell: {e}"))?;
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                return Ok(raw
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect());
            }
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let message = classify_media_picker_failure(&stderr, output.status.code().unwrap_or(1));
            if message.is_empty() {
                Ok(Vec::new())
            } else {
                Err(message)
            }
        }
        #[cfg(target_os = "linux")]
        {
            let args = linux_media_picker_args(request)?;
            let mut command = super::cli_runner::CliCommand::new("zenity");
            command.args(&args);
            command.no_timeout();
            let mut output = match command.run() {
                Ok(out) => out,
                Err(_) => {
                    let mut kargs = vec![
                        "--getopenfilename".to_string(),
                        ".".to_string(),
                        "Media".to_string(),
                    ];
                    if request.multiple {
                        kargs.push("--multiple".to_string());
                        kargs.push("--separate-output".to_string());
                    }
                    super::cli_runner::CliCommand::new("kdialog")
                        .args(kargs)
                        .no_timeout()
                        .run()
                        .map_err(|e| format!("no zenity or kdialog available: {e}"))?
                }
            };
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                return Ok(raw
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .map(str::to_owned)
                    .collect());
            }
            let _ = &mut output;
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let message = classify_media_picker_failure(&stderr, output.status.code().unwrap_or(1));
            if message.is_empty() {
                Ok(Vec::new())
            } else {
                Err(message)
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Err("media_picker is not connected on this platform".to_string())
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopMediaPickerBackend;

impl MediaPickerBackend for NoopMediaPickerBackend {
    fn pick(&self, _request: &MediaPickerRequest) -> Result<Vec<String>, String> {
        Err("media_picker is not connected on this platform".to_string())
    }
}

pub fn pick_media_with(
    request: &MediaPickerRequest,
    backend: &dyn MediaPickerBackend,
) -> Result<Vec<String>, String> {
    validate_media_picker_request(request)?;
    backend.pick(request)
}

/// Returns the default platform media-picker backend for the current target.
#[must_use]
pub fn default_media_picker_backend() -> &'static (dyn MediaPickerBackend + Sync) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        &NativeMediaPickerBackend
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        &NoopMediaPickerBackend
    }
}

/// Opens the native media picker using the default platform backend.
pub fn pick_media(request: &MediaPickerRequest) -> Result<Vec<String>, String> {
    pick_media_with(request, default_media_picker_backend())
}

#[cfg(test)]
mod tests {
    use super::*;
    struct StubPicker;
    impl MediaPickerBackend for StubPicker {
        fn pick(&self, _req: &MediaPickerRequest) -> Result<Vec<String>, String> {
            Ok(vec!["content://media/1".into()])
        }
    }
    #[test]
    fn validates_and_picks_media() {
        let bad = MediaPickerRequest {
            source: MediaPickerSource::Camera,
            multiple: true,
            mime_types: vec!["image/*".into()],
        };
        assert!(pick_media_with(&bad, &StubPicker).is_err());

        let blank_mime = MediaPickerRequest {
            source: MediaPickerSource::Photos,
            multiple: false,
            mime_types: vec!["  ".into()],
        };
        assert!(validate_media_picker_request(&blank_mime).is_err());

        let ok = MediaPickerRequest::photos(true);
        assert_eq!(pick_media_with(&ok, &StubPicker).unwrap().len(), 1);
        assert!(validate_media_picker_request(&MediaPickerRequest::camera()).is_ok());

        struct EmptyOrDenied(bool);
        impl MediaPickerBackend for EmptyOrDenied {
            fn pick(&self, _req: &MediaPickerRequest) -> Result<Vec<String>, String> {
                if self.0 {
                    Err("permission denied".to_string())
                } else {
                    Ok(Vec::new())
                }
            }
        }
        let cancelled = pick_media_with(&ok, &EmptyOrDenied(false)).unwrap();
        assert!(selection_was_cancelled(&cancelled));
        assert!(pick_media_with(&ok, &EmptyOrDenied(true)).is_err());
        assert!(selection_was_cancelled(&[]));

        assert!(classify_media_picker_failure("", 1).is_empty());
        assert!(
            classify_media_picker_failure("not authorized to read", 1)
                .contains("permission denied")
        );
        assert!(classify_media_picker_failure("boom", 2).contains("boom"));
    }

    #[test]
    fn builds_native_media_picker_commands() {
        let req = MediaPickerRequest::photos(true);
        let mac = macos_media_picker_script(&req).unwrap();
        assert!(mac.contains("with multiple selections allowed"));
        let win = windows_media_picker_script(&req).unwrap();
        assert!(win.contains("$d.Multiselect = $true"));
        assert!(win.contains("*.png"));
        let linux = linux_media_picker_args(&req).unwrap();
        assert!(linux.contains(&"--multiple".to_string()));
        assert!(linux.iter().any(|a| a.contains("--file-filter")));

        let single = MediaPickerRequest::photos(false);
        assert!(
            !windows_media_picker_script(&single)
                .unwrap()
                .contains("$true")
        );
        assert!(
            !linux_media_picker_args(&single)
                .unwrap()
                .contains(&"--multiple".to_string())
        );
        assert!(
            macos_media_picker_script(&MediaPickerRequest::camera())
                .unwrap_err()
                .contains("camera")
        );
        assert!(
            extensions_for_mime_types(&["application/pdf".into()]).contains(&"pdf".to_string())
        );
    }
}
