//! Outgoing OS file drag-and-drop contract (`NSDraggingSession` / `DoDragDrop` / XDnD) (#885).

use std::path::PathBuf;

/// Final outcome reported by an outgoing drag session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDragOutcome {
    /// The drop target accepted the file payload.
    Completed,
    /// The user cancelled the drag or dropped outside a valid target.
    Cancelled,
}

/// Host backend contract for starting an outgoing drag operation carrying OS file paths.
pub trait FileDragBackend {
    /// Initiates an outgoing drag session for `paths`.
    fn start_drag(&self, paths: &[PathBuf]) -> Result<(), String>;

    /// Notifies the backend that the active drag completed or was cancelled.
    fn finish_drag(&self, outcome: FileDragOutcome) -> Result<(), String> {
        let _ = outcome;
        Ok(())
    }
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopFileDragBackend;

impl FileDragBackend for NoopFileDragBackend {
    fn start_drag(&self, _paths: &[PathBuf]) -> Result<(), String> {
        Err("start_file_drag is not connected on this platform".to_string())
    }
}

/// Validates that `paths` is non-empty and contains no empty entries.
pub fn validate_drag_paths(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("at least one path is required for file drag".to_string());
    }
    if paths.iter().any(|p| p.as_os_str().is_empty()) {
        return Err("drag paths must not be empty".to_string());
    }
    Ok(())
}

/// Converts one filesystem path into a percent-encoded `file:` URI.
#[must_use]
pub fn path_to_file_uri(path: &std::path::Path) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let raw = path.to_string_lossy().replace('\\', "/");
    let anchored = if raw.starts_with('/') {
        raw
    } else {
        format!("/{raw}")
    };
    let mut uri = String::with_capacity(anchored.len() + 7);
    uri.push_str("file://");
    for byte in anchored.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                uri.push(byte as char)
            }
            _ => {
                uri.push('%');
                uri.push(HEX[(byte >> 4) as usize] as char);
                uri.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    uri
}

/// Builds the CRLF-terminated `text/uri-list` payload for `paths`.
pub fn file_drag_uri_list(paths: &[PathBuf]) -> Result<String, String> {
    validate_drag_paths(paths)?;
    let mut out = String::new();
    for path in paths {
        out.push_str(&path_to_file_uri(path));
        out.push_str("\r\n");
    }
    Ok(out)
}

/// Returns the Windows PowerShell script used to run a native `DoDragDrop`
/// session. Paths are passed as a JSON array in `AMEUI_DRAG_PATHS`.
#[must_use]
pub const fn windows_file_drag_script() -> &'static str {
    "Add-Type -AssemblyName System.Windows.Forms; \
     $paths = $env:AMEUI_DRAG_PATHS | ConvertFrom-Json; \
     $data = New-Object System.Windows.Forms.DataObject; \
     $files = New-Object System.Collections.Specialized.StringCollection; \
     foreach ($p in $paths) { [void]$files.Add([string]$p) }; \
     $data.SetFileDropList($files); \
     $form = New-Object System.Windows.Forms.Form; \
     $form.Show(); \
     $effect = $form.DoDragDrop($data, [System.Windows.Forms.DragDropEffects]::Copy); \
     $form.Close(); \
     if ($effect -eq [System.Windows.Forms.DragDropEffects]::None) { exit 2 }"
}

/// Native desktop outbound drag backend.
///
/// Windows launches a real OLE `DoDragDrop` session through the helper script;
/// macOS/Linux require an active window drag source and report an explicit
/// error unless the host wires its own [`FileDragBackend`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeFileDragBackend;

impl FileDragBackend for NativeFileDragBackend {
    fn start_drag(&self, paths: &[PathBuf]) -> Result<(), String> {
        validate_drag_paths(paths)?;
        if paths.iter().any(|p| !p.exists()) {
            return Err("file drag path does not exist".to_string());
        }
        #[cfg(target_os = "windows")]
        {
            let json = serde_json::to_string(
                &paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect::<Vec<_>>(),
            )
            .map_err(|e| format!("cannot encode drag paths: {e}"))?;
            let output = super::cli_runner::powershell_command(windows_file_drag_script())
                .env("AMEUI_DRAG_PATHS", json)
                .run()
                .map_err(|e| format!("failed to launch Windows drag helper: {e}"))?;
            if output.status.success() || output.status.code() == Some(2) {
                Ok(())
            } else {
                Err(format!(
                    "Windows drag helper failed with exit code {:?}",
                    output.status.code()
                ))
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = file_drag_uri_list(paths)?;
            Err(
                "native outbound drag needs a host window session on this platform; see docs/platform-content-backends.md"
                    .to_string(),
            )
        }
    }
}

/// Reports a drag completion or cancellation to `backend`.
pub fn finish_file_drag_with(
    outcome: FileDragOutcome,
    backend: &dyn FileDragBackend,
) -> Result<(), String> {
    backend.finish_drag(outcome)
}

/// Filters out empty path entries from `paths`.
#[must_use]
pub fn filter_non_empty_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter(|p| !p.as_os_str().is_empty())
        .cloned()
        .collect()
}

/// Validates `paths` and initiates an outgoing file drag via `backend`.
pub fn start_file_drag_with(
    paths: &[PathBuf],
    backend: &dyn FileDragBackend,
) -> Result<(), String> {
    validate_drag_paths(paths)?;
    backend.start_drag(paths)
}

/// Initiates an outgoing file drag using the default platform backend.
pub fn start_file_drag(paths: &[PathBuf]) -> Result<(), String> {
    start_file_drag_with(paths, &NativeFileDragBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingDrag(RefCell<Vec<PathBuf>>);

    impl FileDragBackend for RecordingDrag {
        fn start_drag(&self, paths: &[PathBuf]) -> Result<(), String> {
            self.0.borrow_mut().extend_from_slice(paths);
            Ok(())
        }
    }

    #[test]
    fn validates_paths_and_starts_drag() {
        assert!(start_file_drag(&[]).is_err());
        assert!(start_file_drag(&[PathBuf::new()]).is_err());
        let sample = vec![PathBuf::from("/tmp/report.pdf")];
        // Desktop native backends either perform a real drag (Windows) or
        // return an explicit host-bridge error; never a panic.
        let _ = start_file_drag(&sample);

        let mixed = vec![PathBuf::new(), PathBuf::from("/tmp/a.txt")];
        assert_eq!(
            filter_non_empty_paths(&mixed),
            vec![PathBuf::from("/tmp/a.txt")]
        );
        assert!(validate_drag_paths(&mixed).is_err());

        let backend = RecordingDrag(RefCell::new(Vec::new()));
        start_file_drag_with(&sample, &backend).unwrap();
        assert_eq!(backend.0.borrow().as_slice(), sample.as_slice());
    }

    #[test]
    fn builds_uri_lists_and_reports_completion() {
        let uri_list = file_drag_uri_list(&[
            PathBuf::from("/tmp/my report.pdf"),
            PathBuf::from("/tmp/b#1.txt"),
        ])
        .unwrap();
        assert_eq!(
            uri_list,
            "file:///tmp/my%20report.pdf\r\nfile:///tmp/b%231.txt\r\n"
        );
        assert!(file_drag_uri_list(&[]).is_err());

        struct OutcomeDrag(RefCell<Option<FileDragOutcome>>);
        impl FileDragBackend for OutcomeDrag {
            fn start_drag(&self, _paths: &[PathBuf]) -> Result<(), String> {
                Ok(())
            }
            fn finish_drag(&self, outcome: FileDragOutcome) -> Result<(), String> {
                *self.0.borrow_mut() = Some(outcome);
                Ok(())
            }
        }
        let backend = OutcomeDrag(RefCell::new(None));
        finish_file_drag_with(FileDragOutcome::Completed, &backend).unwrap();
        assert_eq!(*backend.0.borrow(), Some(FileDragOutcome::Completed));
        finish_file_drag_with(FileDragOutcome::Cancelled, &backend).unwrap();
        assert_eq!(*backend.0.borrow(), Some(FileDragOutcome::Cancelled));

        assert!(windows_file_drag_script().contains("DoDragDrop"));
        assert!(
            start_file_drag_with(&[PathBuf::from("/no/such/file")], &NativeFileDragBackend)
                .is_err()
        );
    }

    #[test]
    fn windows_powershell_call_hides_console_window() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/platform/core/file_drag.rs"
        ));
        let production = source.split("#[cfg(test)]").next().unwrap_or(source);
        assert_eq!(production.matches("powershell_command(").count(), 1);
        assert_eq!(
            production.matches(r#"Command::new("powershell")"#).count(),
            0,
            "Windows PowerShell calls must go through cli_runner::powershell_command"
        );
        assert_eq!(
            production.matches(".creation_flags(").count(),
            0,
            "CREATE_NO_WINDOW is applied centrally by cli_runner"
        );
    }
}
