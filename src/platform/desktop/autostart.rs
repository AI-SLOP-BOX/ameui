//! Login autostart contract (Windows Run key / macOS LaunchAgent /
//! XDG autostart desktop entry) (#2648).

use std::path::PathBuf;

/// Maximum accepted app identifier length in bytes.
pub const MAX_AUTOSTART_APP_ID_BYTES: usize = 64;

/// Registry location used for per-user Windows autostart entries.
pub const WINDOWS_RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// Backend controlling login-time autostart registration.
pub trait AutostartBackend {
    /// Returns `true` when autostart is currently registered for `app_id`.
    fn is_enabled(&self, app_id: &str) -> Result<bool, String>;
    /// Registers `app_id` to start with `args` at login.
    fn enable(&self, app_id: &str, args: &[String]) -> Result<(), String>;
    /// Removes the autostart registration for `app_id`.
    fn disable(&self, app_id: &str) -> Result<(), String>;
}

/// No-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAutostartBackend;

impl AutostartBackend for NoopAutostartBackend {
    fn is_enabled(&self, _app_id: &str) -> Result<bool, String> {
        Err("autostart is not connected on this platform".to_string())
    }
    fn enable(&self, _app_id: &str, _args: &[String]) -> Result<(), String> {
        Err("autostart is not connected on this platform".to_string())
    }
    fn disable(&self, _app_id: &str) -> Result<(), String> {
        Err("autostart is not connected on this platform".to_string())
    }
}

/// Validates an autostart identifier (letters, digits, `-`, `_`, `.`).
pub fn validate_autostart_app_id(app_id: &str) -> Result<(), String> {
    if app_id.is_empty() || app_id.len() > MAX_AUTOSTART_APP_ID_BYTES {
        return Err("autostart app_id must be 1-64 bytes".to_string());
    }
    if !app_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        || app_id.starts_with('.')
    {
        return Err(
            "autostart app_id may only contain ASCII letters, digits, '-', '_' and '.'".to_string(),
        );
    }
    Ok(())
}

/// Validates an autostart program path against control-character injection.
pub fn validate_autostart_program(program: &str) -> Result<(), String> {
    if program.is_empty() {
        return Err("autostart program path must not be empty".to_string());
    }
    if program.chars().any(char::is_control) {
        return Err("autostart program path contains control characters".to_string());
    }
    Ok(())
}

/// Validates autostart launch arguments against control-character injection.
pub fn validate_autostart_args(args: &[String]) -> Result<(), String> {
    if args.len() > 32 {
        return Err("autostart accepts at most 32 arguments".to_string());
    }
    for arg in args {
        if arg.len() > 512 {
            return Err("autostart argument exceeds 512 bytes".to_string());
        }
        if arg
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | '\\' | '\n' | '\r'))
        {
            return Err("autostart argument contains forbidden characters".to_string());
        }
    }
    Ok(())
}

/// Quotes one Windows command-line argument per `CommandLineToArgvW` rules.
fn windows_quote_arg(arg: &str) -> String {
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            other => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(other);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// Builds the Windows `Run` registry command line for `path` and `args`.
pub fn windows_run_command(path: &str, args: &[String]) -> Result<String, String> {
    validate_autostart_program(path)?;
    validate_autostart_args(args)?;
    let mut parts = vec![windows_quote_arg(path), windows_quote_arg("--autostart")];
    parts.extend(args.iter().map(|arg| windows_quote_arg(arg)));
    Ok(parts.join(" "))
}

/// Escapes text for XML plist string content.
fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Builds a LaunchAgent plist that launches `program` with `args` at login.
pub fn macos_launch_agent_plist(
    app_id: &str,
    program: &str,
    args: &[String],
) -> Result<String, String> {
    validate_autostart_app_id(app_id)?;
    validate_autostart_program(program)?;
    validate_autostart_args(args)?;
    let label = format!("com.ameui.autostart.{app_id}");
    let mut arguments = format!(
        "      <string>{}</string>\n      <string>{}</string>\n",
        xml_escape(program),
        xml_escape("--autostart")
    );
    for arg in args {
        arguments.push_str(&format!("      <string>{}</string>\n", xml_escape(arg)));
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>{label}</string>\n  <key>ProgramArguments</key>\n  <array>\n{arguments}  </array>\n  <key>RunAtLoad</key>\n  <true/>\n</dict>\n</plist>\n"
    ))
}

/// Quotes one argument for a `.desktop` `Exec=` line.
pub fn desktop_exec_quote(arg: &str) -> String {
    let escaped = arg
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$")
        .replace('%', "%%");
    format!("\"{escaped}\"")
}

/// Builds the XDG autostart desktop entry for `app_id`.
pub fn linux_desktop_entry(app_id: &str, program: &str, args: &[String]) -> Result<String, String> {
    validate_autostart_app_id(app_id)?;
    validate_autostart_program(program)?;
    validate_autostart_args(args)?;
    let mut exec = vec![
        desktop_exec_quote(program),
        desktop_exec_quote("--autostart"),
    ];
    exec.extend(args.iter().map(|arg| desktop_exec_quote(arg)));
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={app_id}\nExec={}\nX-GNOME-Autostart-enabled=true\nTerminal=false\n",
        exec.join(" ")
    ))
}

/// Atomically replaces an autostart entry so a crash or concurrent launch
/// cannot observe a truncated `.desktop` file or LaunchAgent plist.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn write_autostart_file(path: &std::path::Path, content: &str, what: &str) -> Result<(), String> {
    crate::atomic_file::write_file_atomic(path, content.as_bytes())
        .map_err(|e| format!("cannot write {what}: {e}"))
}

/// Path of the XDG autostart entry under `config_home`.
#[must_use]
pub fn linux_autostart_path(config_home: &std::path::Path, app_id: &str) -> PathBuf {
    config_home
        .join("autostart")
        .join(format!("{app_id}.desktop"))
}

/// Path of the macOS LaunchAgent plist under `home`.
#[must_use]
pub fn macos_launch_agent_path(home: &std::path::Path, app_id: &str) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("com.ameui.autostart.{app_id}.plist"))
}

/// Native desktop autostart backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeAutostartBackend;

fn current_executable() -> Result<(PathBuf, Vec<String>), String> {
    let exe = std::env::current_exe()
        .map_err(|_| "cannot resolve the current executable path".to_string())?;
    let exe = exe
        .to_str()
        .ok_or_else(|| "executable path is not UTF-8".to_string())?;
    Ok((PathBuf::from(exe), Vec::new()))
}

impl AutostartBackend for NativeAutostartBackend {
    fn is_enabled(&self, app_id: &str) -> Result<bool, String> {
        validate_autostart_app_id(app_id)?;
        #[cfg(target_os = "linux")]
        {
            let config_home = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                .ok_or_else(|| "cannot determine XDG_CONFIG_HOME".to_string())?;
            Ok(linux_autostart_path(&config_home, app_id).exists())
        }
        #[cfg(target_os = "macos")]
        {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| "cannot determine HOME".to_string())?;
            Ok(macos_launch_agent_path(&home, app_id).exists())
        }
        #[cfg(target_os = "windows")]
        {
            let output = super::cli_runner::CliCommand::new("reg")
                .args(["query", WINDOWS_RUN_KEY, "/v", app_id])
                .run()
                .map_err(|e| format!("reg query failed: {e}"))?;
            Ok(output.status.success())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            Err("autostart is not connected on this platform".to_string())
        }
    }

    fn enable(&self, app_id: &str, args: &[String]) -> Result<(), String> {
        validate_autostart_app_id(app_id)?;
        validate_autostart_args(args)?;
        let (exe, _) = current_executable()?;
        let exe = exe.to_string_lossy();
        #[cfg(target_os = "linux")]
        {
            let config_home = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                .ok_or_else(|| "cannot determine XDG_CONFIG_HOME".to_string())?;
            let path = linux_autostart_path(&config_home, app_id);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create autostart directory: {e}"))?;
            }
            let entry = linux_desktop_entry(app_id, &exe, args)?;
            write_autostart_file(&path, &entry, "autostart entry")
        }
        #[cfg(target_os = "macos")]
        {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| "cannot determine HOME".to_string())?;
            let path = macos_launch_agent_path(&home, app_id);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create LaunchAgents directory: {e}"))?;
            }
            let plist = macos_launch_agent_plist(app_id, &exe, args)?;
            write_autostart_file(&path, &plist, "LaunchAgent plist")
        }
        #[cfg(target_os = "windows")]
        {
            let command = windows_run_command(&exe, args)?;
            let output = super::cli_runner::CliCommand::new("reg")
                .args([
                    "add",
                    WINDOWS_RUN_KEY,
                    "/v",
                    app_id,
                    "/t",
                    "REG_SZ",
                    "/d",
                    &command,
                    "/f",
                ])
                .run()
                .map_err(|e| format!("reg add failed: {e}"))?;
            if output.status.success() {
                Ok(())
            } else {
                Err("reg add failed".to_string())
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = exe;
            Err("autostart is not connected on this platform".to_string())
        }
    }

    fn disable(&self, app_id: &str) -> Result<(), String> {
        validate_autostart_app_id(app_id)?;
        #[cfg(target_os = "linux")]
        {
            let config_home = std::env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                .ok_or_else(|| "cannot determine XDG_CONFIG_HOME".to_string())?;
            let path = linux_autostart_path(&config_home, app_id);
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("cannot remove autostart entry: {e}")),
            }
        }
        #[cfg(target_os = "macos")]
        {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .ok_or_else(|| "cannot determine HOME".to_string())?;
            let path = macos_launch_agent_path(&home, app_id);
            match std::fs::remove_file(&path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("cannot remove LaunchAgent plist: {e}")),
            }
        }
        #[cfg(target_os = "windows")]
        {
            let exists = super::cli_runner::CliCommand::new("reg")
                .args(["query", WINDOWS_RUN_KEY, "/v", app_id])
                .run()
                .map_err(|e| format!("reg query failed: {e}"))?;
            if !exists.status.success() {
                return Ok(());
            }
            let output = super::cli_runner::CliCommand::new("reg")
                .args(["delete", WINDOWS_RUN_KEY, "/v", app_id, "/f"])
                .run()
                .map_err(|e| format!("reg delete failed: {e}"))?;
            if output.status.success() {
                Ok(())
            } else {
                Err("reg delete failed".to_string())
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            Err("autostart is not connected on this platform".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_app_ids_and_args() {
        assert!(validate_autostart_app_id("com.example.app").is_ok());
        assert!(validate_autostart_app_id("").is_err());
        assert!(validate_autostart_app_id("../evil").is_err());
        assert!(validate_autostart_app_id("has space").is_err());
        assert!(validate_autostart_args(&["--minimized".into()]).is_ok());
        assert!(validate_autostart_args(&["--x\nrm -rf".into()]).is_err());
        assert!(validate_autostart_args(&["a\"b".into()]).is_err());
    }

    #[test]
    fn builds_platform_registrations() {
        let args = vec!["--minimized".to_string()];
        let run = windows_run_command(r"C:\Program Files\App\app.exe", &args).unwrap();
        assert_eq!(
            run,
            r#""C:\Program Files\App\app.exe" "--autostart" "--minimized""#
        );
        assert!(windows_run_command("a b", &["x\"y".into()]).is_err());
        assert!(windows_quote_arg("x\"y").contains("\\\""));
        let entry = linux_desktop_entry("app", "/opt/app", &args).unwrap();
        assert!(entry.contains("Exec=\"/opt/app\" \"--autostart\" \"--minimized\""));
        let plist = macos_launch_agent_plist("app", "/Applications/App.app", &args).unwrap();
        assert!(plist.contains("com.ameui.autostart.app"));
        assert!(plist.contains("<string>--autostart</string>"));
        assert!(plist.contains("<string>--minimized</string>"));
        let escaped = macos_launch_agent_plist("app", "/tmp/a&b", &[]).unwrap();
        assert!(escaped.contains("/tmp/a&amp;b"));
        assert!(linux_desktop_entry("bad/id", "/opt/app", &[]).is_err());
        assert!(desktop_exec_quote("a%b").contains("%%"));
    }

    #[test]
    fn rejects_control_characters_in_program_paths() {
        assert!(validate_autostart_program("/opt/app").is_ok());
        assert!(validate_autostart_program("").is_err());
        assert!(validate_autostart_program("/opt/app\nExec=/bin/sh").is_err());
        assert!(validate_autostart_program("/opt/app\r").is_err());
        assert!(validate_autostart_program("/opt/app\0").is_err());
        assert!(linux_desktop_entry("app", "/opt/app\nExec=/bin/sh", &[]).is_err());
        assert!(macos_launch_agent_plist("app", "/Applications/App\n.plist", &[]).is_err());
        assert!(windows_run_command("C:\\App\n.exe", &[]).is_err());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn autostart_entries_are_replaced_atomically() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-autostart-atomic-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.desktop");
        write_autostart_file(&path, "[Desktop Entry]\n", "autostart entry").unwrap();
        write_autostart_file(&path, "[Desktop Entry]\nExec=app\n", "autostart entry").unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[Desktop Entry]\nExec=app\n"
        );
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries.len(), 1, "atomic write must not leave temp files");

        #[cfg(unix)]
        {
            let real = dir.join("real.desktop");
            std::fs::write(&real, "keep").unwrap();
            let link = dir.join("link.desktop");
            std::os::unix::fs::symlink(&real, &link).unwrap();
            assert!(write_autostart_file(&link, "replace", "autostart entry").is_err());
            assert_eq!(std::fs::read_to_string(&real).unwrap(), "keep");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn noop_backend_is_honest() {
        assert!(NoopAutostartBackend.is_enabled("app").is_err());
        assert!(NoopAutostartBackend.enable("app", &[]).is_err());
        assert!(NoopAutostartBackend.disable("app").is_err());
    }
}
