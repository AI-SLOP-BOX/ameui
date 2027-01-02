// Tests moved out of preferences.rs so the production file stays
// below the inline-test unwrap/clippy targets tracked by #3157.
use super::*;

#[test]
fn validates_keys() {
    assert!(validate_preferences_key("theme").is_ok());
    assert!(validate_preferences_key("").is_err());
    assert!(validate_preferences_key("   ").is_err());
    assert!(validate_preferences_key("bad\nkey").is_err());
    assert!(validate_preferences_key(&"k".repeat(MAX_PREFERENCES_KEY_LEN + 1)).is_err());
}

#[test]
fn memory_backend_roundtrip_and_types() {
    let backend = MemoryPreferencesBackend::new();
    assert_eq!(backend.get("missing").unwrap(), None);
    backend.set("dark", PreferencesValue::Bool(true)).unwrap();
    backend.set("count", PreferencesValue::I64(-4)).unwrap();
    backend.set("scale", PreferencesValue::F64(1.25)).unwrap();
    backend
        .set("name", PreferencesValue::String("ame".into()))
        .unwrap();
    backend
        .set(
            "tags",
            PreferencesValue::StringList(vec!["a".into(), "b".into()]),
        )
        .unwrap();
    assert_eq!(
        backend
            .get("dark")
            .unwrap()
            .as_ref()
            .and_then(PreferencesValue::as_bool),
        Some(true)
    );
    assert_eq!(
        backend
            .get("tags")
            .unwrap()
            .as_ref()
            .and_then(PreferencesValue::as_string_list)
            .map(<[String]>::len),
        Some(2)
    );
    assert_eq!(
        backend.keys().unwrap(),
        vec!["count", "dark", "name", "scale", "tags"]
    );
    assert!(backend.remove("dark").unwrap());
    assert!(!backend.remove("dark").unwrap());
    backend.clear().unwrap();
    assert!(backend.keys().unwrap().is_empty());
}

#[test]
fn noop_backend_is_read_empty_write_unsupported() {
    let backend = NoopPreferencesBackend;
    assert_eq!(backend.get("k").unwrap(), None);
    assert_eq!(
        backend.set("k", PreferencesValue::Bool(true)),
        Err(PreferencesError::Unsupported)
    );
    assert_eq!(backend.remove("k"), Ok(false));
    assert_eq!(
        backend.set("bad\nkey", PreferencesValue::Bool(true)),
        Err(PreferencesError::InvalidKey(
            "key must not contain control characters".to_string()
        ))
    );
}

#[test]
fn file_backend_persists_all_types_across_instances() {
    let dir = std::env::temp_dir().join(format!(
        "ameui-preferences-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = dir.join("prefs.json");
    let backend = FilePreferencesBackend::new(&path);
    assert_eq!(backend.get("nope").unwrap(), None);
    backend.set("flag", PreferencesValue::Bool(false)).unwrap();
    backend.set("i", PreferencesValue::I64(42)).unwrap();
    backend.set("f", PreferencesValue::F64(0.5)).unwrap();
    backend
        .set("s", PreferencesValue::String("hello".into()))
        .unwrap();
    backend
        .set(
            "l",
            PreferencesValue::StringList(vec!["x".into(), "y".into()]),
        )
        .unwrap();

    let reopened = FilePreferencesBackend::new(&path);
    assert_eq!(
        reopened.get("flag").unwrap(),
        Some(PreferencesValue::Bool(false))
    );
    assert_eq!(reopened.get("i").unwrap(), Some(PreferencesValue::I64(42)));
    assert_eq!(reopened.get("f").unwrap(), Some(PreferencesValue::F64(0.5)));
    assert_eq!(
        reopened.get("s").unwrap(),
        Some(PreferencesValue::String("hello".into()))
    );
    assert_eq!(
        reopened.get("l").unwrap(),
        Some(PreferencesValue::StringList(vec!["x".into(), "y".into()]))
    );
    assert!(reopened.remove("i").unwrap());
    assert_eq!(reopened.get("i").unwrap(), None);
    let listing = std::fs::read_dir(&dir).unwrap().count();
    assert_eq!(listing, 1, "atomic write must not leave temp files behind");
    reopened.clear().unwrap();
    assert!(reopened.keys().unwrap().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn file_backend_rejects_corrupt_json() {
    let dir =
        std::env::temp_dir().join(format!("ameui-preferences-corrupt-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("prefs.json");
    std::fs::write(&path, "{ not json").unwrap();
    let backend = FilePreferencesBackend::new(&path);
    assert!(matches!(
        backend.get("k"),
        Err(PreferencesError::Corrupt(_))
    ));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn file_backend_rejects_non_finite_float_without_corrupting_store() {
    let dir = std::env::temp_dir().join(format!(
        "ameui-preferences-nonfinite-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = dir.join("prefs.json");
    let backend = FilePreferencesBackend::new(&path);
    backend
        .set("theme", PreferencesValue::String("dark".into()))
        .unwrap();

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f32::NAN as f64] {
        assert!(matches!(
            backend.set("scale", PreferencesValue::F64(bad)),
            Err(PreferencesError::InvalidValue(_))
        ));
    }
    // The rejected write left the store intact and readable.
    backend.set("scale", PreferencesValue::F64(1.25)).unwrap();
    let reopened = FilePreferencesBackend::new(&path);
    assert_eq!(
        reopened.get("theme").unwrap(),
        Some(PreferencesValue::String("dark".into()))
    );
    assert_eq!(
        reopened.get("scale").unwrap(),
        Some(PreferencesValue::F64(1.25))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn file_backend_rejects_oversized_file_and_symlink() {
    let dir = std::env::temp_dir().join(format!(
        "ameui-preferences-bounds-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("prefs.json");
    std::fs::write(&path, vec![b' '; MAX_PREFERENCES_FILE_BYTES as usize + 1]).unwrap();
    let backend = FilePreferencesBackend::new(&path);
    assert!(matches!(
        backend.get("k"),
        Err(PreferencesError::Corrupt(_))
    ));

    #[cfg(unix)]
    {
        let real = dir.join("real.json");
        std::fs::write(&real, r#"{"k":{"t":"b","v":true}}"#).unwrap();
        let link = dir.join("link.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let symlinked = FilePreferencesBackend::new(&link);
        assert!(symlinked.get("k").is_err());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn memory_get_reports_poisoned_lock_as_io_error() {
    let backend = MemoryPreferencesBackend::new();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = backend.values.lock().unwrap();
        panic!("poison preferences lock");
    }));
    assert!(matches!(backend.get("theme"), Err(PreferencesError::Io(_))));
}
