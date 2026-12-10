#![allow(unused_imports)]
use super::*;

fn runtime() -> crate::lang::AmeRuntime {
    crate::lang::compile_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/table_selection_binding.ame"
    ))
    .expect("binding example compiles")
}

#[test]
fn binding_getter_reads_back_host_written_values() {
    let mut runtime = runtime();
    let rows = runtime.binding("layers").cloned().expect("layers binding");
    runtime
        .set_binding("selected", rows.clone())
        .expect("binding exists");
    assert_eq!(runtime.binding("selected"), Some(&rows));
    assert_eq!(runtime.binding("missing"), None);
}

#[test]
fn patch_list_item_updates_one_record_without_rebuilding() {
    use crate::lang::Value;
    let mut runtime = runtime();
    let before = runtime.binding("layers").cloned().expect("layers binding");
    let Value::List(items) = &before else {
        panic!("layers is a list")
    };
    assert_eq!(items.len(), 3);

    let mut replacement = std::collections::BTreeMap::new();
    replacement.insert("id".to_owned(), Value::String("b".to_owned()));
    replacement.insert(
        "name".to_owned(),
        Value::String("Patched Emitter".to_owned()),
    );
    assert!(
        runtime
            .patch_list_item("layers", "b", Value::Record(replacement.clone()))
            .expect("patch succeeds")
    );

    let after = runtime.binding("layers").cloned().expect("layers binding");
    let Value::List(updated) = after else {
        panic!("layers is a list")
    };
    assert_eq!(updated.len(), 3);
    assert_eq!(updated[1], Value::Record(replacement.clone()));
    assert_ne!(updated[0], updated[1]);
    assert!(
        !runtime
            .patch_list_item(
                "layers",
                "unknown",
                Value::Record(std::collections::BTreeMap::new())
            )
            .expect("unknown key is reported honestly")
    );
    assert!(
        runtime
            .patch_list_item("missing", "b", Value::Record(replacement))
            .is_err()
    );
}
