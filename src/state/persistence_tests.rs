// Tests moved out of persistence.rs so the production file stays
// below the inline-test unwrap/clippy targets tracked by #3157.
use super::{
    MAX_PERSISTED_STATE_BYTES, Ordering, PersistentStateContext, StateContext, TEMP_FILE_ID, fs,
};
use std::path::PathBuf;

fn temp_directory() -> PathBuf {
    std::env::temp_dir().join(format!(
        "ame-persistent-state-{}-{}",
        std::process::id(),
        TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn persisted_state_loads_defaults_and_reopens_saved_values() {
    let directory = temp_directory();
    let context = PersistentStateContext::at_directory(StateContext::default(), directory.clone());
    let state = context
        .persisted_state("workspace", vec!["home".to_owned()])
        .unwrap();
    assert_eq!(state.get(), ["home"]);
    assert!(state.update(|routes| routes.push("editor".into())).unwrap());
    drop(state);

    let reopened = PersistentStateContext::at_directory(StateContext::default(), directory.clone())
        .persisted_state("workspace", Vec::<String>::new())
        .unwrap();
    assert_eq!(reopened.get(), ["home", "editor"]);
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn versioned_state_rejects_out_of_range_envelope_version() {
    let directory = temp_directory();
    fs::create_dir_all(&directory).unwrap();
    fs::write(
        directory.join("preferences.json"),
        r#"{"version":4294967297,"data":true}"#,
    )
    .unwrap();
    let context = PersistentStateContext::at_directory(StateContext::default(), directory.clone());
    let error = context
        .persisted_state_versioned("preferences", 1, false, |_version, _value| Ok(true))
        .err()
        .expect("out-of-range version must be rejected");
    assert!(error.to_string().contains("out of range"));
    assert_eq!(
        fs::read_to_string(directory.join("preferences.json")).unwrap(),
        r#"{"version":4294967297,"data":true}"#
    );
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn persisted_state_rejects_oversized_files_before_parsing() {
    let directory = temp_directory();
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("preferences.json");
    fs::File::create(&path)
        .unwrap()
        .set_len(MAX_PERSISTED_STATE_BYTES as u64 + 1)
        .unwrap();
    let context = PersistentStateContext::at_directory(StateContext::default(), directory.clone());
    let error = context
        .persisted_state("preferences", false)
        .err()
        .expect("oversized persisted state must be rejected");
    assert!(
        error.to_string().contains("exceeds bounded read limit"),
        "{error}"
    );
    assert_eq!(
        fs::metadata(&path).unwrap().len(),
        MAX_PERSISTED_STATE_BYTES as u64 + 1
    );

    let recovered = context
        .persisted_state_recovering("preferences", true)
        .unwrap();
    assert!(recovered.get());
    assert!(
        fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("corrupt-"))
    );
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn versioned_state_rejects_newer_format_without_quarantining_it() {
    let directory = temp_directory();
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("preferences.json");
    let original = r#"{"version":2,"data":true}"#;
    fs::write(&path, original).unwrap();
    let context = PersistentStateContext::at_directory(StateContext::default(), directory.clone());

    let error = context
        .persisted_state_versioned("preferences", 1, false, |_version, _value| Ok(false))
        .err()
        .expect("a newer persisted-state version must be rejected");
    assert!(
        error.to_string().contains("newer than supported"),
        "{error}"
    );

    let error = context
        .persisted_state_recovering("preferences", true)
        .err()
        .expect("recovery must not quarantine state from a newer app version");
    assert!(
        error.to_string().contains("newer than supported"),
        "{error}"
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert!(
        fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .all(|entry| !entry.file_name().to_string_lossy().contains("corrupt-"))
    );
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn versioned_state_writes_migrated_value_at_current_version() {
    let directory = temp_directory();
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("preferences.json");
    fs::write(&path, r#"{"version":1,"data":"dark"}"#).unwrap();
    let context = PersistentStateContext::at_directory(StateContext::default(), directory.clone());

    let state = context
        .persisted_state_versioned::<String, _>(
            "preferences",
            2,
            "light".to_owned(),
            |version, value| {
                assert_eq!(version, 1);
                let old: String = serde_json::from_value(value).unwrap();
                Ok(format!("{old}:migrated"))
            },
        )
        .unwrap();
    assert_eq!(state.get(), "dark:migrated");

    let stored: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(stored["version"], 2);
    assert_eq!(stored["data"], "dark:migrated");

    let reopened = context
        .persisted_state_versioned::<String, _>(
            "preferences",
            2,
            "light".to_owned(),
            |_version, _value| panic!("current-version data must decode without migration"),
        )
        .unwrap();
    assert_eq!(reopened.get(), "dark:migrated");
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn persisted_state_rejects_non_finite_floats_without_clobbering_saved_state() {
    let directory = temp_directory();
    let context = PersistentStateContext::at_directory(StateContext::default(), directory.clone());
    let state = context.persisted_state("display_scale", 1.0_f64).unwrap();
    state.set(2.0).unwrap();
    let error = state.set(f64::NAN).unwrap_err();
    assert!(error.to_string().contains("non-finite"), "{error}");
    assert_eq!(state.get(), 2.0);
    let error = state.set(f64::INFINITY).unwrap_err();
    assert!(error.to_string().contains("non-finite"), "{error}");
    assert_eq!(state.get(), 2.0);

    let reopened = context.persisted_state("display_scale", 1.0_f64).unwrap();
    assert_eq!(reopened.get(), 2.0);
    let _ = fs::remove_dir_all(directory);
}

#[test]
fn persisted_state_rejects_corrupt_files_without_overwriting_them() {
    let directory = temp_directory();
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("preferences.json");
    fs::write(&path, "{").unwrap();
    let context = PersistentStateContext::at_directory(StateContext::default(), directory.clone());
    assert!(context.persisted_state("preferences", false).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "{");
    let recovered = context
        .persisted_state_recovering("preferences", true)
        .unwrap();
    assert!(recovered.get());
    assert_eq!(recovered.path(), path);
    assert!(
        fs::read_dir(&directory)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().contains("corrupt-"))
    );
    let _ = fs::remove_dir_all(directory);
}
