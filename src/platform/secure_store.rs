//! Platform-backed secure credential storage contract (Keychain / Keystore / Credential Manager) (#859).

pub trait SecureStore {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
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

/// Validates that a secure store key is non-empty after trimming whitespace.
pub fn validate_secure_store_key(key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("secure store key must not be empty".to_string());
    }
    Ok(())
}

pub fn secure_store_get_with(key: &str, store: &dyn SecureStore) -> Result<Option<String>, String> {
    validate_secure_store_key(key)?;
    store.get(key)
}

pub fn secure_store_set_with(
    key: &str,
    value: &str,
    store: &dyn SecureStore,
) -> Result<(), String> {
    validate_secure_store_key(key)?;
    store.set(key, value)
}

pub fn secure_store_delete_with(key: &str, store: &dyn SecureStore) -> Result<(), String> {
    validate_secure_store_key(key)?;
    store.delete(key)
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
}
