//! Native desktop SecureStore backends (macOS Keychain, Linux Secret Service,
//! Windows Credential Manager) (#2657).
//!
//! All implementations reuse the validation and redaction contract from
//! [`super::secure_store`], never fall back to plaintext storage, and never
//! place secret material in process arguments.

use super::secure_store::{SecureStore, validate_secure_store_key, validate_secure_store_value};

/// Maximum accepted service name length.
pub const MAX_SERVICE_NAME_BYTES: usize = 128;

/// Validates the service/namespace used to scope credentials.
pub fn validate_service_name(service: &str) -> Result<(), String> {
    if service.is_empty() || service.len() > MAX_SERVICE_NAME_BYTES {
        return Err("secure store service must be 1-128 bytes".to_string());
    }
    if service
        .chars()
        .any(|c| c == '\0' || c.is_control() || c.is_whitespace())
    {
        return Err(
            "secure store service must not contain whitespace or control characters".to_string(),
        );
    }
    Ok(())
}

/// Native desktop credential store scoped to `service`.
#[derive(Clone, Debug)]
pub struct NativeSecureStore {
    service: String,
}

impl Default for NativeSecureStore {
    fn default() -> Self {
        Self::new("ameui")
    }
}

impl NativeSecureStore {
    /// Creates a native store scoped to `service`.
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    /// Returns the service identifier used by this store.
    #[must_use]
    pub fn service(&self) -> &str {
        &self.service
    }
}

impl SecureStore for NativeSecureStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        validate_secure_store_key(key)?;
        validate_service_name(&self.service)?;
        #[cfg(target_os = "linux")]
        {
            linux_secret_service::get(&self.service, key)
        }
        #[cfg(target_os = "macos")]
        {
            macos_keychain::get(&self.service, key)
        }
        #[cfg(target_os = "windows")]
        {
            windows_credential::get(&self.service, key)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            Err("no native secure store is available on this platform".to_string())
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        validate_secure_store_key(key)?;
        validate_secure_store_value(value)?;
        validate_service_name(&self.service)?;
        #[cfg(target_os = "linux")]
        {
            linux_secret_service::set(&self.service, key, value)
        }
        #[cfg(target_os = "macos")]
        {
            macos_keychain::set(&self.service, key, value)
        }
        #[cfg(target_os = "windows")]
        {
            windows_credential::set(&self.service, key, value)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = value;
            Err("no native secure store is available on this platform".to_string())
        }
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        validate_secure_store_key(key)?;
        validate_service_name(&self.service)?;
        #[cfg(target_os = "linux")]
        {
            linux_secret_service::delete(&self.service, key)
        }
        #[cfg(target_os = "macos")]
        {
            macos_keychain::delete(&self.service, key)
        }
        #[cfg(target_os = "windows")]
        {
            windows_credential::delete(&self.service, key)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            Err("no native secure store is available on this platform".to_string())
        }
    }
}

/// Builds the target name used by Windows Credential Manager.
#[must_use]
pub fn windows_credential_target(service: &str, key: &str) -> String {
    format!("{service}/{key}")
}

/// Builds the `secret-tool` lookup command arguments.
#[must_use]
pub fn linux_secret_tool_lookup_args(service: &str, key: &str) -> Vec<String> {
    vec![
        "lookup".to_string(),
        "service".to_string(),
        service.to_string(),
        "account".to_string(),
        key.to_string(),
    ]
}

/// Builds the `secret-tool` store command arguments (secret is sent on stdin).
#[must_use]
pub fn linux_secret_tool_store_args(service: &str, key: &str) -> Vec<String> {
    vec![
        "store".to_string(),
        format!("--label={service}:{key}"),
        "service".to_string(),
        service.to_string(),
        "account".to_string(),
        key.to_string(),
    ]
}

/// Builds the `secret-tool` clear command arguments.
#[must_use]
pub fn linux_secret_tool_clear_args(service: &str, key: &str) -> Vec<String> {
    vec![
        "clear".to_string(),
        "service".to_string(),
        service.to_string(),
        "account".to_string(),
        key.to_string(),
    ]
}

#[cfg(any(target_os = "macos", test))]
fn macos_security_quote(value: &str) -> Result<String, String> {
    if value.chars().any(char::is_control) {
        return Err(
            "keychain values must not contain control characters in the macOS bridge".to_string(),
        );
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out.push('"');
    Ok(out)
}

/// Builds the `security -i` script for storing an item without placing the
/// secret in process arguments.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn macos_keychain_store_script(
    service: &str,
    key: &str,
    value: &str,
) -> Result<String, String> {
    Ok(format!(
        "add-generic-password -U -s {} -a {} -w {}\n",
        macos_security_quote(service)?,
        macos_security_quote(key)?,
        macos_security_quote(value)?
    ))
}

#[cfg(any(target_os = "windows", test))]
fn credential_blob_utf16(value: &str) -> Result<Vec<u16>, String> {
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() * 2 > 5 * 512 {
        return Err("secure store value exceeds the Windows credential blob limit".to_string());
    }
    Ok(units)
}

#[cfg(target_os = "linux")]
mod linux_secret_service {
    use super::*;

    fn run(args: Vec<String>, stdin: Option<&str>) -> Result<std::process::Output, String> {
        let mut command = super::super::cli_runner::CliCommand::new("secret-tool");
        command
            .args(args)
            .timeout(std::time::Duration::from_secs(10));
        if let Some(value) = stdin {
            command.stdin(value.as_bytes());
        }
        command.run().map_err(|error| match error {
            super::super::cli_runner::CliError::Missing { .. } => {
                "Secret Service backend (secret-tool) is not installed".to_string()
            }
            other => format!("secret-tool failed: {other}"),
        })
    }

    pub(super) fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        let output = run(linux_secret_tool_lookup_args(service, key), None)?;
        if output.status.success() {
            let value = String::from_utf8_lossy(&output.stdout)
                .trim_end_matches(['\r', '\n'])
                .to_string();
            if value.is_empty() {
                Ok(None)
            } else {
                Ok(Some(value))
            }
        } else if output.stderr.is_empty() {
            Ok(None)
        } else {
            Err("Secret Service lookup failed".to_string())
        }
    }

    pub(super) fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        let output = run(linux_secret_tool_store_args(service, key), Some(value))?;
        if output.status.success() {
            Ok(())
        } else {
            Err("Secret Service store failed".to_string())
        }
    }

    pub(super) fn delete(service: &str, key: &str) -> Result<(), String> {
        let output = run(linux_secret_tool_clear_args(service, key), None)?;
        if output.status.success() {
            Ok(())
        } else {
            Err("Secret Service delete failed".to_string())
        }
    }
}

#[cfg(target_os = "macos")]
mod macos_keychain {
    use super::*;

    fn run(args: &[&str], stdin: Option<&str>) -> Result<std::process::Output, String> {
        let mut command = super::super::cli_runner::CliCommand::new("/usr/bin/security");
        command
            .args(args)
            .timeout(std::time::Duration::from_secs(10));
        if let Some(value) = stdin {
            command.stdin(value.as_bytes());
        }
        command
            .run()
            .map_err(|e| format!("security command failed: {e}"))
    }

    pub(super) fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        let output = run(
            &["find-generic-password", "-s", service, "-a", key, "-w"],
            None,
        )?;
        if output.status.success() {
            let value = String::from_utf8_lossy(&output.stdout)
                .trim_end_matches(['\r', '\n'])
                .to_string();
            Ok((!value.is_empty()).then_some(value))
        } else if String::from_utf8_lossy(&output.stderr).contains("could not be found") {
            Ok(None)
        } else {
            Err("Keychain lookup failed".to_string())
        }
    }

    pub(super) fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        let script = macos_keychain_store_script(service, key, value)?;
        let output = run(&["-i"], Some(&script))?;
        if output.status.success() {
            Ok(())
        } else {
            Err("Keychain store failed".to_string())
        }
    }

    pub(super) fn delete(service: &str, key: &str) -> Result<(), String> {
        let output = run(&["delete-generic-password", "-s", service, "-a", key], None)?;
        if output.status.success()
            || String::from_utf8_lossy(&output.stderr).contains("could not be found")
        {
            Ok(())
        } else {
            Err("Keychain delete failed".to_string())
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_credential {
    use super::*;
    use std::ffi::c_void;

    const CRED_TYPE_GENERIC: u32 = 1;
    const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
    const ERROR_NOT_FOUND: u32 = 1168;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[repr(C)]
    struct CredentialW {
        flags: u32,
        cred_type: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FileTime,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *mut CredentialW, flags: u32) -> i32;
        fn CredReadW(
            target_name: *const u16,
            cred_type: u32,
            flags: u32,
            credential: *mut *mut CredentialW,
        ) -> i32;
        fn CredDeleteW(target_name: *const u16, cred_type: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn is_not_found() -> bool {
        std::io::Error::last_os_error()
            .raw_os_error()
            .is_some_and(|code| code as u32 == ERROR_NOT_FOUND)
    }

    pub(super) fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        let target = wide(&windows_credential_target(service, key));
        let mut pointer: *mut CredentialW = std::ptr::null_mut();
        // SAFETY: `target` is NUL-terminated and `pointer` is a valid out pointer.
        let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut pointer) };
        if ok == 0 {
            return if is_not_found() {
                Ok(None)
            } else {
                Err("Credential Manager read failed".to_string())
            };
        }
        if pointer.is_null() {
            return Ok(None);
        }
        // SAFETY: on success `CredReadW` returns a valid credential owned by the API.
        let credential = unsafe { &*pointer };
        let decoded =
            if credential.credential_blob.is_null() || credential.credential_blob_size == 0 {
                Ok(Vec::new())
            } else {
                // SAFETY: the blob pointer is valid for `credential_blob_size` bytes.
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        credential.credential_blob,
                        credential.credential_blob_size as usize,
                    )
                };
                if bytes.len() % 2 != 0 {
                    Err("stored credential is not valid UTF-16".to_string())
                } else {
                    Ok(bytes
                        .chunks_exact(2)
                        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
                        .collect::<Vec<u16>>())
                }
            };
        // SAFETY: `pointer` came from `CredReadW` and is freed exactly once.
        unsafe { CredFree(pointer.cast()) };
        let mut blob = decoded?;
        let result = if blob.is_empty() {
            Ok(None)
        } else {
            match String::from_utf16(&blob) {
                Ok(value) if value.is_empty() => Ok(None),
                Ok(value) => Ok(Some(value)),
                Err(_) => Err("stored credential is not valid UTF-16".to_string()),
            }
        };
        for unit in blob.iter_mut() {
            // SAFETY: `unit` is a valid uniquely borrowed element.
            unsafe { std::ptr::write_volatile(unit, 0) };
        }
        result
    }

    pub(super) fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        let mut target = wide(&windows_credential_target(service, key));
        let mut user = wide(key);
        let mut blob = credential_blob_utf16(value)?;
        let mut credential = CredentialW {
            flags: 0,
            cred_type: CRED_TYPE_GENERIC,
            target_name: target.as_mut_ptr(),
            comment: std::ptr::null_mut(),
            last_written: FileTime { low: 0, high: 0 },
            credential_blob_size: (blob.len() * 2) as u32,
            credential_blob: blob.as_mut_ptr().cast(),
            persist: CRED_PERSIST_LOCAL_MACHINE,
            attribute_count: 0,
            attributes: std::ptr::null_mut(),
            target_alias: std::ptr::null_mut(),
            user_name: user.as_mut_ptr(),
        };
        // SAFETY: every pointer in `credential` is valid for the duration of the call.
        let ok = unsafe { CredWriteW(&mut credential, 0) };
        for unit in blob.iter_mut() {
            // SAFETY: `unit` is a valid uniquely borrowed element.
            unsafe { std::ptr::write_volatile(unit, 0) };
        }
        if ok != 0 {
            Ok(())
        } else {
            Err("Credential Manager store failed".to_string())
        }
    }

    pub(super) fn delete(service: &str, key: &str) -> Result<(), String> {
        let target = wide(&windows_credential_target(service, key));
        // SAFETY: `target` is NUL-terminated.
        let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok != 0 || is_not_found() {
            Ok(())
        } else {
            Err("Credential Manager delete failed".to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_service_names() {
        assert!(validate_service_name("ameui").is_ok());
        assert!(validate_service_name("").is_err());
        assert!(validate_service_name("bad service").is_err());
        assert!(validate_service_name("bad\nservice").is_err());
        let store = NativeSecureStore::new("ameui");
        assert_eq!(store.service(), "ameui");
        assert!(store.get("bad key").is_err());
        assert!(store.set("key", "").is_err());
    }

    #[test]
    fn builds_platform_credential_commands() {
        assert_eq!(windows_credential_target("ameui", "token"), "ameui/token");
        assert_eq!(
            linux_secret_tool_lookup_args("ameui", "token"),
            ["lookup", "service", "ameui", "account", "token"]
        );
        let store = linux_secret_tool_store_args("ameui", "token");
        assert_eq!(store[0], "store");
        assert!(store[1].starts_with("--label="));
        assert!(!store.iter().any(|a| a.contains("secret-value")));
        assert_eq!(linux_secret_tool_clear_args("ameui", "token")[0], "clear");
    }

    #[test]
    fn macos_keychain_script_quotes_interpolated_fields_and_rejects_newlines() {
        let script = macos_keychain_store_script("svc\"\\", "k'", "v\"\\ ok").unwrap();
        assert!(script.contains(r#"-s "svc\"\\""#));
        assert!(script.contains(r#"-a "k'""#));
        assert!(script.contains(r#"-w "v\"\\ ok""#));
        assert_eq!(script.matches('\n').count(), 1);
        assert!(macos_keychain_store_script("svc", "key", "line1\nline2").is_err());
        assert!(macos_keychain_store_script("svc", "key", "tab\tvalue").is_err());
    }

    #[test]
    fn windows_credential_blob_bounds_and_unicode_roundtrip() {
        let units = credential_blob_utf16("a'\"$;\\").unwrap();
        assert_eq!(String::from_utf16(&units).unwrap(), "a'\"$;\\");
        assert!(credential_blob_utf16(&"x".repeat(1281)).is_err());
        assert!(credential_blob_utf16(&"x".repeat(1280)).is_ok());
    }
}
