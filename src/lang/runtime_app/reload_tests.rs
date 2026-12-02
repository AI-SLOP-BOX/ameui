use super::*;
use crate::app::App;
use crate::event::AmeEvent;
use crate::view::ViewKind;

#[test]
fn preview_reload_keeps_text_edits_and_resets_changed_binding_types() {
    let source = r#"
app ReloadProbe {
    window { title: "Preview" size: 320, 240 min_size: 280, 200 }
    bind query: String = "";
    bind enabled: Bool = false;
    bind count: Int = 2;
    view { TextField(query, "Before") }
}
"#;
    let runtime = crate::lang::compile("preview.ame", source).unwrap();
    let context = crate::state::StateContext::default();
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut preview = PreviewApp {
        runtime,
        frame_metrics_output: false,
        layout_inspector_output: false,
        reload_error: None,
        receiver,
        revision: context.state(0),
        stop: Arc::new(AtomicBool::new(false)),
        watch_wake: std::sync::mpsc::channel().0,
    };
    preview.set_layout_viewport(crate::app::Viewport {
        width: 640,
        height: 480,
    });
    let tree = preview.try_shared_view_tree_arc().unwrap().unwrap();
    let field = &tree.root;
    let ViewKind::TextField {
        change_action_id: Some(action_id),
        ..
    } = &field.kind
    else {
        panic!("expected a bound TextField");
    };
    preview.on_event(&AmeEvent::ActionInvoked {
        target: field.id,
        action_id: action_id.clone(),
        value: Some(ActionValue::Text("編集中".to_owned())),
    });
    preview
        .runtime
        .set_binding("enabled", Value::Bool(true))
        .unwrap();
    preview.runtime.set_binding("count", Value::Int(7)).unwrap();
    assert_eq!(
        preview.state_json("query"),
        Some(serde_json::json!("編集中"))
    );

    sender.send(Err("invalid edit".to_owned())).unwrap();
    preview.try_shared_view_tree().unwrap();
    assert_eq!(
        preview.development_error_overlay_message(),
        Some("invalid edit")
    );
    assert_eq!(
        preview.state_json("query"),
        Some(serde_json::json!("編集中"))
    );

    let edited = source
        .replace("count: Int = 2", "count: Float = 1.5")
        .replace("Before", "After");
    sender
        .send(Ok(crate::lang::compile("preview.ame", &edited).unwrap()))
        .unwrap();
    let tree = preview.try_shared_view_tree_arc().unwrap().unwrap();
    let new_field = &tree.root;
    assert_eq!(field.identity, new_field.identity);
    assert!(
        matches!(&new_field.kind, ViewKind::TextField { value, placeholder, .. }
        if value == "編集中" && placeholder == "After")
    );
    assert_eq!(preview.state_json("enabled"), Some(serde_json::json!(true)));
    assert_eq!(preview.state_json("count"), Some(serde_json::json!(1.5)));
    assert_eq!(
        preview.state_json("ViewportWidth"),
        Some(serde_json::json!(640.0))
    );
    assert_eq!(preview.development_error_overlay_message(), None);
}
