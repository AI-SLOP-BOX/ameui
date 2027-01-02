// Tests moved out of persistence.rs so the production file stays
// below the inline-test unwrap/clippy targets tracked by #3157.
use super::{Ordering, PersistentStateContext, StateContext, TEMP_FILE_ID, fs};
use std::path::PathBuf;

fn temp_directory() -> PathBuf {
    std::env::temp_dir().join(format!(
        "ame-persistent-envelope-{}-{}",
        std::process::id(),
        TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn legacy_object_with_version_and_data_fields_is_not_a_newer_envelope() {
    let directory = temp_directory();
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("preferences.json");
    let original = r#"{"version":99,"data":true,"label":"legacy"}"#;
    fs::write(&path, original).unwrap();
    let context = PersistentStateContext::at_directory(StateContext::default(), directory.clone());
    let state = context
        .persisted_state_versioned::<serde_json::Value, _>(
            "preferences",
            1,
            serde_json::json!({}),
            |_version, _value| panic!("legacy value must not be migrated"),
        )
        .expect("legacy payload with extra fields must load");
    assert_eq!(
        state.get(),
        serde_json::from_str::<serde_json::Value>(original).unwrap()
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    let _ = fs::remove_dir_all(directory);
}
