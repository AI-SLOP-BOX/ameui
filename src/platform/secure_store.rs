//! Platform-backed secure credential storage contract (Keychain / Keystore / Credential Manager) (#859).
//!
//! # CLI and logging contract
//!
//! Secret values must never be placed in process arguments, logs, telemetry,
//! or error messages. CLI frontends should read secrets from an interactive
//! prompt, stdin, or an environment lookup performed inside the process, and
//! must avoid echoing them. Backends should not retain or log temporary copies
//! of secret material beyond the call and should zeroize any scratch buffers.
//!
//! Use [`SecretString`] (which zeroizes on drop and redacts its `Debug` and
//! `Display` output) for owned secret reads, and prefer the validation wrappers
//! below so keys and values are checked before reaching a platform backend.
//! Errors returned by these wrappers are sanitized and never include values.

use std::fmt;

/// Maximum accepted secure store key length, in bytes.
pub const MAX_SECURE_STORE_KEY_BYTES: usize = 128;

/// Maximum accepted secure store value length, in bytes.
pub const MAX_SECURE_STORE_VALUE_BYTES: usize = 8 * 1024;

const MAX_ERROR_CHARS: usize = 256;

/// An owned secret string that zeroizes its buffer on drop and redacts
/// formatting output.
pub struct SecretString {
    inner: String,
}

impl SecretString {
    /// Wraps an owned secret value.
    #[must_use]
    pub fn new(value: String) -> Self {
        Self { inner: value }
    }

    /// Exposes the secret to the caller for the duration of the borrow.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.inner
    }

    fn zeroize(&mut self) {
        // SAFETY: the buffer is uniquely owned by `self`; volatile writes keep
        // the compiler from eliding the cleanup, and NUL bytes keep it UTF-8.
        let bytes = unsafe { self.inner.as_mut_vec() };
        for byte in bytes.iter_mut() {
            unsafe {
                std::ptr::write_volatile(byte, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }

    #[cfg(test)]
    fn raw_bytes(&self) -> &[u8] {
        self.inner.as_bytes()
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl AsRef<str> for SecretString {
    fn as_ref(&self) -> &str {
        self.expose_secret()
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString(<redacted>)")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        self.zeroize();
    }
}

/// Platform secure credential storage backend.
///
/// Implementations must validate through the wrappers in this module, must not
/// log secret values or raw backend errors, and must return sanitized errors.
pub trait SecureStore {
    /// Reads the secret stored under `key`, or `None` when absent.
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    /// Stores `value` under `key`, replacing any previous value.
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    /// Deletes the secret stored under `key`.
    fn delete(&self, key: &str) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSecureStore;

impl SecureStore for NoopSecureStore {
    fn get(&self, _key: &str) -> Result<Option<String>, String> {
        Err("secure_store is not connected on this platform".to_string())
    }
    fn set(&self, _key: &str, _value: &str) -> Result<(), String> {
        Err("secure_store is not connected on this platform".to_string())
    }
    fn delete(&self, _key: &str) -> Result<(), String> {
        Err("secure_store is not connected on this platform".to_string())
    }
}

/// Validates that a secure store key is a non-empty identifier without
/// surrounding whitespace, embedded whitespace, or control characters.
pub fn validate_secure_store_key(key: &str) -> Result<(), String> {
    if key.is_empty() {
        return Err("secure store key must not be empty".to_string());
    }
    if key.len() > MAX_SECURE_STORE_KEY_BYTES {
        return Err(format!(
            "secure store key must be at most {MAX_SECURE_STORE_KEY_BYTES} bytes"
        ));
    }
    if key.trim() != key {
        return Err("secure store key must not have surrounding whitespace".to_string());
    }
    if key
        .chars()
        .any(|c| c == '\0' || c.is_control() || c.is_whitespace())
    {
        return Err(
            "secure store key must not contain whitespace or control characters".to_string(),
        );
    }
    Ok(())
}

/// Validates that a secure store value is non-empty, bounded, and NUL-free.
pub fn validate_secure_store_value(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err("secure store value must not be empty".to_string());
    }
    if value.len() > MAX_SECURE_STORE_VALUE_BYTES {
        return Err(format!(
            "secure store value must be at most {MAX_SECURE_STORE_VALUE_BYTES} bytes"
        ));
    }
    if value.contains('\0') {
        return Err("secure store value must not contain NUL characters".to_string());
    }
    Ok(())
}

fn sanitize_store_error(message: &str, secret: Option<&str>) -> String {
    let scrubbed = match secret.filter(|value| !value.is_empty()) {
        Some(value) => message.replace(value, "<redacted>"),
        None => message.to_string(),
    };
    let mut out = String::new();
    for ch in scrubbed.chars() {
        if out.chars().count() >= MAX_ERROR_CHARS {
            break;
        }
        out.push(if ch.is_control() { ' ' } else { ch });
    }
    out.trim().to_string()
}

pub fn secure_store_get_with(key: &str, store: &dyn SecureStore) -> Result<Option<String>, String> {
    validate_secure_store_key(key)?;
    store
        .get(key)
        .map_err(|error| sanitize_store_error(&error, None))
}

/// Reads a secret as a zeroizing [`SecretString`].
pub fn secure_store_get_secret_with(
    key: &str,
    store: &dyn SecureStore,
) -> Result<Option<SecretString>, String> {
    validate_secure_store_key(key)?;
    store
        .get(key)
        .map(|value| value.map(SecretString::new))
        .map_err(|error| sanitize_store_error(&error, None))
}

pub fn secure_store_set_with(
    key: &str,
    value: &str,
    store: &dyn SecureStore,
) -> Result<(), String> {
    validate_secure_store_key(key)?;
    validate_secure_store_value(value)?;
    store
        .set(key, value)
        .map_err(|error| sanitize_store_error(&error, Some(value)))
}

/// Stores a [`SecretString`] under the validated key.
pub fn secure_store_set_secret_with(
    key: &str,
    value: &SecretString,
    store: &dyn SecureStore,
) -> Result<(), String> {
    secure_store_set_with(key, value.expose_secret(), store)
}

pub fn secure_store_delete_with(key: &str, store: &dyn SecureStore) -> Result<(), String> {
    validate_secure_store_key(key)?;
    store
        .delete(key)
        .map_err(|error| sanitize_store_error(&error, None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    struct MemStore(RefCell<HashMap<String, String>>);
    impl SecureStore for MemStore {
        fn get(&self, key: &str) -> Result<Option<String>, String> {
            Ok(self.0.borrow().get(key).cloned())
        }
        fn set(&self, key: &str, value: &str) -> Result<(), String> {
            self.0.borrow_mut().insert(key.into(), value.into());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), String> {
            self.0.borrow_mut().remove(key);
            Ok(())
        }
    }

    struct FailingStore;
    impl SecureStore for FailingStore {
        fn get(&self, _key: &str) -> Result<Option<String>, String> {
            Err("backend failure\n".to_string())
        }
        fn set(&self, _key: &str, value: &str) -> Result<(), String> {
            Err(format!("failed to store {value}\nsecret={value}"))
        }
        fn delete(&self, _key: &str) -> Result<(), String> {
            Err("delete failed".to_string())
        }
    }

    #[test]
    fn validates_key_and_roundtrips_secret() {
        let s = MemStore(RefCell::new(HashMap::new()));
        assert!(secure_store_get_with(" ", &s).is_err());
        assert!(secure_store_set_with(" ", "v", &s).is_err());
        assert!(secure_store_delete_with("", &s).is_err());
        secure_store_set_with("token", "abc", &s).unwrap();
        assert_eq!(
            secure_store_get_with("token", &s).unwrap().as_deref(),
            Some("abc")
        );
        secure_store_delete_with("token", &s).unwrap();
        assert_eq!(secure_store_get_with("token", &s).unwrap(), None);
    }

    #[test]
    fn rejects_malformed_and_oversized_keys_and_values() {
        let s = MemStore(RefCell::new(HashMap::new()));
        assert!(validate_secure_store_key(" token").is_err());
        assert!(validate_secure_store_key("to ken").is_err());
        assert!(validate_secure_store_key("tok\0en").is_err());
        assert!(validate_secure_store_key("tok\nen").is_err());
        assert!(validate_secure_store_key(&"k".repeat(MAX_SECURE_STORE_KEY_BYTES + 1)).is_err());
        assert!(validate_secure_store_value("").is_err());
        assert!(validate_secure_store_value("bad\0value").is_err());
        assert!(
            validate_secure_store_value(&"v".repeat(MAX_SECURE_STORE_VALUE_BYTES + 1)).is_err()
        );

        assert!(secure_store_set_with("token", "", &s).is_err());
        assert!(secure_store_set_with("token", "bad\0value", &s).is_err());
        assert!(s.0.borrow().is_empty());
    }

    #[test]
    fn secret_wrapper_redacts_output_and_zeroizes_bytes() {
        let secret = SecretString::new("top-secret".to_string());
        assert_eq!(secret.expose_secret(), "top-secret");
        assert_eq!(format!("{secret:?}"), "SecretString(<redacted>)");
        assert_eq!(format!("{secret}"), "<redacted>");
        assert!(!format!("{secret:?}").contains("top-secret"));
        assert!(!format!("{secret}").contains("top-secret"));
        assert_eq!(secret.as_ref(), "top-secret");

        let mut secret = SecretString::new("wipe-me".to_string());
        secret.zeroize();
        assert!(secret.raw_bytes().iter().all(|&byte| byte == 0));
    }

    #[test]
    fn secret_reads_and_backend_errors_redact_material() {
        let s = MemStore(RefCell::new(HashMap::new()));
        secure_store_set_with("token", "top-secret", &s).unwrap();
        let secret = secure_store_get_secret_with("token", &s).unwrap().unwrap();
        assert_eq!(secret.expose_secret(), "top-secret");
        assert!(!format!("{secret:?}").contains("top-secret"));

        let err = secure_store_set_with("token", "top-secret", &FailingStore).unwrap_err();
        assert!(!err.contains("top-secret"));
        assert!(!err.contains('\n'));
        let err = secure_store_get_with("token", &FailingStore).unwrap_err();
        assert!(!err.contains('\n'));
    }
}
