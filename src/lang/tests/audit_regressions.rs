use super::*;

#[test]
fn foreach_recovery_keeps_item_scope_and_avoids_spurious_diagnostics() {
    let source = r#"app ForEachRecovery {
  window { title: "ForEach" size: 400, 300 min_size: 200, 160 }
  record Row { id: Int; name: String; }
  bind rows: List<Row> = [];
  view {
    ForEach(rows, row, key: id, where: row.name) {
      Text("{row.name}")
    }
  }
}
"#;
    let error = compile("foreach_recovery.ame", source)
        .expect_err("non-Bool where condition must be rejected");
    assert!(
        error.message.contains("where condition must be Bool"),
        "unexpected primary diagnostic: {}",
        error.message
    );
    assert!(
        !error
            .related
            .iter()
            .any(|diagnostic| diagnostic.message.contains("row.name")),
        "recovery re-validated the loop body without its item scope: {:?}",
        error.related
    );
}

#[test]
fn translations_inside_previously_unwalked_wrappers_are_validated() {
    let source = r#"app WrappedTranslation {
  translations(locale: "en", fallback: "en") {
    locale "en" { title: "Hello" }
  }
  window { title: "Wrapped" size: 320, 240 min_size: 200, 160 }
  view {
    AutoHide {
      Badge("{t.missing_badge}")
    }
  }
}
"#;
    let error = compile("wrapped_translation.ame", source)
        .expect_err("missing translation key inside AutoHide must be diagnosed");
    assert!(
        error.message.contains("missing_badge"),
        "unexpected diagnostic: {}",
        error.message
    );
}

#[test]
fn wrapped_child_widgets_still_receive_validation() {
    for suffix in [".frosted()", ".canvas_cursor(\"pencil\")"] {
        let source = format!(
            "app WrappedChild {{\n  window {{ title: \"Wrapped\" size: 320, 240 min_size: 200, 160 }}\n  view {{\n    Text(\"{{missing}}\"){suffix}\n  }}\n}}\n"
        );
        let error = compile("wrapped_child.ame", &source)
            .expect_err("invalid template inside a wrapper must be diagnosed");
        assert!(
            error
                .message
                .contains("unknown state `missing` in template"),
            "wrapper {suffix} skipped child validation: {}",
            error.message
        );
    }
}

#[test]
fn tooltip_templates_and_their_locations_are_validated() {
    let source = r#"app TooltipTemplate {
  window { title: "Tooltip" size: 320, 240 min_size: 200, 160 }
  action noop;
  view {
    Button("Save", action: noop).tooltip("{missing}")
  }
}
"#;
    let error = compile("tooltip_template.ame", source)
        .expect_err("unknown state in a tooltip template must be diagnosed");
    assert!(
        error
            .message
            .contains("unknown state `missing` in template"),
        "unexpected diagnostic: {}",
        error.message
    );
    assert_eq!(
        error.line, 5,
        "tooltip diagnostics should point at the widget line, got {}",
        error.line
    );
}

#[test]
fn template_state_errors_point_at_the_template_line() {
    let source = r#"app TemplateLocation {
  window { title: "Template" size: 320, 240 min_size: 200, 160 }
  view {
    Text("{missing}")
  }
}
"#;
    let error = compile("template_location.ame", source).expect_err("unknown template state");
    assert!(
        error
            .message
            .contains("unknown state `missing` in template"),
        "unexpected diagnostic: {}",
        error.message
    );
    assert_eq!(
        error.line, 4,
        "template diagnostics should point at the widget line, got {}",
        error.line
    );
}

#[test]
fn spaced_translation_keys_report_the_template_line() {
    let source = r#"app SpacedKey {
  translations(locale: "en", fallback: "en") {
    locale "en" { present: "Hello" }
  }
  window { title: "Spaced" size: 320, 240 min_size: 200, 160 }
  view {
    Text("{ t.missing_key }")
  }
}
"#;
    let error = compile("spaced_key.ame", source)
        .expect_err("missing spaced translation key must be diagnosed");
    assert!(
        error.message.contains("missing_key"),
        "unexpected diagnostic: {}",
        error.message
    );
    assert_eq!(
        error.line, 7,
        "spaced translation diagnostics should point at the template line, got {}",
        error.line
    );
}

#[test]
fn action_local_binding_is_visible_to_function_call_arguments() {
    let source = r#"app LocalFnArg {
  window { title: "Local" size: 320, 240 min_size: 200, 160 }
  state total: Int = 0;
  fn double(v: Int): Int { v * 2 }
  action add {
    const base = 2;
    total = double(base);
  }
  view {
    Button("Add", action: add)
  }
}
"#;
    let mut runtime =
        compile("local_fn_arg.ame", source).expect("local binding should satisfy function args");
    runtime.invoke_action("add").expect("action runs");
    assert_eq!(runtime.state("total"), Some(&Value::Int(4)));
}

#[test]
fn collection_initial_value_diagnostics_are_deterministic_and_located() {
    let source = r#"app CollectionOrder {
  window { title: "Order" size: 320, 240 min_size: 200, 160 }
  record Row { id: Int; name: String; }
  bind first_bad: List<Row> = [1];
  bind second_bad: List<Row> = [2];
  view { Text("x") }
}
"#;
    let error = compile("collection_order.ame", source).expect_err("invalid list initializer");
    assert!(
        error.message.contains("first_bad"),
        "expected the first declaration to win deterministically, got: {}",
        error.message
    );
    assert_eq!(
        error.line, 4,
        "collection diagnostics should point at the declaration line, got {}",
        error.line
    );
}

#[test]
fn formatter_handles_bom_and_multiple_leading_closes() {
    let source = "\u{FEFF}   app BomApp {\n      view {\n        VStack {\n          Text(\"x\")\n        } }\n    }\n";
    let formatted = format_source(source);
    assert!(
        formatted.starts_with("\u{FEFF}app BomApp {\n"),
        "BOM must be preserved without shielding leading indentation: {formatted:?}"
    );
    assert!(
        formatted.contains("\n  } }\n"),
        "multiple closing braces must reduce the line indentation: {formatted:?}"
    );
    assert_eq!(format_source(&formatted), formatted);
}


#[test]
fn compile_with_sources_injects_imported_declarations_inside_the_app_block() {
    let root = "import \"card.ame\";\napp InMemoryImports {\n  window { title: \"Mem\" size: 320, 240 min_size: 200, 160 }\n  view { ImportedCard() }\n}\n";
    let module = "component ImportedCard() { Text(\"from memory\") }\n";
    let runtime = crate::lang::compile_with_sources(
        "main.ame",
        root,
        &[("card.ame", module)],
    )
    .expect("in-memory import should compile when the import line precedes `app`");
    let tree = runtime.view_tree().expect("tree lowers");
    let json = serde_json::to_string(&tree).expect("tree serializes");
    assert!(json.contains("from memory"), "{json}");
}

#[test]
fn post_parse_validation_errors_point_at_the_offending_declaration() {
    let shortcut = "app ShortcutLocation {\n  window { title: \"S\" size: 320, 240 min_size: 200, 160 }\n  shortcut \"Space\" action missing_action;\n  view { Text(\"x\") }\n}\n";
    let error = compile("shortcut_location.ame", shortcut).expect_err("unknown shortcut action");
    assert!(
        error.message.contains("unknown action `missing_action`"),
        "{}",
        error.message
    );
    assert_eq!(
        error.line, 3,
        "shortcut diagnostics must point at the shortcut declaration, got {}:{}",
        error.line, error.column
    );

    let menu = "app MenuLocation {\n  window { title: \"M\" size: 320, 240 min_size: 200, 160 }\n  menu \"File\" {\n    item \"Save\" action missing_menu_action;\n  }\n  view { Text(\"x\") }\n}\n";
    let error = compile("menu_location.ame", menu).expect_err("unknown menu action");
    assert!(
        error.message.contains("unknown action `missing_menu_action`"),
        "{}",
        error.message
    );
    assert_eq!(
        error.line, 4,
        "menu diagnostics must point at the menu item, got {}:{}",
        error.line, error.column
    );
}

#[test]
fn translations_inside_accordion_and_navigation_item_bodies_are_validated() {
    for body in [
        "Accordion(\"Details\") { Text(\"{t.missing_inside}\") }",
        "NavigationItem(\"Home\", width: 100, selected: flag, group: \"g\", key: \"k\", action: noop) { Text(\"{t.missing_inside}\") }",
    ] {
        let source = format!(
            "app WrapperTranslation {{\n  translations(locale: \"en\", fallback: \"en\") {{\n    locale \"en\" {{ present: \"Hello\" }}\n  }}\n  window {{ title: \"Wrapped\" size: 320, 240 min_size: 200, 160 }}\n  bind flag: Bool = true;\n  action noop;\n  view {{\n    {body}\n  }}\n}}\n"
        );
        let error = compile("wrapper_translation.ame", &source)
            .expect_err("missing translation key inside the wrapper body must be diagnosed");
        assert!(
            error.message.contains("missing_inside"),
            "unexpected diagnostic for {body}: {}",
            error.message
        );
    }
}

#[test]
fn accordion_attached_button_and_a11y_label_templates_are_validated() {
    for snippet in [
        "Accordion(\"Details {missing}\") { Text(\"body\") }",
        "AttachedButton(\"Browse {missing}\", action: noop) { TextField(query, \"q\") }",
        "Text(\"x\").a11y_label(\"Label {missing}\")",
    ] {
        let source = format!(
            "app TemplateValidation {{\n  window {{ title: \"T\" size: 320, 240 min_size: 200, 160 }}\n  bind query: String = \"\";\n  action noop;\n  view {{\n    {snippet}\n  }}\n}}\n"
        );
        let error = compile("wrapper_template.ame", &source)
            .expect_err("invalid template must be diagnosed at compile time");
        assert!(
            error
                .message
                .contains("unknown state `missing` in template"),
            "unexpected diagnostic for {snippet}: {}",
            error.message
        );
    }
}

#[test]
fn optional_local_assignment_promotes_plain_scalars_at_runtime() {
    let source = r#"app OptionalLocal {
  window { title: "Optional local" size: 320, 240 min_size: 200, 160 }
  bind flag: Bool = true;
  state result: Int = 0;
  action go {
    const value = flag ? null : 5;
    value = 7;
    result = value ?? 0;
  }
  view {
    Button("Go", action: go)
  }
}
"#;
    let mut runtime = compile("optional_local.ame", source).expect("compiles");
    runtime
        .invoke_action("go")
        .expect("assigning a plain scalar to an optional local must wrap it");
    assert_eq!(runtime.state("result"), Some(&Value::Int(7)));
}

