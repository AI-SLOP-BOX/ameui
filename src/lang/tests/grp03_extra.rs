use super::*;

#[test]
fn component_action_parameter_wires_the_call_sites_action() {
    let source = r#"
app ActionParam {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  state count: Int = 0;
  component PillButton(on_press: Action) {
    Button("押す", action: on_press)
  }
  view {
    Padding(12) {
      VStack(spacing: 8) {
        PillButton(on_press: increment)
        PillButton(on_press: decrement)
      }
    }
  }
  action increment {
    count = count + 1;
  }
  action decrement {
    count = count - 1;
  }
}
"#;
    let mut runtime = compile("action_param.ame", source)
        .expect("an Action component parameter with declared actions must compile");
    let tree = runtime.view_tree().expect("the view tree must lower");
    fn button_ids(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Button { action_id, .. } = &node.kind {
            out.push(action_id.as_deref().unwrap_or("<none>").to_owned());
        }
        for child in &node.children {
            button_ids(child, out);
        }
    }
    let mut ids = Vec::new();
    button_ids(&tree.root, &mut ids);
    assert_eq!(ids, ["increment", "decrement"]);
    runtime.invoke_action("increment").unwrap();
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
}

#[test]
fn component_action_parameter_rejects_an_unknown_action() {
    let source = r#"
app ActionParamUnknown {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  component PillButton(on_press: Action) {
    Button("押す", action: on_press)
  }
  view {
    PillButton(on_press: no_such_action)
  }
}
"#;
    let error = compile("action_param_unknown.ame", source)
        .expect_err("an Action argument must name a declared or host action");
    assert!(
        error
            .to_string()
            .contains("unknown action `no_such_action`"),
        "diagnostic must point at the unknown action name; got {error}"
    );
}

#[test]
fn component_action_parameter_rejects_a_value_expression() {
    let source = r#"
app ActionParamValue {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  bind label_text: String = "作成";
  action create;
  component PillButton(on_press: Action) {
    Button("押す", action: on_press)
  }
  view {
    PillButton(on_press: "create")
  }
}
"#;
    let error = compile("action_param_value.ame", source)
        .expect_err("an Action argument must be a bare action name");
    assert!(
        error
            .to_string()
            .contains("expects Action: pass an action name"),
        "diagnostic must reject expression-valued Action arguments; got {error}"
    );
}

#[test]
fn action_parameter_cannot_be_optional_and_action_cannot_be_a_state_type() {
    let optional_source = r#"
app ActionOptional {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  action noop;
  component PillButton(on_press: Action?) {
    Button("押す", action: on_press)
  }
  view {
    PillButton(on_press: noop)
  }
}
"#;
    let error = compile("action_optional.ame", optional_source)
        .expect_err("Action parameters cannot be optional");
    assert!(
        error.to_string().contains("cannot be optional"),
        "diagnostic must reject `Action?`; got {error}"
    );

    let state_source = r#"
app ActionState {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  state handler: Action = "noop";
  view {
    Text("x")
  }
}
"#;
    let error = compile("action_state.ame", state_source).expect_err("Action is not a state type");
    assert!(
        error.to_string().contains("unknown state type `Action`"),
        "diagnostic must reject Action state declarations; got {error}"
    );
}

#[test]
fn action_parameter_passes_through_nested_components() {
    let source = r#"
app ActionParamNested {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  action outer_action;
  component Inner(on_press: Action) {
    Button("内側", action: on_press)
  }
  component Outer(on_press: Action) {
    Inner(on_press: on_press)
  }
  view {
    Outer(on_press: outer_action)
  }
}
"#;
    let runtime = compile("action_param_nested.ame", source)
        .expect("an Action parameter passed through nested components must compile");
    let tree = runtime.view_tree().expect("the view tree must lower");
    fn button_id(node: &crate::view::ViewNode) -> Option<String> {
        if let crate::view::ViewKind::Button { action_id, .. } = &node.kind {
            return action_id.clone();
        }
        node.children.iter().find_map(button_id)
    }
    assert_eq!(
        button_id(&tree.root).as_deref(),
        Some("outer_action"),
        "the innermost button must carry the outermost call site's action"
    );
}

#[test]
fn action_parameter_shadows_a_same_named_app_action_in_the_body() {
    let source = r#"
app ActionParamShadow {
  window { title: "Actions" size: 640, 480 min_size: 400, 300 }
  action on_press;
  component Pill(on_press: Action) {
    Button("影", action: on_press)
  }
  view {
    Pill(on_press: on_press)
  }
}
"#;
    let runtime = compile("action_param_shadow.ame", source)
        .expect("a parameter shadowing a same-named app action must compile");
    let tree = runtime.view_tree().unwrap();
    fn button_id(node: &crate::view::ViewNode) -> Option<String> {
        if let crate::view::ViewKind::Button { action_id, .. } = &node.kind {
            return action_id.clone();
        }
        node.children.iter().find_map(button_id)
    }
    // The parameter wins: the call site passes the same-named app action, so
    // both readings agree here — and the wire resolves to the caller's action.
    assert_eq!(button_id(&tree.root).as_deref(), Some("on_press"));
}
