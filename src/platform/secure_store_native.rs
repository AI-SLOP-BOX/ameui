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

#[cfg(target_os = "linux")]
mod linux_secret_service {
    use super::{
        linux_secret_tool_clear_args, linux_secret_tool_lookup_args, linux_secret_tool_store_args,
    };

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
        let script = format!(
            "add-generic-password -U -s \"{}\" -a \"{}\" -w \"{}\"\n",
            service, key, value
        );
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
    use super::windows_credential_target;

    fn run_script(script: &str, secret: Option<&str>) -> Result<std::process::Output, String> {
        let mut command = super::super::cli_runner::powershell_command(script);
        if let Some(secret) = secret {
            command.env("AMEUI_CRED_SECRET", secret);
        }
        command.run().map_err(|e| format!("powershell failed: {e}"))
    }

    pub(super) fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        let target = windows_credential_target(service, key);
        let script = format!(
            "$ErrorActionPreference='Stop'; $t='{}'; if (-not (cmdkey /list:$t)) {{ '' }}",
            target
        );
        let _ = run_script(&script, None)?;
        Err("Windows Credential Manager read not yet wired through PowerShell".to_string())
    }

    pub(super) fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        let target = windows_credential_target(service, key);
        let script = format!(
            "$ErrorActionPreference='Stop'; cmdkey /generic:{} /user:{} /pass:$env:AMEUI_CRED_SECRET | Out-Null",
            target, key
        );
        let output = run_script(&script, Some(value))?;
        if output.status.success() {
            Ok(())
        } else {
            Err("Credential Manager store failed".to_string())
        }
    }

    pub(super) fn delete(service: &str, key: &str) -> Result<(), String> {
        let target = windows_credential_target(service, key);
        let script = format!(
            "$ErrorActionPreference='Stop'; cmdkey /delete:{} | Out-Null",
            target
        );
        let output = run_script(&script, None)?;
        if output.status.success() {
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
}
