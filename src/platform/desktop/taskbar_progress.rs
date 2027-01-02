//! Taskbar progress and Jump List / Dock menu contract.
//!
//! Covers Windows `ITaskbarList3::SetProgressState/Value` and
//! `ICustomDestinationList`, macOS `NSDockTile` / `applicationDockMenu`,
//! and Linux Unity LauncherEntry DBus API.

#![warn(clippy::undocumented_unsafe_blocks)]
/// Progress indicator state shown on a taskbar button or Dock icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TaskbarProgressState {
    #[default]
    None,
    Indeterminate,
    Normal,
    Paused,
    Error,
}

impl TaskbarProgressState {
    /// Returns `true` when a progress indicator is visible on the taskbar or Dock.
    #[must_use]
    pub fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Quick-action item for a Windows Jump List or macOS Dock menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpListItem {
    pub id: String,
    pub label: String,
}

impl JumpListItem {
    /// Returns `true` when both `id` and `label` contain non-whitespace text.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty() && !self.label.trim().is_empty()
    }
}

/// Errors reported by a taskbar / Dock backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskbarProgressError {
    /// Taskbar progress or Jump Lists are unsupported on this platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl TaskbarProgressError {
    /// Returns `true` when taskbar progress is unavailable on this platform.
    #[must_use]
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Clamps a progress fraction into `0.0..=1.0`, mapping `NaN` to `0.0`.
#[must_use]
pub fn clamp_progress_value(value: f32) -> f32 {
    if value.is_nan() {
        return 0.0;
    }
    value.clamp(0.0, 1.0)
}

/// Host backend contract for taskbar progress and Jump List / Dock menus.
pub trait TaskbarProgressBackend {
    /// Sets the taskbar progress indicator state and clamped fraction (`0.0..=1.0`).
    fn set_taskbar_progress(
        &self,
        state: TaskbarProgressState,
        value: f32,
    ) -> Result<(), TaskbarProgressError>;

    /// Updates Jump List or Dock menu quick-action items.
    fn set_jump_list(&self, items: &[JumpListItem]) -> Result<(), TaskbarProgressError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTaskbarProgressBackend;

impl TaskbarProgressBackend for NoopTaskbarProgressBackend {
    fn set_taskbar_progress(
        &self,
        _state: TaskbarProgressState,
        _value: f32,
    ) -> Result<(), TaskbarProgressError> {
        Err(TaskbarProgressError::Unsupported)
    }

    fn set_jump_list(&self, _items: &[JumpListItem]) -> Result<(), TaskbarProgressError> {
        Err(TaskbarProgressError::Unsupported)
    }
}

/// Builds the Linux Unity LauncherEntry `gdbus emit` signal arguments.
#[must_use]
pub fn linux_launcher_progress_args(
    app_id: &str,
    state: TaskbarProgressState,
    value: f32,
) -> Vec<String> {
    let visible = state.is_active();
    let progress = if state == TaskbarProgressState::Indeterminate {
        0.0
    } else {
        f64::from(clamp_progress_value(value))
    };
    let app_uri = if app_id.starts_with("application://") {
        app_id.to_string()
    } else {
        format!("application://{app_id}")
    };
    let escaped_uri = app_uri.replace('\\', "\\\\").replace('\'', "\\'");
    vec![
        "emit".to_string(),
        "--session".to_string(),
        "--object-path".to_string(),
        "/com/canonical/Unity/LauncherEntry".to_string(),
        "--signal".to_string(),
        "com.canonical.Unity.LauncherEntry.Update".to_string(),
        format!("'{escaped_uri}'"),
        format!("{{'progress': <{progress:.6}>, 'progress-visible': <{visible}>}}"),
    ]
}

/// Builds the Windows PowerShell script that calls `ITaskbarList3`.
#[must_use]
pub fn windows_taskbar_progress_script(
    hwnd: u64,
    state: TaskbarProgressState,
    value: f32,
) -> String {
    let state_code = match state {
        TaskbarProgressState::None => 0,
        TaskbarProgressState::Indeterminate => 1,
        TaskbarProgressState::Normal => 2,
        TaskbarProgressState::Error => 4,
        TaskbarProgressState::Paused => 8,
    };
    let value = clamp_progress_value(value);
    format!(
        "Add-Type -TypeDefinition @\"\n\
         using System;\n\
         using System.Runtime.InteropServices;\n\
         [ComImport, Guid(\"ea1afb91-9e28-4b86-90e9-9e9f8a5eefaf\"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]\n\
         interface ITaskbarList3 {{\n\
           void HrInit(); void AddTab(IntPtr h); void DeleteTab(IntPtr h); void ActivateTab(IntPtr h); void SetActiveAlt(IntPtr h);\n\
           void MarkFullscreenWindow(IntPtr h, [MarshalAs(UnmanagedType.Bool)] bool f);\n\
           void SetProgressValue(IntPtr h, ulong completed, ulong total); void SetProgressState(IntPtr h, int state);\n\
         }}\n\
         public static class TaskbarProgress {{\n\
           public static void Set(IntPtr hwnd, int state, ulong completed, ulong total) {{\n\
             var t = (ITaskbarList3)new TaskbarList();\n\
             t.HrInit(); t.SetProgressState(hwnd, state); if (state == 2 || state == 4 || state == 8) t.SetProgressValue(hwnd, completed, total);\n\
           }}\n\
           [ComImport, Guid(\"56FDF344-FD6D-11d0-958A-006097C9A090\")]\n\
           class TaskbarList {{}}\n\
         }}\n\
         \"@; [TaskbarProgress]::Set([IntPtr]{hwnd}, {state_code}, [ulong]{scaled}, 1000)",
        scaled = (value * 1000.0).round() as u64
    )
}

static NATIVE_TASKBAR_STATE: std::sync::LazyLock<
    std::sync::RwLock<(TaskbarProgressState, f32, Vec<JumpListItem>)>,
> = std::sync::LazyLock::new(|| {
    std::sync::RwLock::new((TaskbarProgressState::None, 0.0, Vec::new()))
});

/// Returns the last state applied by the native taskbar backend.
#[must_use]
pub fn taskbar_progress_state() -> (TaskbarProgressState, f32, Vec<JumpListItem>) {
    NATIVE_TASKBAR_STATE
        .read()
        .map(|guard| guard.clone())
        .unwrap_or((TaskbarProgressState::None, 0.0, Vec::new()))
}

/// Resets the native taskbar progress and jump-list state.
pub fn reset_taskbar_progress_state() {
    if let Ok(mut guard) = NATIVE_TASKBAR_STATE.write() {
        *guard = (TaskbarProgressState::None, 0.0, Vec::new());
    }
}

/// Native taskbar/dock progress backend.
///
/// macOS mirrors progress as a Dock tile badge label; Linux emits the Unity
/// LauncherEntry D-Bus signal when `dbus-send` is available; Windows dispatches
/// `ITaskbarList3` through PowerShell when `AMEUI_TASKBAR_HWND` is set.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeTaskbarProgressBackend;

impl TaskbarProgressBackend for NativeTaskbarProgressBackend {
    fn set_taskbar_progress(
        &self,
        state: TaskbarProgressState,
        value: f32,
    ) -> Result<(), TaskbarProgressError> {
        let clamped = clamp_progress_value(value);
        {
            let mut guard = NATIVE_TASKBAR_STATE
                .write()
                .map_err(|_| TaskbarProgressError::Backend("taskbar state lock poisoned".into()))?;
            guard.0 = state;
            guard.1 = clamped;
        }
        #[cfg(target_os = "macos")]
        {
            use objc2_app_kit::NSApplication;
            use objc2_foundation::{MainThreadMarker, NSString};
            if let Some(mtm) = MainThreadMarker::new() {
                let app = NSApplication::sharedApplication(mtm);
                let label = match state {
                    TaskbarProgressState::None => None,
                    TaskbarProgressState::Indeterminate => Some("…".to_string()),
                    TaskbarProgressState::Normal
                    | TaskbarProgressState::Paused
                    | TaskbarProgressState::Error => {
                        Some(format!("{}%", (clamped * 100.0).round() as u32))
                    }
                };
                let label = label.map(|text| NSString::from_str(&text));
                unsafe {
                    // SAFETY: AppKit UI updates run on the main thread.
                    app.dockTile().setBadgeLabel(label.as_deref());
                }
            }
            Ok(())
        }
        #[cfg(target_os = "linux")]
        {
            let args = linux_launcher_progress_args(
                &std::env::var("AMEUI_DESKTOP_ID").unwrap_or_else(|_| "ameui.desktop".to_string()),
                state,
                clamped,
            );
            super::cli_runner::CliCommand::new("gdbus")
                .args(&args)
                .timeout(std::time::Duration::from_secs(10))
                .run_checked()
                .map(|_| ())
                .map_err(|e| TaskbarProgressError::Backend(format!("gdbus failed: {e}")))
        }
        #[cfg(target_os = "windows")]
        {
            let hwnd = std::env::var("AMEUI_TASKBAR_HWND")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .ok_or_else(|| {
                    TaskbarProgressError::Backend(
                        "AMEUI_TASKBAR_HWND is required for Windows taskbar progress".to_string(),
                    )
                })?;
            let script = windows_taskbar_progress_script(hwnd, state, clamped);
            let output = super::cli_runner::powershell_command(&script)
                .run()
                .map_err(|e| TaskbarProgressError::Backend(format!("powershell failed: {e}")))?;
            if output.status.success() {
                Ok(())
            } else {
                Err(TaskbarProgressError::Backend(format!(
                    "powershell failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )))
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            let _ = clamped;
            Err(TaskbarProgressError::Unsupported)
        }
    }

    fn set_jump_list(&self, items: &[JumpListItem]) -> Result<(), TaskbarProgressError> {
        let mut seen = std::collections::HashSet::with_capacity(items.len());
        for item in items {
            if !item.is_valid() {
                return Err(TaskbarProgressError::Backend(
                    "jump list id and label must not be empty".to_string(),
                ));
            }
            if !seen.insert(item.id.trim()) {
                return Err(TaskbarProgressError::Backend(format!(
                    "duplicate jump list id: {}",
                    item.id.trim()
                )));
            }
        }
        #[cfg(target_os = "windows")]
        {
            let _ = items;
            return Err(TaskbarProgressError::Unsupported);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let mut guard = NATIVE_TASKBAR_STATE
                .write()
                .map_err(|_| TaskbarProgressError::Backend("taskbar state lock poisoned".into()))?;
            guard.2 = items.to_vec();
            Ok(())
        }
    }
}

/// Applies taskbar progress through the native desktop backend.
pub fn set_taskbar_progress_native(
    state: TaskbarProgressState,
    value: f32,
) -> Result<(), TaskbarProgressError> {
    set_taskbar_progress(&NativeTaskbarProgressBackend, state, value)
}

/// Applies a jump list through the native desktop backend.
pub fn set_jump_list_native(items: &[JumpListItem]) -> Result<(), TaskbarProgressError> {
    set_jump_list(&NativeTaskbarProgressBackend, items)
}

/// Clears native taskbar progress and jump lists on shutdown.
pub fn shutdown_taskbar_progress() {
    let _ = set_taskbar_progress_native(TaskbarProgressState::None, 0.0);
    reset_taskbar_progress_state();
}

/// Clamps `value` to `0.0..=1.0` and forwards the taskbar progress update.
pub fn set_taskbar_progress(
    backend: &dyn TaskbarProgressBackend,
    state: TaskbarProgressState,
    value: f32,
) -> Result<(), TaskbarProgressError> {
    backend.set_taskbar_progress(state, clamp_progress_value(value))
}

/// Forwards Jump List / Dock menu items to `backend`.
pub fn set_jump_list(
    backend: &dyn TaskbarProgressBackend,
    items: &[JumpListItem],
) -> Result<(), TaskbarProgressError> {
    backend.set_jump_list(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct RecordingTaskbar {
        state: Cell<TaskbarProgressState>,
        value: Cell<f32>,
        items: RefCell<Vec<JumpListItem>>,
    }

    impl TaskbarProgressBackend for RecordingTaskbar {
        fn set_taskbar_progress(
            &self,
            state: TaskbarProgressState,
            value: f32,
        ) -> Result<(), TaskbarProgressError> {
            self.state.set(state);
            self.value.set(value);
            Ok(())
        }

        fn set_jump_list(&self, items: &[JumpListItem]) -> Result<(), TaskbarProgressError> {
            *self.items.borrow_mut() = items.to_vec();
            Ok(())
        }
    }

    #[test]
    fn windows_powershell_calls_hide_console_window() {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/platform/desktop/taskbar_progress.rs"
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

    #[test]
    fn clamps_progress_and_records_jump_list() {
        assert_eq!(clamp_progress_value(-0.2), 0.0);
        assert_eq!(clamp_progress_value(1.5), 1.0);
        assert_eq!(clamp_progress_value(f32::NAN), 0.0);

        let rec = RecordingTaskbar::default();
        set_taskbar_progress(&rec, TaskbarProgressState::Normal, 1.4).unwrap();
        assert_eq!(rec.state.get(), TaskbarProgressState::Normal);
        assert_eq!(rec.value.get(), 1.0);

        let items = vec![JumpListItem {
            id: "new_window".to_owned(),
            label: "New Window".to_owned(),
        }];
        set_jump_list(&rec, &items).unwrap();
        assert_eq!(rec.items.borrow().as_slice(), items.as_slice());

        let err = set_taskbar_progress(
            &NoopTaskbarProgressBackend,
            TaskbarProgressState::Error,
            0.5,
        )
        .unwrap_err();
        assert_eq!(err, TaskbarProgressError::Unsupported);
        assert!(err.is_unsupported());
        assert!(!TaskbarProgressError::Backend("boom".to_owned()).is_unsupported());
    }

    #[test]
    fn reports_active_state_and_validates_jump_list_item() {
        assert!(!TaskbarProgressState::None.is_active());
        assert!(TaskbarProgressState::Indeterminate.is_active());
        assert!(TaskbarProgressState::Normal.is_active());
        assert!(TaskbarProgressState::Paused.is_active());
        assert!(TaskbarProgressState::Error.is_active());

        assert!(
            JumpListItem {
                id: "open".to_owned(),
                label: "Open".to_owned(),
            }
            .is_valid()
        );
        assert!(
            !JumpListItem {
                id: "   ".to_owned(),
                label: "Open".to_owned(),
            }
            .is_valid()
        );
        assert!(
            !JumpListItem {
                id: "open".to_owned(),
                label: "".to_owned(),
            }
            .is_valid()
        );
    }

    #[test]
    fn native_taskbar_tracks_state_validates_jump_lists_and_resets() {
        reset_taskbar_progress_state();
        #[cfg(target_os = "macos")]
        let item = JumpListItem {
            id: "new_window".to_owned(),
            label: "New Window".to_owned(),
        };
        #[cfg(target_os = "macos")]
        {
            set_taskbar_progress_native(TaskbarProgressState::Normal, 0.4).unwrap();
            let (state, value, _) = taskbar_progress_state();
            assert_eq!(state, TaskbarProgressState::Normal);
            assert!((value - 0.4).abs() < f32::EPSILON);
            set_jump_list_native(std::slice::from_ref(&item)).unwrap();
            assert_eq!(taskbar_progress_state().2, vec![item.clone()]);
            let duplicates = [item.clone(), item.clone()];
            assert!(set_jump_list_native(&duplicates).is_err());
            let blank = [JumpListItem {
                id: "  ".into(),
                label: "x".into(),
            }];
            assert!(set_jump_list_native(&blank).is_err());
        }
        shutdown_taskbar_progress();
        let (state, value, items) = taskbar_progress_state();
        assert_eq!(state, TaskbarProgressState::None);
        assert_eq!(value, 0.0);
        assert!(items.is_empty());

        let linux = linux_launcher_progress_args("app.desktop", TaskbarProgressState::Normal, 0.5);
        assert_eq!(linux.first().map(String::as_str), Some("emit"));
        assert!(
            linux
                .iter()
                .any(|a| a == "com.canonical.Unity.LauncherEntry.Update")
        );
        assert!(linux.iter().any(|a| a == "'application://app.desktop'"));
        assert!(
            linux
                .iter()
                .any(|a| a == "{'progress': <0.500000>, 'progress-visible': <true>}")
        );
        assert!(!linux.iter().any(|a| a.contains("dict:")));
        assert!(!linux.iter().any(|a| a.contains("variant:")));
        let prefixed = linux_launcher_progress_args(
            "application://x.desktop",
            TaskbarProgressState::Normal,
            0.5,
        );
        assert!(prefixed.iter().any(|a| a == "'application://x.desktop'"));
        let hidden = linux_launcher_progress_args("app.desktop", TaskbarProgressState::None, 0.5);
        assert!(
            hidden
                .iter()
                .any(|a| a == "{'progress': <0.500000>, 'progress-visible': <false>}")
        );
        let script = windows_taskbar_progress_script(7, TaskbarProgressState::Error, 1.5);
        assert!(script.contains("SetProgressState"));
        assert!(script.contains("[IntPtr]7"));
        assert!(script.contains("[ulong]1000"));
    }

    #[test]
    fn linux_launcher_progress_emits_double_for_whole_fractions() {
        for (state, value, expected) in [
            (
                TaskbarProgressState::Normal,
                0.0_f32,
                "{'progress': <0.000000>, 'progress-visible': <true>}",
            ),
            (
                TaskbarProgressState::Normal,
                1.0_f32,
                "{'progress': <1.000000>, 'progress-visible': <true>}",
            ),
            (
                TaskbarProgressState::Indeterminate,
                0.42_f32,
                "{'progress': <0.000000>, 'progress-visible': <true>}",
            ),
        ] {
            let args = linux_launcher_progress_args("app.desktop", state, value);
            assert!(
                args.iter().any(|a| a == expected),
                "state {state:?} value {value} emitted {args:?}"
            );
            let dict = args
                .iter()
                .find(|a| a.starts_with("{'progress'"))
                .expect("progress dict entry");
            assert!(
                dict.contains("<0.") || dict.contains("<1."),
                "progress must use a GVariant double literal: {dict}"
            );
        }
    }

    #[test]
    fn windows_taskbar_progress_state_codes_match_tbpf_flags() {
        // TBPF_NOPROGRESS=0, TBPF_INDETERMINATE=1, TBPF_NORMAL=2,
        // TBPF_ERROR=4, TBPF_PAUSED=8.
        for (state, code) in [
            (TaskbarProgressState::None, 0),
            (TaskbarProgressState::Indeterminate, 1),
            (TaskbarProgressState::Normal, 2),
            (TaskbarProgressState::Error, 4),
            (TaskbarProgressState::Paused, 8),
        ] {
            let script = windows_taskbar_progress_script(7, state, 0.5);
            assert!(
                script.contains(&format!("[IntPtr]7, {code}, [ulong]500")),
                "state {state:?} must map to TBPF code {code}: {script}"
            );
        }
    }
}
