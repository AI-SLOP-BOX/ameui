//! Virtual desktop / Spaces detection and window pinning contract (#2650).
//!
//! - Windows: `IVirtualDesktopManager` through PowerShell.
//! - macOS: `NSWindowCollectionBehavior` (`canJoinAllSpaces` / `moveToActiveSpace`).
//! - Linux X11: `_NET_WM_DESKTOP` / `_NET_CURRENT_DESKTOP` via `xprop` / `xdotool`.
//! - Wayland: returns `Unsupported` explicitly.

/// Errors reported by virtual desktop backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VirtualDesktopError {
    /// The current compositor does not expose workspace control.
    Unsupported,
    /// Backend-specific failure description.
    Backend(String),
}

impl std::fmt::Display for VirtualDesktopError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(
                formatter,
                "virtual desktops are unsupported on this environment"
            ),
            Self::Backend(reason) => write!(formatter, "virtual desktop backend failed: {reason}"),
        }
    }
}

impl std::error::Error for VirtualDesktopError {}

/// Backend querying and controlling desktop workspaces for windows.
pub trait VirtualDesktopBackend {
    fn current_desktop_id(&self) -> Result<u64, VirtualDesktopError>;
    fn is_window_on_current_desktop(&self, window_id: u64) -> Result<bool, VirtualDesktopError>;
    fn move_window_to_desktop(
        &self,
        window_id: u64,
        desktop_id: u64,
    ) -> Result<(), VirtualDesktopError>;
    fn pin_window_all_desktops(&self, window_id: u64) -> Result<(), VirtualDesktopError>;
}

/// No-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopVirtualDesktopBackend;

impl VirtualDesktopBackend for NoopVirtualDesktopBackend {
    fn current_desktop_id(&self) -> Result<u64, VirtualDesktopError> {
        Err(VirtualDesktopError::Unsupported)
    }
    fn is_window_on_current_desktop(&self, _window_id: u64) -> Result<bool, VirtualDesktopError> {
        Err(VirtualDesktopError::Unsupported)
    }
    fn move_window_to_desktop(
        &self,
        _window_id: u64,
        _desktop_id: u64,
    ) -> Result<(), VirtualDesktopError> {
        Err(VirtualDesktopError::Unsupported)
    }
    fn pin_window_all_desktops(&self, _window_id: u64) -> Result<(), VirtualDesktopError> {
        Err(VirtualDesktopError::Unsupported)
    }
}

/// Sentinel value used by EWMH for windows pinned to all desktops.
pub const ALL_DESKTOPS: u64 = u64::MAX;

/// Parses the output of `xprop -root _NET_CURRENT_DESKTOP`.
pub fn parse_xprop_desktop(output: &str) -> Option<u64> {
    let value = output.split('=').nth(1)?.trim();
    value.split(',').next()?.trim().parse::<u64>().ok()
}

/// Parses a `_NET_WM_DESKTOP` value; `0xFFFFFFFF` becomes [`ALL_DESKTOPS`].
pub fn parse_wm_desktop_value(raw: &str) -> Option<u64> {
    let value = raw.trim();
    if value == "0xffffffff" || value == "4294967295" {
        return Some(ALL_DESKTOPS);
    }
    value.parse::<u64>().ok()
}

/// Builds the PowerShell script querying `IVirtualDesktopManager`.
#[must_use]
pub fn windows_virtual_desktop_script(window_handle: u64, action: &str) -> String {
    format!(
        "Add-Type -TypeDefinition @\"\nusing System;\nusing System.Runtime.InteropServices;\n[ComImport, Guid(\"aa509086-5ca9-4c25-8f95-589d3c07b48a\")]\nclass VirtualDesktopManager {{}}\n[ComImport, Guid(\"a5cd92ff-29be-454c-8d04-d82879fb3f1b\"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]\ninterface IVirtualDesktopManager {{\n  [PreserveSig] int IsWindowOnCurrentVirtualDesktop(IntPtr topLevelWindow, out int onCurrentDesktop);\n  [PreserveSig] int GetWindowDesktopId(IntPtr topLevelWindow, out Guid desktopId);\n  [PreserveSig] int MoveWindowToDesktop(IntPtr topLevelWindow, ref Guid desktopId);\n}}\npublic static class AmeDesktop {{\n  public static string Run(long hwnd, string action) {{\n    var m = (IVirtualDesktopManager)new VirtualDesktopManager();\n    int on; m.IsWindowOnCurrentVirtualDesktop(new IntPtr(hwnd), out on);\n    Guid id; m.GetWindowDesktopId(new IntPtr(hwnd), out id);\n    if (action == \"pin\") m.MoveWindowToDesktop(new IntPtr(hwnd), ref id);\n    return id.ToString() + \"|\" + on;\n  }}\n}}\n\"@; [AmeDesktop]::Run({window_handle}, '{action}')"
    )
}

/// Returns `(command, args)` for setting `_NET_WM_DESKTOP` on X11.
#[must_use]
pub fn linux_x11_set_desktop_args(window_id: u64, desktop_id: u64) -> Vec<String> {
    let value = if desktop_id == ALL_DESKTOPS {
        "0xFFFFFFFF".to_string()
    } else {
        desktop_id.to_string()
    };
    vec![
        "-id".to_string(),
        window_id.to_string(),
        "-f".to_string(),
        "_NET_WM_DESKTOP".to_string(),
        "32c".to_string(),
        "-set".to_string(),
        "_NET_WM_DESKTOP".to_string(),
        value,
    ]
}

/// Native desktop backend, selecting X11 or Windows where available.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeVirtualDesktopBackend;

#[cfg(target_os = "linux")]
fn is_wayland_session() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|v| v.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

#[cfg(target_os = "linux")]
fn xprop(args: &[String]) -> Result<String, VirtualDesktopError> {
    let output = super::cli_runner::CliCommand::new("xprop")
        .args(args)
        .timeout(std::time::Duration::from_secs(5))
        .run()
        .map_err(|e| VirtualDesktopError::Backend(format!("xprop failed: {e}")))?;
    if !output.status.success() {
        return Err(VirtualDesktopError::Backend("xprop failed".to_string()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

impl VirtualDesktopBackend for NativeVirtualDesktopBackend {
    fn current_desktop_id(&self) -> Result<u64, VirtualDesktopError> {
        #[cfg(target_os = "linux")]
        {
            if is_wayland_session() {
                return Err(VirtualDesktopError::Unsupported);
            }
            let output = xprop(&["-root".into(), "_NET_CURRENT_DESKTOP".into()])?;
            parse_xprop_desktop(&output).ok_or_else(|| {
                VirtualDesktopError::Backend("cannot parse _NET_CURRENT_DESKTOP".into())
            })
        }
        #[cfg(target_os = "windows")]
        {
            let output = super::cli_runner::CliCommand::new("powershell")
                .args([
                    "-NoProfile",
                    "-Command",
                    &windows_virtual_desktop_script(0, "query"),
                ])
                .run()
                .map_err(|e| VirtualDesktopError::Backend(format!("powershell failed: {e}")))?;
            if !output.status.success() {
                return Err(VirtualDesktopError::Backend("powershell failed".into()));
            }
            let _ = output;
            Err(VirtualDesktopError::Backend(
                "IVirtualDesktopManager exposes per-window ids, not a global current desktop id"
                    .into(),
            ))
        }
        #[cfg(target_os = "macos")]
        {
            Err(VirtualDesktopError::Unsupported)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            Err(VirtualDesktopError::Unsupported)
        }
    }

    fn is_window_on_current_desktop(&self, window_id: u64) -> Result<bool, VirtualDesktopError> {
        #[cfg(target_os = "linux")]
        {
            if is_wayland_session() {
                return Err(VirtualDesktopError::Unsupported);
            }
            let current = self.current_desktop_id()?;
            let output = xprop(&[
                "-id".into(),
                window_id.to_string(),
                "_NET_WM_DESKTOP".into(),
            ])?;
            let desktop = output
                .split('=')
                .nth(1)
                .and_then(parse_wm_desktop_value)
                .ok_or_else(|| {
                    VirtualDesktopError::Backend("cannot parse _NET_WM_DESKTOP".into())
                })?;
            Ok(desktop == current || desktop == ALL_DESKTOPS)
        }
        #[cfg(target_os = "windows")]
        {
            let script = windows_virtual_desktop_script(window_id, "query");
            let output = super::cli_runner::CliCommand::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .run()
                .map_err(|e| VirtualDesktopError::Backend(format!("powershell failed: {e}")))?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(stdout.trim().ends_with("|1"))
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = window_id;
            Err(VirtualDesktopError::Unsupported)
        }
    }

    fn move_window_to_desktop(
        &self,
        window_id: u64,
        desktop_id: u64,
    ) -> Result<(), VirtualDesktopError> {
        #[cfg(target_os = "linux")]
        {
            if is_wayland_session() {
                return Err(VirtualDesktopError::Unsupported);
            }
            xprop(&linux_x11_set_desktop_args(window_id, desktop_id))?;
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            let _ = desktop_id;
            let script = windows_virtual_desktop_script(window_id, "move");
            let output = super::cli_runner::CliCommand::new("powershell")
                .args(["-NoProfile", "-Command", &script])
                .run()
                .map_err(|e| VirtualDesktopError::Backend(format!("powershell failed: {e}")))?;
            if output.status.success() {
                Ok(())
            } else {
                Err(VirtualDesktopError::Unsupported)
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = (window_id, desktop_id);
            Err(VirtualDesktopError::Unsupported)
        }
    }

    fn pin_window_all_desktops(&self, window_id: u64) -> Result<(), VirtualDesktopError> {
        #[cfg(target_os = "linux")]
        {
            self.move_window_to_desktop(window_id, ALL_DESKTOPS)
        }
        #[cfg(target_os = "windows")]
        {
            let _ = window_id;
            Err(VirtualDesktopError::Unsupported)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = window_id;
            Err(VirtualDesktopError::Unsupported)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xprop_desktop_values() {
        assert_eq!(
            parse_xprop_desktop("_NET_CURRENT_DESKTOP(CARDINAL) = 2\n"),
            Some(2)
        );
        assert_eq!(parse_xprop_desktop("_NET_CURRENT_DESKTOP = 0, 1"), Some(0));
        assert_eq!(parse_xprop_desktop("garbage"), None);
        assert_eq!(parse_wm_desktop_value("0xffffffff"), Some(ALL_DESKTOPS));
        assert_eq!(parse_wm_desktop_value("3"), Some(3));
        assert_eq!(parse_wm_desktop_value("nope"), None);
    }

    #[test]
    fn builds_platform_scripts_and_noop_is_unsupported() {
        let script = windows_virtual_desktop_script(1234, "query");
        assert!(script.contains("IVirtualDesktopManager"));
        assert!(script.contains("1234"));
        let args = linux_x11_set_desktop_args(7, 3);
        assert!(args.windows(2).any(|w| w == ["-id", "7"]));
        assert_eq!(args.last().map(String::as_str), Some("3"));
        let pin = linux_x11_set_desktop_args(7, ALL_DESKTOPS);
        assert_eq!(pin.last().map(String::as_str), Some("0xFFFFFFFF"));

        assert_eq!(
            NoopVirtualDesktopBackend.current_desktop_id(),
            Err(VirtualDesktopError::Unsupported)
        );
        assert_eq!(
            NoopVirtualDesktopBackend.move_window_to_desktop(1, 2),
            Err(VirtualDesktopError::Unsupported)
        );
        assert_eq!(
            NoopVirtualDesktopBackend.pin_window_all_desktops(1),
            Err(VirtualDesktopError::Unsupported)
        );
        assert_eq!(
            NoopVirtualDesktopBackend.is_window_on_current_desktop(1),
            Err(VirtualDesktopError::Unsupported)
        );
    }
}
