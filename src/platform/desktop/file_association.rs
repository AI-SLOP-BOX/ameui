//! Runtime URL scheme and file-type association contract
//! (Windows `HKCU\Software\Classes`, macOS `LSSetDefaultHandlerForURLScheme`,
//! Linux `.desktop` + `xdg-mime`) (#2649).

/// Maximum accepted URL scheme length.
pub const MAX_SCHEME_LEN: usize = 64;
/// Maximum accepted file extension length (excluding the dot).
pub const MAX_EXTENSION_LEN: usize = 32;

/// Backend registering URL schemes and file types with the desktop OS.
pub trait FileAssociationBackend {
    fn register_scheme(&self, scheme: &str, handler_id: &str) -> Result<(), String>;
    fn unregister_scheme(&self, scheme: &str) -> Result<(), String>;
    fn is_default_scheme_handler(&self, scheme: &str, handler_id: &str) -> Result<bool, String>;
    fn register_file_type(
        &self,
        extension: &str,
        mime_type: &str,
        handler_id: &str,
    ) -> Result<(), String>;
}

/// No-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopFileAssociationBackend;

impl FileAssociationBackend for NoopFileAssociationBackend {
    fn register_scheme(&self, _scheme: &str, _handler_id: &str) -> Result<(), String> {
        Err("file association is not connected on this platform".to_string())
    }
    fn unregister_scheme(&self, _scheme: &str) -> Result<(), String> {
        Err("file association is not connected on this platform".to_string())
    }
    fn is_default_scheme_handler(&self, _scheme: &str, _handler_id: &str) -> Result<bool, String> {
        Err("file association is not connected on this platform".to_string())
    }
    fn register_file_type(
        &self,
        _extension: &str,
        _mime_type: &str,
        _handler_id: &str,
    ) -> Result<(), String> {
        Err("file association is not connected on this platform".to_string())
    }
}

/// Validates a custom URL scheme name (`[A-Za-z][A-Za-z0-9+.-]*`).
pub fn validate_scheme(scheme: &str) -> Result<(), String> {
    let mut bytes = scheme.bytes();
    let Some(first) = bytes.next() else {
        return Err("URL scheme must not be empty".to_string());
    };
    if scheme.len() > MAX_SCHEME_LEN {
        return Err(format!("URL scheme must be at most {MAX_SCHEME_LEN} bytes"));
    }
    if !first.is_ascii_alphabetic()
        || !bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return Err("URL scheme must match [A-Za-z][A-Za-z0-9+.-]*".to_string());
    }
    if matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "file" | "javascript" | "data"
    ) {
        return Err("reserved URL scheme cannot be registered".to_string());
    }
    Ok(())
}

/// Validates a file extension (with or without a leading dot).
pub fn validate_extension(extension: &str) -> Result<(), String> {
    let ext = extension.strip_prefix('.').unwrap_or(extension);
    if ext.is_empty() || ext.len() > MAX_EXTENSION_LEN {
        return Err("extension must be 1-32 alphanumeric characters".to_string());
    }
    if !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("extension must be alphanumeric".to_string());
    }
    Ok(())
}

/// Validates a MIME type (`type/subtype`).
pub fn validate_mime_type(mime: &str) -> Result<(), String> {
    let Some((kind, subtype)) = mime.split_once('/') else {
        return Err("MIME type must be type/subtype".to_string());
    };
    let valid_token = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'+' | b'-' | b'_'))
    };
    if !valid_token(kind) || !valid_token(subtype) {
        return Err("MIME type must be type/subtype".to_string());
    }
    Ok(())
}

/// Validates a handler identifier used for desktop entries / registry keys.
pub fn validate_handler_id(handler_id: &str) -> Result<(), String> {
    if handler_id.is_empty()
        || handler_id.len() > 128
        || handler_id.starts_with('.')
        || !handler_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err("handler_id contains unsupported characters".to_string());
    }
    Ok(())
}

/// Windows registry key path for a user-scoped URL scheme handler.
#[must_use]
pub fn windows_scheme_registry_key(scheme: &str) -> String {
    format!(r"HKCU\Software\Classes\{scheme}")
}

/// Extracts the default (`/ve`) `REG_SZ` value data from `reg query` stdout.
///
/// `reg query <key> /ve` prints lines of the form `<value name>    REG_SZ    <data>`
/// after a header line with the key path. The value name for `/ve` is
/// localized, so only the `REG_SZ` type token is matched. Returns the trimmed
/// value data, or `None` when no `REG_SZ` value is present.
#[must_use]
pub fn windows_parse_reg_sz_default(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        // `reg query` indents value lines; unindented lines are key headers.
        if !line.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = line.trim_start();
        // Skip the value name token before matching the REG_SZ type token.
        let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let rest = rest[name_end..].trim_start();
        let type_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (token, tail) = rest.split_at(type_end);
        if token.eq_ignore_ascii_case("REG_SZ") {
            return Some(tail.trim().to_string());
        }
    }
    None
}

/// Returns whether `reg query <key> /ve` stdout registers `expected` as the
/// default value, comparing the full value data for exact equality.
#[must_use]
pub fn windows_reg_sz_matches(stdout: &str, expected: &str) -> bool {
    windows_parse_reg_sz_default(stdout).is_some_and(|value| value == expected.trim())
}

/// Linux desktop entry name for a scheme handler.
#[must_use]
pub fn linux_desktop_id(handler_id: &str) -> String {
    if handler_id.ends_with(".desktop") {
        handler_id.to_string()
    } else {
        format!("{handler_id}.desktop")
    }
}

/// Builds the XDG desktop entry registering `scheme` for `handler_id`.
pub fn linux_scheme_desktop_entry(
    scheme: &str,
    handler_id: &str,
    exec_line: &str,
) -> Result<String, String> {
    validate_scheme(scheme)?;
    validate_handler_id(handler_id)?;
    if exec_line.contains('\n') || exec_line.contains('\r') {
        return Err("exec line must be a single line".to_string());
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={handler_id}\nExec={exec_line}\nNoDisplay=true\nMimeType=x-scheme-handler/{scheme};\nX-AmeUI-Managed=true\n"
    ))
}

/// Builds the XDG desktop entry registering a file extension for `handler_id`.
pub fn linux_file_type_desktop_entry(
    extension: &str,
    mime_type: &str,
    handler_id: &str,
    exec_line: &str,
) -> Result<String, String> {
    validate_extension(extension)?;
    validate_mime_type(mime_type)?;
    validate_handler_id(handler_id)?;
    if exec_line.contains('\n') || exec_line.contains('\r') {
        return Err("exec line must be a single line".to_string());
    }
    Ok(format!(
        "[Desktop Entry]\nType=Application\nName={handler_id}\nExec={exec_line}\nNoDisplay=true\nMimeType={mime_type};\nX-AmeUI-Managed=true\n"
    ))
}

/// Returns the `xdg-mime default` arguments binding `mime_type` to `desktop_id`.
#[must_use]
pub fn linux_xdg_mime_default_args(mime_type: &str, desktop_id: &str) -> [String; 3] {
    [
        "default".to_string(),
        desktop_id.to_string(),
        mime_type.to_string(),
    ]
}

/// Returns the MIME type associated with a custom URL scheme handler.
#[must_use]
pub fn scheme_mime_type(scheme: &str) -> String {
    format!("x-scheme-handler/{scheme}")
}

fn applications_dir() -> Result<std::path::PathBuf, String> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share"))
        })
        .ok_or_else(|| "cannot determine XDG_DATA_HOME".to_string())?;
    Ok(data_home.join("applications"))
}

fn linux_write_desktop(desktop_id: &str, content: &str) -> Result<(), String> {
    let dir = applications_dir()?;
    write_desktop_entry(&dir, desktop_id, content)
}

fn write_desktop_entry(
    dir: &std::path::Path,
    desktop_id: &str,
    content: &str,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create applications dir: {e}"))?;
    crate::atomic_file::write_file_atomic(&dir.join(desktop_id), content.as_bytes())
        .map_err(|e| format!("cannot write desktop entry: {e}"))
}

fn linux_xdg_mime(args: &[String]) -> Result<String, String> {
    let output = super::cli_runner::CliCommand::new("xdg-mime")
        .args(args)
        .timeout(std::time::Duration::from_secs(10))
        .run()
        .map_err(|e| format!("xdg-mime failed: {e}"))?;
    if !output.status.success() {
        return Err("xdg-mime failed".to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Native desktop file-association backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeFileAssociationBackend;

fn default_exec_line() -> Result<String, String> {
    let exe =
        std::env::current_exe().map_err(|_| "cannot resolve current executable".to_string())?;
    let exe = exe
        .to_str()
        .ok_or_else(|| "executable path is not UTF-8".to_string())?;
    Ok(format!("{} %u", super::autostart::desktop_exec_quote(exe)))
}

impl FileAssociationBackend for NativeFileAssociationBackend {
    fn register_scheme(&self, scheme: &str, handler_id: &str) -> Result<(), String> {
        validate_scheme(scheme)?;
        validate_handler_id(handler_id)?;
        #[cfg(target_os = "linux")]
        {
            let desktop_id = linux_desktop_id(handler_id);
            let entry = linux_scheme_desktop_entry(scheme, handler_id, &default_exec_line()?)?;
            linux_write_desktop(&desktop_id, &entry)?;
            linux_xdg_mime(&linux_xdg_mime_default_args(
                &scheme_mime_type(scheme),
                &desktop_id,
            ))?;
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            let exe = std::env::current_exe()
                .map_err(|_| "cannot resolve current executable".to_string())?;
            let exe = exe.to_string_lossy();
            let key = windows_scheme_registry_key(scheme);
            let command = format!("\"{exe}\" \"%1\"");
            let commands = [
                vec![
                    "add".to_string(),
                    key.clone(),
                    "/ve".into(),
                    "/d".into(),
                    format!("URL:{scheme}"),
                    "/f".into(),
                ],
                vec![
                    "add".to_string(),
                    key.clone(),
                    "/v".into(),
                    "URL Protocol".into(),
                    "/d".into(),
                    String::new(),
                    "/f".into(),
                ],
                vec![
                    "add".to_string(),
                    format!("{key}\\shell\\open\\command"),
                    "/ve".into(),
                    "/d".into(),
                    command,
                    "/f".into(),
                ],
            ];
            for args in commands {
                let output = super::cli_runner::CliCommand::new("reg")
                    .args(&args)
                    .run()
                    .map_err(|e| format!("reg add failed: {e}"))?;
                if !output.status.success() {
                    return Err("reg add failed".to_string());
                }
            }
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            let _ = handler_id;
            Err("macOS URL schemes must be declared in Info.plist CFBundleURLTypes and registered with LSRegisterURL; runtime mutation is unsupported".to_string())
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            Err("file association is not connected on this platform".to_string())
        }
    }

    fn unregister_scheme(&self, scheme: &str) -> Result<(), String> {
        validate_scheme(scheme)?;
        #[cfg(target_os = "linux")]
        {
            let _ = apps_remove_by_mime(&scheme_mime_type(scheme))?;
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            let key = windows_scheme_registry_key(scheme);
            let exists = super::cli_runner::CliCommand::new("reg")
                .args(["query", &key])
                .run()
                .map_err(|e| format!("reg query failed: {e}"))?;
            if !exists.status.success() {
                return Ok(());
            }
            let output = super::cli_runner::CliCommand::new("reg")
                .args(["delete", &key, "/f"])
                .run()
                .map_err(|e| format!("reg delete failed: {e}"))?;
            if output.status.success() {
                Ok(())
            } else {
                Err("reg delete failed".to_string())
            }
        }
        #[cfg(target_os = "macos")]
        {
            Err("macOS URL scheme unregistration is unsupported at runtime".to_string())
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            Err("file association is not connected on this platform".to_string())
        }
    }

    fn is_default_scheme_handler(&self, scheme: &str, handler_id: &str) -> Result<bool, String> {
        validate_scheme(scheme)?;
        validate_handler_id(handler_id)?;
        #[cfg(target_os = "linux")]
        {
            let output = linux_xdg_mime(&[
                "query".to_string(),
                "default".to_string(),
                scheme_mime_type(scheme),
            ])?;
            Ok(output == linux_desktop_id(handler_id))
        }
        #[cfg(target_os = "windows")]
        {
            let _ = handler_id;
            let key = windows_scheme_registry_key(scheme);
            let command_key = format!("{key}\\shell\\open\\command");
            let output = super::cli_runner::CliCommand::new("reg")
                .args(["query", &command_key, "/ve"])
                .run()
                .map_err(|e| format!("reg query failed: {e}"))?;
            if !output.status.success() {
                return Ok(false);
            }
            let exe = std::env::current_exe()
                .map_err(|_| "cannot resolve current executable".to_string())?
                .to_string_lossy()
                .into_owned();
            let expected = format!("\"{exe}\" \"%1\"");
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(windows_reg_sz_matches(&stdout, &expected))
        }
        #[cfg(target_os = "macos")]
        {
            let _ = handler_id;
            Err(
                "querying the default macOS URL handler requires LaunchServices API access"
                    .to_string(),
            )
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            Err("file association is not connected on this platform".to_string())
        }
    }

    fn register_file_type(
        &self,
        extension: &str,
        mime_type: &str,
        handler_id: &str,
    ) -> Result<(), String> {
        validate_extension(extension)?;
        validate_mime_type(mime_type)?;
        validate_handler_id(handler_id)?;
        #[cfg(target_os = "linux")]
        {
            let desktop_id = linux_desktop_id(handler_id);
            let entry = linux_file_type_desktop_entry(
                extension,
                mime_type,
                handler_id,
                &default_exec_line()?,
            )?;
            linux_write_desktop(&desktop_id, &entry)?;
            linux_xdg_mime(&linux_xdg_mime_default_args(mime_type, &desktop_id))?;
            Ok(())
        }
        #[cfg(target_os = "windows")]
        {
            let ext = extension.strip_prefix('.').unwrap_or(extension);
            let exe = std::env::current_exe()
                .map_err(|_| "cannot resolve current executable".to_string())?;
            let exe = exe.to_string_lossy();
            let prog_id = format!("AmeUI.{handler_id}.{}", ext.to_ascii_lowercase());
            let command = format!("\"{exe}\" \"%1\"");
            let entries: Vec<(String, String, String)> = vec![
                (
                    windows_scheme_registry_key(&format!(".{ext}")),
                    "".into(),
                    prog_id.clone(),
                ),
                (
                    windows_scheme_registry_key(&prog_id),
                    "".into(),
                    format!("{ext} File"),
                ),
                (
                    windows_scheme_registry_key(&prog_id),
                    "Content Type".into(),
                    mime_type.to_string(),
                ),
                (
                    windows_scheme_registry_key(&format!("{prog_id}\\shell\\open\\command")),
                    "".into(),
                    command,
                ),
            ];
            for (key, value_name, value) in entries {
                let mut args = vec!["add".to_string(), key];
                if value_name.is_empty() {
                    args.extend(["/ve".to_string(), "/d".to_string(), value, "/f".to_string()]);
                } else {
                    args.extend([
                        "/v".to_string(),
                        value_name,
                        "/d".to_string(),
                        value,
                        "/f".to_string(),
                    ]);
                }
                let output = super::cli_runner::CliCommand::new("reg")
                    .args(&args)
                    .run()
                    .map_err(|e| format!("reg add failed: {e}"))?;
                if !output.status.success() {
                    return Err("reg add failed".to_string());
                }
            }
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            let _ = (extension, mime_type, handler_id);
            Err(
                "macOS file type associations must be declared in Info.plist CFBundleDocumentTypes"
                    .to_string(),
            )
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
        {
            Err("file association is not connected on this platform".to_string())
        }
    }
}

#[cfg(target_os = "linux")]
fn apps_remove_by_mime(mime_type: &str) -> Result<bool, String> {
    let dir = applications_dir()?;
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("cannot read applications dir: {error}")),
    };
    let needle = format!("MimeType={mime_type};");
    let mut removed = false;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("desktop") {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let managed = content
            .lines()
            .any(|line| line.trim() == "X-AmeUI-Managed=true");
        let exact_mime = content.lines().any(|line| line.trim() == needle);
        if managed && exact_mime {
            std::fs::remove_file(&path).map_err(|e| format!("cannot remove desktop entry: {e}"))?;
            removed = true;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_schemes_extensions_and_mime_types() {
        assert!(validate_scheme("ame").is_ok());
        assert!(validate_scheme("my-app.v1").is_ok());
        assert!(validate_scheme("").is_err());
        assert!(validate_scheme("1bad").is_err());
        assert!(validate_scheme("has space").is_err());
        assert!(validate_scheme("https").is_err());
        assert!(validate_scheme("javascript").is_err());
        assert!(validate_extension(".pdf").is_ok());
        assert!(validate_extension("jpg").is_ok());
        assert!(validate_extension("").is_err());
        assert!(validate_extension("../x").is_err());
        assert!(validate_mime_type("application/pdf").is_ok());
        assert!(validate_mime_type("text/plain").is_ok());
        assert!(validate_mime_type("javascript").is_err());
        assert!(validate_mime_type("a/b/c").is_err());
        assert!(validate_handler_id("com.example.app").is_ok());
        assert!(validate_handler_id("../evil").is_err());
    }

    #[test]
    fn builds_platform_association_payloads() {
        assert_eq!(
            windows_scheme_registry_key("ame"),
            r"HKCU\Software\Classes\ame"
        );
        let entry =
            linux_scheme_desktop_entry("ame", "com.example.app", "\"/opt/app\" %u").unwrap();
        assert!(entry.contains("MimeType=x-scheme-handler/ame;"));
        assert!(entry.contains("Exec=\"/opt/app\" %u"));
        assert!(linux_scheme_desktop_entry("bad scheme", "app", "x").is_err());
        let file_entry =
            linux_file_type_desktop_entry(".pdf", "application/pdf", "app", "app %f").unwrap();
        assert!(file_entry.contains("MimeType=application/pdf;"));
        assert_eq!(
            linux_xdg_mime_default_args("x-scheme-handler/ame", "app.desktop"),
            ["default", "app.desktop", "x-scheme-handler/ame"]
        );
        assert_eq!(linux_desktop_id("app"), "app.desktop");
        assert_eq!(linux_desktop_id("app.desktop"), "app.desktop");
        assert_eq!(scheme_mime_type("ame"), "x-scheme-handler/ame");
        assert!(
            NoopFileAssociationBackend
                .register_scheme("ame", "app")
                .is_err()
        );
    }

    #[test]
    fn windows_reg_query_parses_reg_sz_and_matches_exactly() {
        let expected = r#""C:\Program Files\App\app.exe" "%1""#;
        let stdout = "\r\nHKEY_CURRENT_USER\\Software\\Classes\\ame\\shell\\open\\command\r\n    (Default)    REG_SZ    \"C:\\Program Files\\App\\app.exe\" \"%1\"\r\n\r\n";
        assert_eq!(
            windows_parse_reg_sz_default(stdout).as_deref(),
            Some(expected)
        );
        assert!(windows_reg_sz_matches(stdout, expected));
        assert!(!windows_reg_sz_matches(
            stdout,
            r#""C:\Program Files\App\app.exe""#
        ));
        let with_extra_args =
            "    (Default)    REG_SZ    \"C:\\Program Files\\App\\app.exe\" \"%1\" --flag\r\n";
        assert!(!windows_reg_sz_matches(with_extra_args, expected));
        let chained = "    (Default)    REG_SZ    launcher.exe \"C:\\Program Files\\App\\app.exe\" \"%1\"\r\n";
        assert!(!windows_reg_sz_matches(chained, expected));
        let localized = "    (Standard)    REG_SZ    \"C:\\App\\a.exe\" \"%1\"\r\n";
        assert_eq!(
            windows_parse_reg_sz_default(localized).as_deref(),
            Some(r#""C:\App\a.exe" "%1""#)
        );
        assert_eq!(
            windows_parse_reg_sz_default("    (Default)    REG_EXPAND_SZ    %1"),
            None
        );
        assert_eq!(windows_parse_reg_sz_default(""), None);
        let header_with_token = "HKEY_CURRENT_USER\\Software\\Classes\\REG_SZ\\command\r\n    (Default)    REG_SZ    actual value\r\n";
        assert_eq!(
            windows_parse_reg_sz_default(header_with_token).as_deref(),
            Some("actual value")
        );
        let header_only = "HKEY_CURRENT_USER\\Software\\Classes\\REG_SZ\\command\r\n";
        assert_eq!(windows_parse_reg_sz_default(header_only), None);
        let name_is_token = "    REG_SZ    REG_EXPAND_SZ    %1\r\n";
        assert_eq!(windows_parse_reg_sz_default(name_is_token), None);
    }

    #[test]
    fn desktop_entries_are_replaced_atomically() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-file-association-atomic-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        write_desktop_entry(&dir, "ame.desktop", "[Desktop Entry]\n").unwrap();
        write_desktop_entry(&dir, "ame.desktop", "[Desktop Entry]\nName=Ame\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("ame.desktop")).unwrap(),
            "[Desktop Entry]\nName=Ame\n"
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
            assert!(write_desktop_entry(&dir, "link.desktop", "replace").is_err());
            assert_eq!(std::fs::read_to_string(&real).unwrap(), "keep");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
