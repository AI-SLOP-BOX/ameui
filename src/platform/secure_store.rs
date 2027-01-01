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

/// Default Keychain service identifier for [`KeychainSecureStore`].
pub const DEFAULT_KEYCHAIN_SERVICE: &str = "ameui.secure-store";

fn validate_keychain_service(service: &str) -> Result<(), String> {
    if service.is_empty() || service.len() > MAX_SECURE_STORE_KEY_BYTES {
        return Err("secure store service identifier is invalid".to_string());
    }
    if service.chars().any(char::is_control) {
        return Err("secure store service identifier is invalid".to_string());
    }
    Ok(())
}

/// Native secure credential store.
///
/// On iOS this stores generic password items in the Keychain scoped by
/// `service` (`kSecAttrService`) and the validated key (`kSecAttrAccount`),
/// using `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`. Other targets
/// report that the store is not connected.
#[derive(Clone, Copy, Debug)]
pub struct KeychainSecureStore {
    service: &'static str,
}

impl Default for KeychainSecureStore {
    fn default() -> Self {
        Self::new(DEFAULT_KEYCHAIN_SERVICE)
    }
}

impl KeychainSecureStore {
    /// Creates a Keychain store scoped to `service`.
    #[must_use]
    pub const fn new(service: &'static str) -> Self {
        Self { service }
    }

    /// Returns the Keychain service identifier used by this store.
    #[must_use]
    pub const fn service(&self) -> &'static str {
        self.service
    }
}

impl SecureStore for KeychainSecureStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        validate_secure_store_key(key)?;
        validate_keychain_service(self.service)?;
        #[cfg(target_os = "ios")]
        {
            ios_keychain::get(self.service, key)
        }
        #[cfg(not(target_os = "ios"))]
        {
            Err("secure_store is not connected on this platform".to_string())
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        validate_secure_store_key(key)?;
        validate_secure_store_value(value)?;
        validate_keychain_service(self.service)?;
        #[cfg(target_os = "ios")]
        {
            ios_keychain::set(self.service, key, value)
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = value;
            Err("secure_store is not connected on this platform".to_string())
        }
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        validate_secure_store_key(key)?;
        validate_keychain_service(self.service)?;
        #[cfg(target_os = "ios")]
        {
            ios_keychain::delete(self.service, key)
        }
        #[cfg(not(target_os = "ios"))]
        {
            Err("secure_store is not connected on this platform".to_string())
        }
    }
}

#[cfg(target_os = "ios")]
static KEYCHAIN_STORE: KeychainSecureStore = KeychainSecureStore::new(DEFAULT_KEYCHAIN_SERVICE);

/// Returns the default secure store backend for the current target.
#[must_use]
pub fn default_secure_store_backend() -> &'static (dyn SecureStore + Sync) {
    #[cfg(target_os = "ios")]
    {
        &KEYCHAIN_STORE
    }
    #[cfg(not(target_os = "ios"))]
    {
        &NoopSecureStore
    }
}

#[cfg(target_os = "ios")]
mod ios_keychain {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::data::CFData;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;
    use core_foundation_sys::base::{CFRelease, CFTypeRef};
    use core_foundation_sys::data::CFDataRef;
    use core_foundation_sys::dictionary::CFDictionaryRef;
    use core_foundation_sys::string::CFStringRef;

    const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
    const ERR_SEC_DUPLICATE_ITEM: i32 = -25299;

    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecClass: CFStringRef;
        static kSecClassGenericPassword: CFStringRef;
        static kSecAttrService: CFStringRef;
        static kSecAttrAccount: CFStringRef;
        static kSecAttrAccessible: CFStringRef;
        static kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly: CFStringRef;
        static kSecValueData: CFStringRef;
        static kSecReturnData: CFStringRef;
        static kSecMatchLimit: CFStringRef;
        static kSecMatchLimitOne: CFStringRef;
        fn SecItemCopyMatching(query: CFTypeRef, result: *mut CFTypeRef) -> i32;
        fn SecItemAdd(attributes: CFTypeRef, result: *mut CFTypeRef) -> i32;
        fn SecItemUpdate(query: CFTypeRef, attributes: CFDictionaryRef) -> i32;
        fn SecItemDelete(query: CFTypeRef) -> i32;
    }

    fn wipe(bytes: &mut [u8]) {
        for byte in bytes.iter_mut() {
            // SAFETY: `byte` is a valid, uniquely borrowed byte.
            unsafe {
                std::ptr::write_volatile(byte, 0);
            }
        }
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }

    fn security_string(reference: CFStringRef) -> CFString {
        // SAFETY: Security framework constants are static, immortal CFStrings.
        unsafe { CFString::wrap_under_get_rule(reference) }
    }

    fn key_type() -> CFType {
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        security_string(unsafe { kSecClass }).into_CFType()
    }

    fn base_pairs(service: &str, key: &str) -> Vec<(CFType, CFType)> {
        vec![
            (
                key_type(),
                // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
                security_string(unsafe { kSecClassGenericPassword }).into_CFType(),
            ),
            (
                security_string(unsafe { kSecAttrService }).into_CFType(),
                CFString::new(service).into_CFType(),
            ),
            (
                // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
                security_string(unsafe { kSecAttrAccount }).into_CFType(),
                CFString::new(key).into_CFType(),
            ),
        ]
    }

    fn value_pairs(value: &str) -> Vec<(CFType, CFType)> {
        let mut scratch = value.as_bytes().to_vec();
        let data = CFData::from_buffer(&scratch);
        wipe(&mut scratch);
        vec![
            (
                // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
                security_string(unsafe { kSecValueData }).into_CFType(),
                data.into_CFType(),
            ),
            (
                // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
                security_string(unsafe { kSecAttrAccessible }).into_CFType(),
                security_string(unsafe { kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly })
                    .into_CFType(),
            ),
        ]
    }

    pub(super) fn get(service: &str, key: &str) -> Result<Option<String>, String> {
        let mut pairs = base_pairs(service, key);
        pairs.push((
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            security_string(unsafe { kSecReturnData }).into_CFType(),
            CFBoolean::true_value().into_CFType(),
        ));
        pairs.push((
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            security_string(unsafe { kSecMatchLimit }).into_CFType(),
            security_string(unsafe { kSecMatchLimitOne }).into_CFType(),
        ));
        let query = CFDictionary::from_CFType_pairs(&pairs);
        let mut result: CFTypeRef = std::ptr::null();
        // SAFETY: `query` is a valid CFDictionary and `result` is a valid out pointer.
        let status = unsafe { SecItemCopyMatching(query.as_CFTypeRef(), &mut result) };
        if status == ERR_SEC_ITEM_NOT_FOUND {
            return Ok(None);
        }
        if status != 0 {
            if !result.is_null() {
                // SAFETY: non-null result was retained by the Security framework.
                unsafe { CFRelease(result) };
            }
            return Err("keychain read failed".to_string());
        }
        if result.is_null() {
            return Ok(None);
        }
        // SAFETY: on success `result` is a +1 CFData reference owned by us.
        let data = unsafe { CFData::wrap_under_create_rule(result as CFDataRef) };
        let mut scratch = data.bytes().to_vec();
        let value = std::str::from_utf8(&scratch)
            .map(str::to_owned)
            .map_err(|_| "stored secure value is not valid UTF-8".to_string());
        wipe(&mut scratch);
        value.map(Some)
    }

    pub(super) fn set(service: &str, key: &str, value: &str) -> Result<(), String> {
        let mut pairs = base_pairs(service, key);
        pairs.extend(value_pairs(value));
        let query = CFDictionary::from_CFType_pairs(&base_pairs(service, key));
        let attributes = CFDictionary::from_CFType_pairs(&value_pairs(value));
        // SAFETY: both dictionaries are valid CFDictionary values.
        let status = unsafe {
            SecItemUpdate(
                query.as_CFTypeRef(),
                attributes.as_CFTypeRef() as CFDictionaryRef,
            )
        };
        match status {
            0 => Ok(()),
            ERR_SEC_ITEM_NOT_FOUND => {
                let add = CFDictionary::from_CFType_pairs(&pairs);
                // SAFETY: `add` is a valid item attribute dictionary.
                let status = unsafe { SecItemAdd(add.as_CFTypeRef(), std::ptr::null_mut()) };
                if status == 0 {
                    Ok(())
                } else {
                    Err("keychain set failed".to_string())
                }
            }
            ERR_SEC_DUPLICATE_ITEM => {
                // A concurrent writer added the item between update and add.
                // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
                let status = unsafe {
                    SecItemUpdate(
                        query.as_CFTypeRef(),
                        attributes.as_CFTypeRef() as CFDictionaryRef,
                    )
                };
                if status == 0 {
                    Ok(())
                } else {
                    Err("keychain set failed".to_string())
                }
            }
            _ => Err("keychain set failed".to_string()),
        }
    }

    pub(super) fn delete(service: &str, key: &str) -> Result<(), String> {
        let query = CFDictionary::from_CFType_pairs(&base_pairs(service, key));
        // SAFETY: `query` is a valid CFDictionary value.
        let status = unsafe { SecItemDelete(query.as_CFTypeRef()) };
        match status {
            0 | ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            _ => Err("keychain delete failed".to_string()),
        }
    }
}

/// Android Keystore-backed [`SecureStore`] (`AES/GCM/NoPadding` master key in
/// `AndroidKeyStore`, ciphertext stored in private `SharedPreferences`).
///
/// The Rust side validates key/value bounds and never logs or embeds secret
/// material in errors. The Kotlin bridge lives in
/// `kotlin/android/AmeKeystoreStore.kt` and is addressed through the
/// `ui.ame.AmeKeystoreStore` static helpers.
#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidKeystoreSecureStore;

impl SecureStore for AndroidKeystoreSecureStore {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        validate_secure_store_key(key)?;
        let value = keystore_call("get", Some(key), None)?;
        if let Some(error) = value.strip_prefix(ANDROID_KEYSTORE_ERROR_PREFIX) {
            return Err(error.to_string());
        }
        if value.is_empty() {
            return Ok(None);
        }
        validate_secure_store_value(&value)?;
        Ok(Some(value))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        validate_secure_store_key(key)?;
        validate_secure_store_value(value)?;
        let error = keystore_call("set", Some(key), Some(value))?;
        if error.is_empty() {
            Ok(())
        } else {
            Err(error)
        }
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        validate_secure_store_key(key)?;
        let error = keystore_call("delete", Some(key), None)?;
        if error.is_empty() {
            Ok(())
        } else {
            Err(error)
        }
    }
}

/// Reference Kotlin class path for the Android Keystore bridge.
pub const ANDROID_KEYSTORE_BRIDGE_CLASS: &str = "ui/ame/AmeKeystoreStore";

/// Prefix the Kotlin `get` bridge uses to report storage/decryption failures
/// instead of returning a value or an absent-key empty string.
pub const ANDROID_KEYSTORE_ERROR_PREFIX: &str = "error:";

#[cfg(target_os = "android")]
fn keystore_call(method: &str, key: Option<&str>, value: Option<&str>) -> Result<String, String> {
    use jni::objects::{JString, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};

    let app = crate::platform::android::android_app()
        .ok_or_else(|| "secure_store bridge is not connected".to_string())?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    if vm_ptr.is_null() {
        return Err("secure_store bridge is not connected".to_string());
    }
    // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    let key = key.map(str::to_owned);
    let value = value.map(str::to_owned);
    enum StoreError {
        Jni(jni::errors::Error),
        Message(String),
    }
    impl From<jni::errors::Error> for StoreError {
        fn from(error: jni::errors::Error) -> Self {
            Self::Jni(error)
        }
    }
    let result = vm.attach_current_thread(|env: &mut Env<'_>| -> Result<String, StoreError> {
            let outcome = (|| -> Result<String, jni::errors::Error> {
                let class = env.find_class(jni_str!("ui/ame/AmeKeystoreStore"))?;
                let key_string = env.new_string(key.as_deref().unwrap_or(""))?;
                let value_string = env.new_string(value.as_deref().unwrap_or(""))?;
                let returned = match method {
                    "delete" => env
                        .call_static_method(
                            &class,
                            jni_str!("delete"),
                            jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                            &[JValue::Object(&key_string)],
                        )?
                        .l()?,
                    "get" => env
                        .call_static_method(
                            &class,
                            jni_str!("get"),
                            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
                            &[JValue::Object(&key_string), JValue::Object(&value_string)],
                        )?
                        .l()?,
                    "set" => env
                        .call_static_method(
                            &class,
                            jni_str!("set"),
                            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
                            &[JValue::Object(&key_string), JValue::Object(&value_string)],
                        )?
                        .l()?,
                    _ => return Ok(String::new()),
                };
                if returned.is_null() {
                    return Ok(String::new());
                }
                let java_string = JString::cast_local(env, returned)?;
                let text = java_string.try_to_string(env)?;
                Ok(text)
            })();
            match outcome {
                Ok(value) => Ok(value),
                Err(error) => {
                    let exception = crate::platform::clear_and_describe_exception(env);
                    Err(StoreError::Message(match exception {
                        Some(description) => format!("{error}: {description}"),
                        None => error.to_string(),
                    }))
                }
            }
        });
    match result {
        Ok(value) => Ok(value),
        Err(StoreError::Jni(error)) => {
            Err(format!("secure_store bridge call failed: {error}"))
        }
        Err(StoreError::Message(error)) => {
            Err(format!("secure_store bridge call failed: {error}"))
        }
    }
}

#[cfg(not(target_os = "android"))]
fn keystore_call(
    _method: &str,
    _key: Option<&str>,
    _value: Option<&str>,
) -> Result<String, String> {
    Err("secure_store is not connected on this platform".to_string())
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

    #[test]
    fn keychain_store_validates_inputs_before_touching_the_backend() {
        let store = KeychainSecureStore::default();
        assert_eq!(store.service(), DEFAULT_KEYCHAIN_SERVICE);
        assert!(store.get(" bad").is_err());
        assert!(store.set("token", "").is_err());
        assert!(store.set("token", "bad\0value").is_err());
        assert!(store.delete("").is_err());
        assert!(KeychainSecureStore::new("").get("token").is_err());
        assert!(
            KeychainSecureStore::new("bad\nservice")
                .set("token", "v")
                .is_err()
        );
    }

    #[cfg(not(target_os = "ios"))]
    #[test]
    fn keychain_store_reports_unsupported_platform_without_leaking_values() {
        let store = KeychainSecureStore::default();
        let err = secure_store_set_with("token", "top-secret", &store).unwrap_err();
        assert!(!err.contains("top-secret"));
        assert!(secure_store_get_with("token", &store).is_err());
        assert!(secure_store_delete_with("token", &store).is_err());
        assert!(default_secure_store_backend().get("token").is_err());
    }
}

#[cfg(test)]
mod android_keystore_tests {
    use super::*;

    #[test]
    fn android_store_validates_before_bridge_and_hides_errors() {
        let store = AndroidKeystoreSecureStore;
        assert!(store.get(" ").is_err());
        assert!(store.set("key", "").is_err());
        assert!(store.delete("").is_err());
        if !cfg!(target_os = "android") {
            let err = store.get("token").unwrap_err();
            assert_eq!(err, "secure_store is not connected on this platform");
        }
        assert_eq!(ANDROID_KEYSTORE_BRIDGE_CLASS, "ui/ame/AmeKeystoreStore");
        assert_eq!(ANDROID_KEYSTORE_ERROR_PREFIX, "error:");
    }

    #[test]
    fn android_bridge_error_prefix_is_not_treated_as_a_secret() {
        let encoded = format!("{ANDROID_KEYSTORE_ERROR_PREFIX}secure_store read failed");
        let error = encoded
            .strip_prefix(ANDROID_KEYSTORE_ERROR_PREFIX)
            .expect("prefixed error");
        assert_eq!(error, "secure_store read failed");
    }
}
