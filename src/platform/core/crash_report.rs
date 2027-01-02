//! Opt-in native crash report / panic log hook (#898).
//!
//! Complements WASM's `install_panic_hook` by capturing panic message, source
//! location, app version, and OS target locally without transmitting anything
//! over the network by default.

use std::panic::PanicHookInfo;
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// Structured panic report captured by the native crash hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCrashReport {
    /// Panic payload message text.
    pub message: String,
    /// Optional source `file:line:column` location.
    pub location: Option<String>,
    /// Application version string provided when installing the hook.
    pub app_version: String,
    /// Target operating system (`std::env::consts::OS`).
    pub os_target: String,
}

impl NativeCrashReport {
    /// Builds a crash report from panic hook info and an app version string.
    pub fn from_panic_info(info: &PanicHookInfo<'_>, app_version: impl Into<String>) -> Self {
        let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_owned()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_owned()
        };
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()));
        Self {
            message,
            location,
            app_version: app_version.into(),
            os_target: std::env::consts::OS.to_owned(),
        }
    }

    /// Formats the report as deterministic plain text for local crash logs.
    pub fn format_plain_text(&self) -> String {
        let location = self.location.as_deref().unwrap_or("<unknown>");
        format!(
            "app_version={}\nos_target={}\nlocation={}\nmessage={}\n",
            self.app_version, self.os_target, location, self.message
        )
    }
}

/// Writes `report` as plain text to a local file path without any network I/O.
pub fn write_crash_report_to_path(
    path: impl AsRef<Path>,
    report: &NativeCrashReport,
) -> std::io::Result<()> {
    crate::atomic_file::write_file_atomic(path.as_ref(), report.format_plain_text().as_bytes())
}

static CRASH_HOOK_INSTALLED: OnceLock<()> = OnceLock::new();

/// Installs an opt-in native panic hook once, chaining the previous hook after
/// invoking `handler` with a structured [`NativeCrashReport`].
///
/// Returns `true` if this call installed the hook, or `false` if already installed.
pub fn install_native_crash_hook<F>(app_version: impl Into<String>, handler: F) -> bool
where
    F: Fn(&NativeCrashReport) + Send + Sync + 'static,
{
    if CRASH_HOOK_INSTALLED.set(()).is_err() {
        return false;
    }
    let version = app_version.into();
    let handler = Arc::new(handler);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let report = NativeCrashReport::from_panic_info(info, version.clone());
        handler(&report);
        previous(info);
    }));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_writes_local_crash_report() {
        let report = NativeCrashReport {
            message: "index out of bounds".to_owned(),
            location: Some("src/main.rs:42:5".to_owned()),
            app_version: "1.2.3".to_owned(),
            os_target: "linux".to_owned(),
        };
        let formatted = report.format_plain_text();
        assert!(formatted.contains("app_version=1.2.3"));
        assert!(formatted.contains("os_target=linux"));
        assert!(formatted.contains("location=src/main.rs:42:5"));
        assert!(formatted.contains("message=index out of bounds"));

        let path =
            std::env::temp_dir().join(format!("ameui_crash_test_{}.log", std::process::id()));
        write_crash_report_to_path(&path, &report).expect("write crash report");
        let read_back = std::fs::read_to_string(&path).expect("read crash report");
        assert_eq!(read_back, formatted);
        let _ = std::fs::remove_file(&path);
    }
}
