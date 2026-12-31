use ame_ui::event::ActionValue;
use ame_ui::{
    lang::{Value, compile},
    view::View,
};

#[test]
fn rust_host_embeds_language_runtime_without_manual_tree_json() {
    let source = include_str!("../examples/host_bound_counter.ame");
    let mut program = compile("host_bound_counter.ame", source).expect("counter source compiles");
    assert_eq!(program.window.title, "Ame Counter");
    assert_eq!(program.state("count"), Some(&Value::Int(0)));

    program
        .invoke_action("increment")
        .expect("event dispatches");
    assert_eq!(program.take_pending_action().as_deref(), Some("increment"));
    program.set_binding("count", Value::Int(1)).unwrap();
    let tree = program.view_tree().expect("tree is built from live state");
    let json = serde_json::to_string(&tree).expect("tree serializes for optional interchange");
    assert!(json.contains("Count: 1"));
}

#[test]
fn ame_controls_emit_typed_host_events_and_render_current_bindings() {
    let mut runtime = compile(
        "host_bound_controls.ame",
        include_str!("../examples/host_bound_controls.ame"),
    )
    .expect("host-bound controls compile");
    let tree = runtime.view_tree().unwrap();
    let mut pending = vec![&tree.root];
    let mut query_field = None;
    while let Some(node) = pending.pop() {
        if tree.text_change_action_id(node.id) == Some("query_changed") {
            query_field = Some(node.id);
        }
        pending.extend(&node.children);
    }
    assert_eq!(
        query_field.and_then(|id| tree.text_change_action_id(id)),
        Some("query_changed")
    );
    runtime
        .set_binding("section", Value::String("settings".to_owned()))
        .unwrap();
    let settings_tree = runtime.view_tree().unwrap();
    let mut pending = vec![&settings_tree.root];
    let mut archived_checkbox = None;
    while let Some(node) = pending.pop() {
        if settings_tree.checkbox_action_id(node.id) == Some("archived_changed") {
            archived_checkbox = Some(node.id);
        }
        pending.extend(&node.children);
    }
    assert_eq!(
        archived_checkbox.and_then(|id| settings_tree.checkbox_action_id(id)),
        Some("archived_changed")
    );

    runtime
        .invoke_action_with_value("query_changed", ActionValue::Text("東京".into()))
        .unwrap();
    assert_eq!(
        runtime.take_pending_event().unwrap().value,
        Some(ActionValue::Text("東京".into()))
    );
    runtime
        .invoke_action_with_value("archived_changed", ActionValue::Checked(true))
        .unwrap();
    assert_eq!(
        runtime.take_pending_event().unwrap().value,
        Some(ActionValue::Checked(true))
    );
    assert!(
        runtime
            .invoke_action_with_value("archived_changed", ActionValue::Text("wrong type".into()))
            .is_err()
    );

    runtime
        .set_binding("query", Value::String("Ame UI".into()))
        .unwrap();
    runtime
        .set_binding("include_archived", Value::Bool(true))
        .unwrap();
    runtime
        .set_binding("section", Value::String("search".to_owned()))
        .unwrap();
    let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(json.contains("Ame UI"));
    runtime
        .set_binding("section", Value::String("settings".to_owned()))
        .unwrap();
    let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(json.contains("\"checked\":true"));
    assert!(json.contains("Archived items are included"));
    runtime
        .set_binding("include_archived", Value::Bool(false))
        .unwrap();
    let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(json.contains("Archived items are hidden"));
    assert!(!json.contains("Archived items are included"));
}

#[test]
fn rust_and_ame_views_can_be_composed_without_id_collisions() {
    let mut program = compile(
        "host_bound_counter.ame",
        include_str!("../examples/host_bound_counter.ame"),
    )
    .expect("counter source compiles");
    let mixed = View::VStack(vec![
        View::Text("Rust-owned toolbar".to_owned()),
        program.embedded_view().expect("Ame subtree lowers"),
    ])
    .build()
    .expect("mixed frontend tree builds");

    mixed.tree.validate().expect("composed tree remains valid");
    let json = serde_json::to_string(&mixed.tree).expect("tree serializes");
    assert!(json.contains("Rust-owned toolbar"));
    assert!(json.contains("Ame Language"));
    assert!(json.contains("increment"));

    program
        .invoke_action("increment")
        .expect("Ame event dispatches");
    program.set_binding("count", Value::Int(2)).unwrap();
    assert!(
        serde_json::to_string(&program.embedded_view().unwrap().build().unwrap().tree)
            .unwrap()
            .contains("Count: 2")
    );
}

#[test]
fn parser_rejects_negated_i64_min_literal_without_panicking() {
    let source = "app A {\n  window { title: \"x\" size: 200, 200 min_size: 100, 100 }\n  bind x: Int = --9223372036854775808;\n  view { Text(\"x\") }\n}";
    let error = compile("overflow.ame", source).expect_err("overflowing negation must fail");
    assert!(
        error.message.contains("out of range"),
        "unexpected diagnostic: {}",
        error.message
    );

    let valid = "app A {\n  window { title: \"x\" size: 200, 200 min_size: 100, 100 }\n  bind x: Int = -9223372036854775808;\n  view { Text(\"x\") }\n}";
    compile("i64_min.ame", valid).expect("i64::MIN is a valid Int literal");
}

#[test]
fn parser_bounds_nested_literal_depth() {
    let source = format!(
        "app A {{ window {{ title: \"x\" size: 200, 200 min_size: 100, 100 }} state xs: List<Int> = {}1{} }}",
        "[".repeat(512),
        "]".repeat(512)
    );
    let error = compile("nested_literal.ame", &source).expect_err("deep literals must be rejected");
    assert!(
        error.message.contains("nesting") || error.message.contains("limit"),
        "unexpected diagnostic: {}",
        error.message
    );
}

#[test]
fn host_owns_business_logic_through_bindings_and_named_actions() {
    let mut program = compile(
        "host_bound_counter.ame",
        include_str!("../examples/host_bound_counter.ame"),
    )
    .expect("host-bound UI compiles");
    assert_eq!(program.state("count"), Some(&Value::Int(0)));

    // Ame emits the event; the Rust host decides what it means and updates the
    // value that is bound back into the UI.
    program
        .invoke_action("increment")
        .expect("known action dispatches");
    assert_eq!(program.take_pending_action().as_deref(), Some("increment"));
    program
        .set_binding("count", Value::Int(1))
        .expect("host can update a declared binding");
    assert!(
        serde_json::to_string(&program.view_tree().unwrap())
            .unwrap()
            .contains("Count: 1")
    );
    assert!(
        program
            .set_binding("count", Value::String("wrong type".into()))
            .is_err()
    );
}
