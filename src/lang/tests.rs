#[path = "tests/accessibility.rs"]
mod accessibility;
#[path = "tests/responsive.rs"]
mod responsive;
#[path = "tests/tasks.rs"]
mod tasks;

use super::*;
use crate::app::App;
use crate::view::ViewKind;

const COUNTER: &str = r#"
app Counter {
  window {
    title: "Ame Counter"
    size: 960, 640
    min_size: 520, 400
  }
  state count: Int = 0;
  view {
    VStack(spacing: 12) {
      Title("Ame Language")
      Text("Count: {count}")
      Button("Add", action: increment)
    }
  }
  action increment {
    count = count + 1;
  }
}
"#;

#[test]
fn development_reload_preserves_same_name_and_type_state_only() {
    let mut before = compile("reload_before.ame", COUNTER).unwrap();
    before.invoke_action("increment").unwrap();
    let changed_source = COUNTER.replace("Count: {count}", "Items: {count}");
    let mut after = compile("reload_after.ame", &changed_source).unwrap();

    assert_eq!(after.state("count"), Some(&Value::Int(0)));
    assert_eq!(after.preserve_compatible_reload_state(&before), 1);
    assert_eq!(after.state("count"), Some(&Value::Int(1)));

    let incompatible_source = changed_source
        .replace("state count: Int = 0;", "state count: String = \"new\";")
        .replace("count = count + 1;", "count = \"changed\";");
    let mut incompatible = compile("reload_incompatible.ame", &incompatible_source).unwrap();
    assert_eq!(incompatible.preserve_compatible_reload_state(&before), 0);
    assert_eq!(
        incompatible.state("count"),
        Some(&Value::String("new".to_owned()))
    );
}

#[test]
fn unsupported_modifiers_fail_during_compile_instead_of_disappearing() {
    let modifiers = [
        (
            ".shared_element(\"hero\")",
            "SharedElement is not implemented",
        ),
        (
            ".pointer_lighting(true)",
            "PointerLighting is not implemented",
        ),
        (
            ".transformable(handles: [corners], snap: 8)",
            "Transformable is not implemented",
        ),
        (
            ".toast(on_success: \"Saved\")",
            "requires `status: <String binding>`",
        ),
    ];

    for (modifier, expected_error) in modifiers {
        let source = format!(
            r#"
app UnsupportedModifier {{
  window {{ title: "Unsupported modifier" size: 640, 480 min_size: 320, 240 }}
  view {{ Text("Child") {modifier} }}
}}
"#
        );
        let error = compile("unsupported_modifier.ame", &source)
            .expect_err("unsupported modifiers should fail during compilation");
        assert!(
            error.message.contains(expected_error),
            "modifier {modifier} returned unexpected diagnostic: {}",
            error.message
        );
    }
}

#[test]
fn tree_and_table_validate_their_record_fields_and_actions() {
    let source = r#"
app DataViews {
  window { title: "Data views" size: 800, 600 min_size: 400, 300 }
  record Row {
    id: Int;
    depth: Int;
    label: String;
    has_children: Bool;
    expanded: Bool;
    selected: Bool;
  }
  bind rows: List<Row> = [];
  action select_row;
  action toggle_row;
  action sort_rows;
  view {
    VStack(spacing: 0) {
      Tree(rows, key: id, depth: depth, label: label, has_children: has_children,
        expanded: expanded, selected: selected, select_action: select_row,
        toggle_action: toggle_row)
      Table(rows, key: id, selected: selected, select_action: select_row,
        sort_action: sort_rows) {
        Column(label, "Name")
      }
    }
  }
}
"#;
    compile("data_views.ame", source).expect("valid Tree and Table declarations compile");

    let fixed_width_source = source.replace(
        "Column(label, \"Name\")",
        "Column(label, \"Name\", width: 220)",
    );
    let mut runtime = compile("fixed_column_width.ame", &fixed_width_source)
        .expect("Table Column accepts a fixed width");
    runtime
        .set_binding(
            "rows",
            Value::List(vec![Value::Record(std::collections::BTreeMap::from([
                ("id".to_owned(), Value::Int(1)),
                ("depth".to_owned(), Value::Int(0)),
                ("label".to_owned(), Value::String("Example".to_owned())),
                ("has_children".to_owned(), Value::Bool(false)),
                ("expanded".to_owned(), Value::Bool(false)),
                ("selected".to_owned(), Value::Bool(false)),
            ]))]),
        )
        .expect("record row is valid");
    let tree = runtime.view_tree().expect("fixed column width lowers");
    fn count_column_width(node: &crate::view::ViewNode, width: u32) -> usize {
        usize::from(
            matches!(node.kind, ViewKind::Frame { width: Some(actual), .. } if actual == width),
        ) + node
            .children
            .iter()
            .map(|child| count_column_width(child, width))
            .sum::<usize>()
    }
    assert_eq!(
        count_column_width(&tree.root, 220),
        2,
        "header and row cell share the declared width"
    );

    let invalid_width = fixed_width_source.replace("width: 220", "width: 0");
    assert!(
        compile("invalid_column_width.ame", &invalid_width)
            .expect_err("zero-width table columns are invalid")
            .message
            .contains("Table column width must be between 1 and 16384")
    );

    let invalid_table = source.replace("Column(label, \"Name\")", "Column(missing, \"Name\")");
    let error = compile("invalid_table.ame", &invalid_table)
        .expect_err("Table columns must name fields in their record");
    assert!(error.message.contains("no column field `missing`"));

    let invalid_tree = source.replace("depth: depth", "depth: label");
    let error = compile("invalid_tree.ame", &invalid_tree)
        .expect_err("Tree depth must use an Int record field");
    assert!(error.message.contains("Tree field `label` must be Int"));
}

#[test]
fn notification_toast_uses_async_status_and_declared_messages() {
    fn has_toast(node: &crate::view::ViewNode, status: &str, message: &str) -> bool {
        matches!(
            &node.kind,
            crate::view::ViewKind::NotificationToast {
                status: actual_status,
                message: Some(actual_message),
                ..
            } if actual_status == status && actual_message == message
        ) || node
            .children
            .iter()
            .any(|child| has_toast(child, status, message))
    }

    let mut runtime = compile(
        "toast.ame",
        r#"
app ToastDemo {
  window { title: "Toast" size: 640, 480 min_size: 320, 240 }
  bind save_status: String = "content";
  view {
    Text("Save project")
      .toast(status: save_status, on_success: "Project saved", on_failure: "Save failed")
  }
}
"#,
    )
    .expect("toast modifier lowers into a runtime view");
    let tree = runtime.view_tree().expect("toast tree builds");
    assert!(has_toast(&tree.root, "content", "Project saved"));
    assert!(matches!(
        tree.root.kind,
        crate::view::ViewKind::NotificationToast {
            duration_ms: 4_000,
            ..
        }
    ));

    runtime
        .set_binding(
            "save_status",
            crate::lang::Value::String("error".to_owned()),
        )
        .expect("status binding updates");
    let tree = runtime.view_tree().expect("updated toast tree builds");
    assert!(has_toast(&tree.root, "error", "Save failed"));
}

#[test]
fn generic_tooltip_lowers_with_text_and_custom_delay() {
    let source = r#"
app GenericTooltip {
  window { title: "Tooltip" size: 640, 480 min_size: 320, 240 }
  view { Text("Help target").tooltip("Additional help", shortcut: "Primary+H", delay: 240) }
}

"#;
    let runtime = compile("generic_tooltip.ame", source).expect("generic tooltip compiles");
    let tree = runtime.view_tree().expect("generic tooltip lowers");
    fn find_tooltip(node: &crate::view::ViewNode) -> Option<(&str, u32)> {
        if let crate::view::ViewKind::Tooltip { text, delay_ms } = &node.kind {
            return Some((text, *delay_ms));
        }
        node.children.iter().find_map(find_tooltip)
    }
    assert_eq!(
        find_tooltip(&tree.root),
        Some(("Additional help    Primary+H", 240))
    );
}

#[test]
fn password_text_field_lowers_its_secret_mode_to_the_view_tree() {
    let source = r#"
app PasswordEntry {
  window { title: "Sign in" size: 640, 480 min_size: 320, 240 }
  bind secret: String = "swordfish";
  action secret_changed;
  view {
    TextField(secret, "Password", action: secret_changed, password: true)
  }
}
"#;
    let runtime = compile("password_entry.ame", source).expect("password field compiles");
    let tree = runtime.view_tree().expect("password field lowers");
    fn find_password(node: &crate::view::ViewNode) -> bool {
        matches!(
            &node.kind,
            crate::view::ViewKind::TextField { password: true, .. }
        ) || node.children.iter().any(find_password)
    }
    assert!(find_password(&tree.root));
}

#[test]
fn text_field_adornments_parse_and_lower_from_ame() {
    let source = r#"
app AddressEntry {
  window { title: "Address" size: 640, 480 min_size: 320, 240 }
  bind address: String = "example";
  view {
    TextField(address, "Address", prefix: "https://", suffix: ".com", clearable: true)
  }
}
"#;
    let runtime = compile("address_entry.ame", source).expect("adorned field compiles");
    let tree = runtime.view_tree().expect("adorned field lowers");
    let crate::view::ViewKind::TextField {
        prefix,
        suffix,
        clearable,
        ..
    } = &tree.root.kind
    else {
        panic!("expected text field");
    };
    assert_eq!(prefix.as_deref(), Some("https://"));
    assert_eq!(suffix.as_deref(), Some(".com"));
    assert!(*clearable);
}

#[test]
fn slider_step_parses_lowers_and_snaps_initial_binding() {
    let source = r#"
app SteppedSlider {
  window { title: "Slider" size: 640, 480 min_size: 320, 240 }
  bind level: Float = 42.0;
  view {
    Slider(level, min: 0.0, max: 100.0, step: 5.0)
  }
}
"#;
    let runtime = compile("stepped_slider.ame", source).expect("stepped slider compiles");
    let tree = runtime.view_tree().expect("stepped slider lowers");
    let crate::view::ViewKind::Slider { value, step, .. } = tree.root.kind else {
        panic!("expected slider");
    };
    assert_eq!(value, 40.0);
    assert_eq!(step, Some(5.0));
}

#[test]
fn switch_lowers_as_a_bound_toggle_with_dynamic_disabled_state() {
    let source = r#"
app SwitchSettings {
  window { title: "Settings" size: 640, 480 min_size: 320, 240 }
  bind enabled: Bool = true;
  state locked: Bool = false;
  view {
    Switch(enabled, disabled: locked)
  }
}
"#;
    let mut runtime = compile("switch_settings.ame", source).expect("switch compiles");
    let tree = runtime.view_tree().expect("switch lowers");
    let crate::view::ViewKind::Switch {
        checked,
        disabled,
        action_id,
    } = &tree.root.kind
    else {
        panic!("expected switch");
    };
    assert!(*checked);
    assert!(!disabled);
    assert!(
        action_id
            .as_deref()
            .is_some_and(|id| id.contains("enabled"))
    );
    let action_id = action_id.clone().expect("switch has a binding action");
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: tree.root.id,
            action_id,
            value: Some(ActionValue::Checked(false)),
        },
    );
    assert_eq!(runtime.state("enabled"), Some(&Value::Bool(false)));
}

#[test]
fn tabs_update_top_level_binding_without_a_host_action() {
    let source = r#"
app BoundTabs {
  window { title: "Bound tabs" size: 640, 480 min_size: 320, 240 }
  bind section: String = "profile";
  view {
    Tabs(section) {
      Tab("profile", "Profile") { Text("Profile content") }
      Tab("security", "Security") { Text("Security content") }
    }
  }
}
"#;
    let mut runtime = compile("bound_tabs.ame", source).expect("bound tabs compile");
    let initial = runtime.view_tree().expect("initial tabs lower");
    fn find_tab_button(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, ViewKind::Button { action_value: Some(value), .. } if value == "security")
        {
            return Some(node);
        }
        node.children.iter().find_map(find_tab_button)
    }
    let button = find_tab_button(&initial.root).expect("the Security tab has a button");
    assert_eq!(
        button.kind,
        ViewKind::Button {
            label: "Security".to_owned(),
            tone: crate::view::ButtonTone::Secondary,
            size: crate::view::ButtonSize::Small,
            disabled: false,
            loading: false,
            action_id: Some("__ame_binding_update_section".to_owned()),
            action_value: Some("security".to_owned()),
            icon_name: None,
            icon_placement: crate::view::ButtonIconPlacement::Leading,
            tooltip: None,
            selection_group: None,
            selection_key: None,
            selected: false,
        }
    );

    App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: button.id,
            action_id: "__ame_binding_update_section".to_owned(),
            value: Some(ActionValue::Text("security".to_owned())),
        },
    );
    assert_eq!(
        runtime.state("section"),
        Some(&Value::String("security".to_owned()))
    );
    let updated = runtime.view_tree().expect("selected page rebuilds");
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        matches!(&node.kind, ViewKind::Text(text) if text == expected)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }
    assert!(contains_text(&updated.root, "Security content"));
}

#[test]
fn business_widgets_parse_validate_and_lower_with_their_actions() {
    let source = r#"
app BusinessControls {
  window { title: "Business controls" size: 800, 600 min_size: 400, 300 }
  bind quantity: Int = 5;
  bind current_page: Int = 2;
  bind page_count: Int = 8;
  bind details_open: Bool = true;
  action quantity_changed;
  action navigate;
  action page_changed;
  action toggle_details;
  view {
    VStack(spacing: 8) {
      Badge("NEW") { Text("Inbox") }
      Stepper(quantity, min: 0, max: 10, step: 1, action: quantity_changed)
      Breadcrumb(action: navigate) {
        BreadcrumbItem("Home", "/")
        BreadcrumbItem("Projects", "/projects")
        BreadcrumbItem("Current", "/projects/current")
      }
      Pagination(current: current_page, pages: page_count, action: page_changed)
      CollapsibleSection("Advanced", expanded: details_open, action: toggle_details) {
        Text("Extra options")
      }
    }
  }
}
"#;
    let runtime = compile("business_controls.ame", source).expect("business widgets compile");
    let tree = runtime.view_tree().expect("business widgets lower");
    let mut nodes = Vec::new();
    fn collect<'a>(node: &'a crate::view::ViewNode, nodes: &mut Vec<&'a crate::view::ViewNode>) {
        nodes.push(node);
        for child in &node.children {
            collect(child, nodes);
        }
    }
    collect(&tree.root, &mut nodes);
    let buttons_by_action = |action: &str| {
        nodes
            .iter()
            .filter(|node| tree.button_action_id(node.id) == Some(action))
            .count()
    };
    assert_eq!(buttons_by_action("quantity_changed"), 2);
    assert_eq!(buttons_by_action("navigate"), 2);
    assert_eq!(buttons_by_action("page_changed"), 7);
    assert_eq!(buttons_by_action("toggle_details"), 1);
    assert!(nodes.iter().any(|node| matches!(
        &node.kind,
        ViewKind::TextField { value, change_action_id: Some(action), .. }
            if value == "5" && action == "quantity_changed"
    )));
    assert!(nodes.iter().any(|node| {
        node.accessibility
            .as_ref()
            .is_some_and(|properties| properties.name.as_deref() == Some("NEW"))
    }));
    assert!(nodes.iter().any(|node| {
        node.accessibility.as_ref().is_some_and(|properties| {
            properties.name.as_deref() == Some("Advanced") && properties.expanded == Some(true)
        })
    }));
}

#[test]
fn focus_scope_lowers_its_trap_policy_to_the_view_tree() {
    let source = r#"
app ScopedFocus {
  window { title: "Focus" size: 640, 480 min_size: 320, 240 }
  view {
    Text("First").focus_scope(trap: true)
  }
}
"#;
    let runtime = compile("focus_scope.ame", source).expect("focus scope compiles");
    let tree = runtime.view_tree().expect("focus scope lowers");
    fn find_trap_scope(node: &crate::view::ViewNode) -> bool {
        matches!(&node.kind, crate::view::ViewKind::FocusScope { trap: true })
            || node.children.iter().any(find_trap_scope)
    }
    assert!(find_trap_scope(&tree.root));
}

#[test]
fn button_tooltip_options_lower_through_the_generic_tooltip_runtime() {
    let source = r#"
app UnsupportedTooltipOptions {
  window { title: "Tooltip options" size: 640, 480 min_size: 320, 240 }
  action save;
  view {
    Button("Save", action: save)
      .tooltip("Save the file", shortcut: "Ctrl+S", delay: 900)
  }
}

"#;

    let runtime = compile("tooltip_options.ame", source)
        .expect("button tooltip options should compile through the generic tooltip runtime");
    let tree = runtime.view_tree().expect("button tooltip lowers");
    fn find_tooltip(node: &crate::view::ViewNode) -> Option<(&str, u32)> {
        if let crate::view::ViewKind::Tooltip { text, delay_ms } = &node.kind {
            return Some((text, *delay_ms));
        }
        node.children.iter().find_map(find_tooltip)
    }
    assert_eq!(
        find_tooltip(&tree.root),
        Some(("Save the file    Ctrl+S", 900))
    );
}

#[test]
fn ame_button_icon_option_keeps_the_visible_label() {
    let source = r#"
app IconLabelButton {
  window { title: "Icon label" size: 640, 480 min_size: 320, 240 }
  action save;
  view { Button("Save", action: save, icon: "check", icon_placement: trailing) }
}
"#;
    let runtime = compile("icon_label_button.ame", source).expect("icon option compiles");
    let tree = runtime.view_tree().expect("icon option lowers");

    fn find_button(
        node: &crate::view::ViewNode,
    ) -> Option<(&str, Option<&str>, crate::view::ButtonIconPlacement)> {
        if let ViewKind::Button {
            label,
            icon_name,
            icon_placement,
            ..
        } = &node.kind
            && label == "Save"
        {
            return Some((label, icon_name.as_deref(), *icon_placement));
        }
        node.children.iter().find_map(find_button)
    }
    assert_eq!(
        find_button(&tree.root),
        Some((
            "Save",
            Some("check"),
            crate::view::ButtonIconPlacement::Trailing
        ))
    );
}

#[test]
fn ame_button_loading_tracks_a_boolean_binding() {
    let source = r#"
app BusyButton {
  window { title: "Busy button" size: 640, 480 min_size: 320, 240 }
  bind saving: Bool = false;
  action save;
  view { Button("Save", action: save, loading: saving) }
}
"#;
    let mut runtime = compile("busy_button.ame", source).expect("loading option compiles");
    assert!(matches!(
        runtime.view_tree().expect("initial tree").root.kind,
        ViewKind::Button { loading: false, .. }
    ));
    runtime
        .set_binding("saving", Value::Bool(true))
        .expect("loading state updates");
    assert!(matches!(
        runtime.view_tree().expect("busy tree").root.kind,
        ViewKind::Button { loading: true, .. }
    ));
}

#[test]
fn shortcut_binding_updates_the_active_key_pattern() {
    let source = r#"
app DynamicShortcut {
  window { title: "Shortcut test" size: 640, 480 min_size: 320, 240 }
  bind open_key: String = "F8";
  action open_file;
  action static_action;
  shortcut bind open_key action open_file;
  shortcut "F9" action static_action;
  view { Text("Shortcut test") }
}
"#;
    let mut runtime = parser::parse("dynamic_shortcut.ame".into(), source)
        .expect("dynamic shortcut source should parse");
    let commands = runtime.command_registry();
    assert_eq!(
        commands
            .command_for_shortcut("F8", crate::event::KeyModifiers::default())
            .map(crate::command::Command::id),
        Some("open_file")
    );
    assert!(runtime.on_shortcut("F8", crate::event::KeyModifiers::default()));
    runtime.pending_actions.clear();

    runtime
        .set_binding("open_key", Value::String("F9".into()))
        .expect("host should be able to update the shortcut binding");
    let commands = runtime.command_registry();
    assert_eq!(
        commands
            .command_for_shortcut("F9", crate::event::KeyModifiers::default())
            .map(crate::command::Command::id),
        Some("open_file"),
        "dynamic bindings retain precedence over static conflicts"
    );
    assert!(!runtime.on_shortcut("F8", crate::event::KeyModifiers::default()));
    assert!(runtime.on_shortcut("F9", crate::event::KeyModifiers::default()));
    assert_eq!(
        runtime
            .pending_actions
            .last()
            .map(|action| action.name.as_str()),
        Some("open_file")
    );
    runtime.pending_actions.clear();

    runtime
        .set_binding("open_key", Value::String("Primary+O".into()))
        .expect("host should be able to update the shortcut binding");
    let primary =
        if crate::platform::DesktopPlatform::current() == crate::platform::DesktopPlatform::MacOs {
            crate::event::KeyModifiers {
                super_key: true,
                ..Default::default()
            }
        } else {
            crate::event::KeyModifiers {
                control: true,
                ..Default::default()
            }
        };
    assert!(runtime.on_shortcut("O", primary));
    assert_eq!(
        runtime
            .pending_actions
            .last()
            .map(|action| action.name.as_str()),
        Some("open_file")
    );
}

#[test]
fn native_menu_items_resolve_actions_and_dispatch_them() {
    let source = r#"
app Menubar {
  window {
    title: "Menu test"
    size: 640, 480
    min_size: 320, 240
  }
  state saved: Bool = false;
  menu "File" {
    item "Save" shortcut "Primary+S" action save;
  }
  action save { saved = true; }
  view { Text("Menu test") }
}
"#;
    let mut runtime = compile("menu.ame", source).expect("valid menu source");
    let commands = runtime.command_registry();
    let save = commands.get("save").expect("menu action is registered");
    assert_eq!(save.label(), "Save");
    assert_eq!(save.shortcuts().len(), 1);
    assert!(save.shortcuts()[0].matches(
        "S",
        if crate::platform::DesktopPlatform::current() == crate::platform::DesktopPlatform::MacOs {
            crate::event::KeyModifiers {
                super_key: true,
                ..Default::default()
            }
        } else {
            crate::event::KeyModifiers {
                control: true,
                ..Default::default()
            }
        }
    ));
    assert_eq!(runtime.native_menus[0].items[0].id, "save");
    assert_eq!(
        runtime.native_menus[0].items[0]
            .shortcut
            .as_ref()
            .map(|shortcut| shortcut.key.as_str()),
        Some("s")
    );
    assert!(crate::app::App::on_command(&mut runtime, "save"));
    assert_eq!(runtime.state("saved"), Some(&Value::Bool(true)));

    let invalid = source.replace("action save { saved = true; }", "action other;");
    assert!(
        compile("menu.ame", &invalid)
            .expect_err("unknown menu actions are rejected")
            .message
            .contains("unknown action")
    );

    let invalid_shortcut = source.replace("Primary+S", "Primary+not_a_key");
    assert!(
        compile("menu.ame", &invalid_shortcut)
            .expect_err("unsupported native menu shortcuts are rejected")
            .message
            .contains("invalid native menu shortcut")
    );
}

#[test]
fn parsed_component_symbols_have_declaration_and_reference_utf16_ranges() {
    let source = r#"
app SymbolIndex {
  window { title: "Symbols" size: 640, 480 min_size: 320, 240 }
  const note: String = "😀"; component Badge() { Text("tag") }
  view { Badge() }
}
"#;
    let runtime = compile("symbols.ame", source).expect("valid source");
    let symbols = runtime
        .symbols()
        .iter()
        .filter(|symbol| symbol.kind == SymbolKind::Component)
        .collect::<Vec<_>>();
    assert_eq!(symbols.len(), 2);
    assert!(symbols[0].declaration);
    assert!(!symbols[1].declaration);
    assert_eq!(symbols[0].kind, SymbolKind::Component);
    assert_eq!(symbols[0].name, "Badge");
    for symbol in &symbols {
        let line = source
            .lines()
            .nth(symbol.range.start_line as usize)
            .unwrap();
        let byte_start = line.find(&symbol.name).unwrap();
        let expected_start = line[..byte_start].encode_utf16().count();
        assert_eq!(expected_start, symbol.range.start_character as usize);
        assert_eq!(
            symbol.range.end_character - symbol.range.start_character,
            "Badge".encode_utf16().count() as u32
        );
    }
    let declaration_line = source
        .lines()
        .nth(symbols[0].range.start_line as usize)
        .unwrap();
    assert!(declaration_line.find("Badge").unwrap() > symbols[0].range.start_character as usize);
}

#[test]
fn ame_virtual_list_lowers_only_the_requested_window() {
    let source = r#"
app LazyRows {
  window { title: "Rows" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  bind selected_row: Int = 50;
  view { ForEach(rows, row, key: id, height: 200, row_height: 20, overscan: 1, scroll_to: selected_row) { Text(row.label) } }
}
"#;
    let mut runtime = compile("lazy_rows.ame", source).unwrap();
    runtime
        .set_binding(
            "rows",
            Value::List(
                (0..1000)
                    .map(|id| {
                        Value::Record(BTreeMap::from([
                            ("id".to_owned(), Value::Int(id)),
                            ("label".to_owned(), Value::String(format!("Row {id}"))),
                        ]))
                    })
                    .collect(),
            ),
        )
        .unwrap();
    let first = runtime.view_tree().unwrap();
    assert_eq!(first.root.children.len(), 11);
    assert!(matches!(
        first.root.kind,
        ViewKind::VirtualList {
            total_count: 1000,
            start_index: 0,
            scroll_to: Some(50),
            ..
        }
    ));
    crate::app::App::set_virtual_list_ranges(
        &mut runtime,
        &HashMap::from([("ame_foreach_0".to_owned(), 400..411)]),
    );
    let windowed = runtime.view_tree().unwrap();
    assert_eq!(windowed.root.children.len(), 11);
    assert!(matches!(
        windowed.root.kind,
        ViewKind::VirtualList {
            total_count: 1000,
            start_index: 400,
            ..
        }
    ));
    assert!(format!("{:?}", windowed.root.children[0].identity).contains("400"));
    assert!(format!("{:?}", windowed.root.children[10].identity).contains("410"));
}

#[test]
fn ame_windowed_foreach_accepts_a_responsive_height_binding() {
    let source = r#"
app ResponsiveRows {
  window { title: "Rows" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  bind viewport_height: Int = 200;
  bind selected_row: Int = 50;
  view { ForEach(rows, row, key: id, height: viewport_height, row_height: 20, overscan: 1, scroll_to: selected_row) { Text(row.label) } }
}
"#;
    let mut runtime = compile("responsive_rows.ame", source).unwrap();
    runtime
        .set_binding(
            "rows",
            Value::List(
                (0..1000)
                    .map(|id| {
                        Value::Record(BTreeMap::from([
                            ("id".to_owned(), Value::Int(id)),
                            ("label".to_owned(), Value::String(format!("Row {id}"))),
                        ]))
                    })
                    .collect(),
            ),
        )
        .unwrap();
    runtime
        .set_binding("viewport_height", Value::Int(120))
        .unwrap();
    let first = runtime.view_tree().unwrap();
    assert_eq!(first.root.children.len(), 7);
    assert!(matches!(
        first.root.kind,
        ViewKind::VirtualList {
            height: 120,
            start_index: 0,
            scroll_to: Some(50),
            ..
        }
    ));

    crate::app::App::set_virtual_list_ranges(
        &mut runtime,
        &HashMap::from([("ame_foreach_0".to_owned(), 400..407)]),
    );
    let windowed = runtime.view_tree().unwrap();
    assert_eq!(windowed.root.children.len(), 7);
    assert!(matches!(
        windowed.root.kind,
        ViewKind::VirtualList {
            height: 120,
            start_index: 400,
            ..
        }
    ));
}

#[test]
fn ame_windowed_foreach_uses_per_record_row_heights_for_virtual_geometry() {
    let source = r#"
app VariableRows {
  window { title: "Variable rows" size: 640, 480 min_size: 400, 300 }
  record Row { id: Int; label: String; height: Int; }
  bind rows: List<Row> = [];
  bind row_revision: Int = 1;
  bind unrelated: Int = 0;
  view { ForEach(rows, row, key: id, height: 50, row_height: 24, row_height_field: height, row_heights_revision: row_revision, overscan: 0) { Text(row.label) } }
}
"#;
    let mut runtime = compile("variable_rows.ame", source).unwrap();
    runtime
        .set_binding(
            "rows",
            Value::List(
                [(1, 15), (2, 35), (3, 10), (4, 40)]
                    .into_iter()
                    .map(|(id, height)| {
                        Value::Record(BTreeMap::from([
                            ("id".to_owned(), Value::Int(id)),
                            ("label".to_owned(), Value::String(format!("Row {id}"))),
                            ("height".to_owned(), Value::Int(height)),
                        ]))
                    })
                    .collect(),
            ),
        )
        .unwrap();

    let initial = runtime.view_tree().unwrap();
    assert_eq!(initial.root.children.len(), 2);
    assert!(matches!(
        &initial.root.kind,
        ViewKind::VirtualList {
            total_count: 4,
            row_heights: Some(heights),
            row_heights_revision: Some(1),
            ..
        } if heights.as_ref() == [15, 35, 10, 40]
    ));

    let initial_heights = match &initial.root.kind {
        ViewKind::VirtualList {
            row_heights: Some(heights),
            ..
        } => Arc::clone(heights),
        _ => unreachable!("variable-height ForEach lowers to a VirtualList"),
    };
    runtime.set_binding("unrelated", Value::Int(1)).unwrap();
    let unrelated_update = runtime.view_tree().unwrap();
    let reused_heights = match &unrelated_update.root.kind {
        ViewKind::VirtualList {
            row_heights: Some(heights),
            ..
        } => heights,
        _ => unreachable!("variable-height ForEach lowers to a VirtualList"),
    };
    assert!(Arc::ptr_eq(&initial_heights, reused_heights));

    runtime.set_binding("row_revision", Value::Int(2)).unwrap();
    let changed_revision = runtime.view_tree().unwrap();
    assert!(matches!(
        changed_revision.root.kind,
        ViewKind::VirtualList {
            row_heights_revision: Some(2),
            ..
        }
    ));
    let recomputed_heights = match &changed_revision.root.kind {
        ViewKind::VirtualList {
            row_heights: Some(heights),
            ..
        } => heights,
        _ => unreachable!("variable-height ForEach lowers to a VirtualList"),
    };
    assert!(!Arc::ptr_eq(&initial_heights, recomputed_heights));

    let wrong_type = source.replace(
        "bind row_revision: Int = 1;",
        "bind row_revision: String = \"1\";",
    );
    assert!(
        compile("invalid_row_revision.ame", &wrong_type)
            .unwrap_err()
            .message
            .contains("row_heights_revision binding `row_revision` must have type Int")
    );

    crate::app::App::set_virtual_list_ranges(
        &mut runtime,
        &HashMap::from([("ame_foreach_0".to_owned(), 2..4)]),
    );
    let windowed = runtime.view_tree().unwrap();
    assert_eq!(windowed.root.children.len(), 2);
    assert!(matches!(
        &windowed.root.kind,
        ViewKind::VirtualList {
            start_index: 2,
            row_heights: Some(heights),
            ..
        } if heights.as_ref() == [15, 35, 10, 40]
    ));
}

#[test]
fn progress_bar_reads_typed_integer_bindings_and_rejects_invalid_literals() {
    let source = r#"
app RenderProgress {
  window { title: "Render" size: 640, 480 min_size: 400, 300 }
  bind progress: Int = 15;
  view { ProgressBar(progress) }
}
"#;
    let mut runtime = compile("render_progress.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::ProgressBar { value: 15 }
    ));
    runtime.set_binding("progress", Value::Int(64)).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::ProgressBar { value: 64 }
    ));

    let invalid = source.replace("ProgressBar(progress)", "ProgressBar(101)");
    assert!(
        compile("invalid_progress.ame", &invalid)
            .unwrap_err()
            .message
            .contains("between 0 and 100")
    );
}

#[test]
fn spinner_is_available_in_ame_and_rejects_invalid_size() {
    let source = r#"
app LoadingIndicator {
  window { title: "Loading" size: 640, 480 min_size: 400, 300 }
  view { Spinner(size: 24) }
}
"#;
    let runtime = compile("loading_indicator.ame", source).expect("spinner compiles");
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::Spinner { size: 24 }
    ));

    let invalid = source.replace("size: 24", "size: 6");
    assert!(
        compile("invalid_spinner.ame", &invalid)
            .unwrap_err()
            .message
            .contains("between 8 and 128")
    );
}

#[test]
fn code_text_uses_the_rich_text_monospace_style() {
    let source = r#"
app CodeLabel {
  window { title: "Code" size: 640, 480 min_size: 400, 300 }
  state version: Int = 4;
  view { CodeText("version = {version}") }
}
"#;
    let runtime = compile("code_label.ame", source).expect("code text compiles");
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::Markdown { ref spans }
            if spans.len() == 1
                && spans[0].text == "version = 4"
                && spans[0].style == crate::view::TextSpanStyle::Code
    ));
}

#[test]
fn optional_scalar_types_share_generic_coalescing_and_assignment() {
    let source = r#"
app OptionalScalars {
  window { title: "Optional" size: 640, 480 min_size: 400, 300 }
  state score: Int? = null;
  state ratio: Float? = 1.5;
  state enabled: Bool? = true;
  state name: String? = "Ame";
  view {
    VStack(spacing: 0) {
      Text("{score}")
      Text("{ratio}")
      Text("{enabled}")
      Text("{name}")
    }

  }
  action update { score = score ?? 7; ratio = ratio ?? 2.0; enabled = false; }
}
"#;
    let mut runtime = compile("optional_scalars.ame", source).unwrap();
    runtime.invoke_action("update").unwrap();
    assert!(
        matches!(runtime.state("score"), Some(Value::Optional(Some(value))) if **value == Value::Int(7))
    );
    assert!(
        matches!(runtime.state("enabled"), Some(Value::Optional(Some(value))) if **value == Value::Bool(false))
    );
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        let own_text = match &node.kind {
            crate::view::ViewKind::Text(text)
            | crate::view::ViewKind::Title(text)
            | crate::view::ViewKind::Caption(text) => text.contains(expected),
            crate::view::ViewKind::TextSized { text, .. } => text.contains(expected),
            _ => false,
        };

        own_text
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }
    assert!(contains_text(&runtime.view_tree().unwrap().root, "7"));
}

#[test]
fn optional_types_flow_through_functions_components_and_records() {
    let source = r#"
app OptionalEverywhere {
  window { title: "Optional" size: 640, 480 min_size: 400, 300 }
  record Entry { id: Int; note: String?; }
  bind entries: List<Entry> = [{id: 1, note: null}];
  state amount: Int = 4;
  state maybe: Int? = 5;
  fn fallback(value: Int?): Int { value ?? 9 }
  fn absent(): Int? { null }
  fn greeting(value: String?): String { value ?? "none" }
  fn missing(): String? { null }
  component Label(value: Int?) { Text(value ?? 0) }
  action clear { maybe = null; }
  view { VStack(spacing: 0) { Label(value: amount) Label(value: null) Text(fallback(amount)) Text(absent() ?? 0) Text(greeting(null)) Text(missing() ?? "fallback") } }
}
"#;
    let mut runtime = compile("optional_everywhere.ame", source).unwrap();
    runtime.invoke_action("clear").unwrap();
    assert!(matches!(
        runtime.state("maybe"),
        Some(Value::Optional(None))
    ));
    assert!(matches!(runtime.state("entries"), Some(Value::List(items))
            if matches!(items.first(), Some(Value::Record(fields))
                if matches!(fields.get("note"), Some(Value::Optional(None))))));
    let tree = runtime.view_tree().unwrap();
    fn text_content(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        match &node.kind {
            crate::view::ViewKind::Text(text)
            | crate::view::ViewKind::Title(text)
            | crate::view::ViewKind::Caption(text) => out.push(text.clone()),
            crate::view::ViewKind::TextSized { text, .. } => out.push(text.clone()),
            _ => {}
        }
        for child in &node.children {
            text_content(child, out);
        }
    }
    let mut texts = Vec::new();
    text_content(&tree.root, &mut texts);
    assert!(texts.iter().any(|text| text == "4"));
    assert_eq!(texts.iter().filter(|text| text.as_str() == "4").count(), 2);
    assert!(texts.iter().any(|text| text == "0"));
    assert!(texts.iter().any(|text| text == "none"));
    assert!(texts.iter().any(|text| text == "fallback"));
}

#[test]
fn compile_file_expands_relative_component_imports() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("ame-import-test-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let module = directory.join("components.ame");
    let root = directory.join("main.ame");
    std::fs::write(
        &module,
        "component ImportedLabel() { Text(\"From module\") }\n",
    )
    .unwrap();
    std::fs::write(
            &root,
            "import \"components.ame\";\napp ImportedApp {\n  window { title: \"Import\" size: 640, 480 min_size: 400, 300 }\n  view { ImportedLabel() }\n}\n",
        )
        .unwrap();
    let runtime = compile_file(&root).unwrap();
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }
    assert!(contains_text(
        &runtime.view_tree().unwrap().root,
        "From module"
    ));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn import_lines_allow_trailing_comments_without_stripping_quoted_slashes() {
    assert_eq!(
        parse_import_line("  import \"widgets/a.ame\"; // shared UI"),
        Some("widgets/a.ame")
    );
    assert_eq!(
        parse_import_line("import \"assets//icons.ame\"; // comment"),
        Some("assets//icons.ame")
    );
}

#[test]
fn imported_declaration_conflicts_report_both_source_files() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "ame-import-conflict-test-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let first = directory.join("first.ame");
    let second = directory.join("second.ame");
    let root = directory.join("main.ame");
    std::fs::write(&first, "component Shared() { Text(\"First\") }\n").unwrap();
    std::fs::write(&second, "component Shared() { Text(\"Second\") }\n").unwrap();
    std::fs::write(
            &root,
            "import \"first.ame\";\nimport \"second.ame\";\napp Conflict { window { title: \"Conflict\" size: 640, 480 min_size: 400, 300 } view { Shared() } }\n",
        )
        .unwrap();

    let error = compile_file(&root).unwrap_err();
    assert!(error.source.ends_with("second.ame"), "{error}");
    assert!(error.message.contains("duplicate declaration"), "{error}");
    assert_eq!(error.related.len(), 1);
    assert!(error.related[0].source.ends_with("first.ame"));

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn import_file_limit_counts_the_root_and_unique_imports() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "ame-import-limit-test-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let mut source = String::new();
    for index in 0..256 {
        let filename = format!("part-{index}.ame");
        std::fs::write(directory.join(&filename), "\n").unwrap();
        source.push_str(&format!("import \"{filename}\";\n"));
    }
    source.push_str("app TooMany { window { title: \"Limit\" size: 640, 480 min_size: 400, 300 } view { Text(\"x\") } }\n");
    let root = directory.join("main.ame");
    std::fs::write(&root, source).unwrap();

    let error = compile_file(&root).unwrap_err();
    assert!(error.message.contains("256-file limit"));

    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn compile_file_rejects_oversized_source_with_bounded_read() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "ame-oversized-source-test-{}-{nonce}.ame",
        std::process::id()
    ));
    let file = std::fs::File::create(&path).unwrap();
    file.set_len((8 * 1024 * 1024 + 1) as u64).unwrap();

    let error = compile_file(&path).unwrap_err();
    assert!(
        error
            .message
            .contains("combined imported source exceeds 8 MiB")
    );

    std::fs::remove_file(path).unwrap();
}

#[test]
fn function_forward_reference_and_expansion_limit_are_diagnostic() {
    let forward = r#"
app Forward {
 window { title: "Forward" size: 640, 480 min_size: 400, 300 }
 fn first(): Int { later() }
 fn later(): Int { 1 }
 view { Text(first()) }
}
"#;
    let error = compile("forward.ame", forward).unwrap_err();
    assert!(error.message.contains("declared later"));

    let typo = r#"
app FunctionTypo {
 window { title: "Function" size: 640, 480 min_size: 400, 300 }
 fn greeting(): Int { 1 }
 view { Text(greetng()) }
}
"#;
    let error = compile("function_typo.ame", typo).unwrap_err();
    assert!(error.message.contains("did you mean `greeting`"));

    let mut source = String::from(
        "app Expansion { window { title: \"Expansion\" size: 640, 480 min_size: 400, 300 } state value: Int = 1; fn f0(x: Int): Int { x }\n",
    );
    for index in 1..20 {
        source.push_str(&format!(
            "fn f{index}(x: Int): Int {{ f{}(x) + f{}(x) }}\n",
            index - 1,
            index - 1
        ));
    }
    source.push_str("view { Text(f19(value)) } }");
    let error = compile("expansion.ame", &source).unwrap_err();
    assert!(error.message.contains("expression limit"));
}

#[test]
fn count_is_list_only_and_function_component_names_cannot_collide() {
    let count_string = r#"
app CountString {
 window { title: "Count" size: 640, 480 min_size: 400, 300 }
 state name: String = "Ame";
 view { Text(Count(name)) }
}
"#;
    assert!(
        compile("count_string.ame", count_string)
            .unwrap_err()
            .message
            .contains("Count requires a List")
    );

    let collision = r#"
app Collision {
 window { title: "Collision" size: 640, 480 min_size: 400, 300 }
 fn Panel(): Int { 1 }
 component Panel() { Text("Panel") }
 view { Panel() }
}
"#;
    assert!(
        compile("collision.ame", collision)
            .unwrap_err()
            .message
            .contains("share one namespace")
    );

    let untyped_null = r#"
app UntypedNull {
 window { title: "Null" size: 640, 480 min_size: 400, 300 }
 state value = null;
 view { Text("x") }
}
"#;
    assert!(
        compile("untyped_null.ame", untyped_null)
            .unwrap_err()
            .message
            .contains("explicit optional type")
    );
    assert_eq!(
        AmeType::from_value(&Value::Optional(Some(Box::new(Value::List(vec![]))))),
        None
    );
}

#[test]
fn pure_functions_are_typed_reused_in_views_and_actions() {
    let source = r#"
app Functions {
  window { title: "Functions" size: 640, 480 min_size: 400, 300 }
  fn twice(value: Int): Int { value * 2 }
  fn greeting(name: String): String { "Hello, " + name }
  state count: Int = 3;
  view { VStack(spacing: 0) { Text(twice(count)) Text(greeting("Ame")) } }
  action update { count = twice(count); }
}
"#;
    let mut runtime = compile("functions.ame", source).unwrap();
    fn contains_text(node: &crate::view::ViewNode, expected: &str) -> bool {
        matches!(&node.kind, crate::view::ViewKind::Text(text) if text == expected)
            || node
                .children
                .iter()
                .any(|child| contains_text(child, expected))
    }
    let tree = runtime.view_tree().unwrap();
    assert!(contains_text(&tree.root, "6"));
    assert!(contains_text(&tree.root, "Hello, Ame"));
    runtime.invoke_action("update").unwrap();
    assert_eq!(runtime.state("count"), Some(&Value::Int(6)));

    let invalid = source.replace("twice(count)", "twice(\"wrong\")");
    assert!(
        compile("bad_function_call.ame", &invalid)
            .unwrap_err()
            .message
            .contains("expects Int, got String")
    );
}

#[test]
fn button_tone_and_density_are_part_of_the_ame_presentation_language() {
    let source = r#"
app StyledButtons {
  window { title: "Buttons" size: 640, 480 min_size: 400, 300 }
  action open;
  view { Button("Open", action: open, tone: secondary, size: small) }
}
"#;
    let runtime = compile("styled_buttons.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::Button {
            tone: ButtonTone::Secondary,
            size: ButtonSize::Small,
            ..
        }
    ));
    let overlay_source = source.replace("tone: secondary", "tone: overlay");
    let overlay_runtime = compile("overlay_button.ame", &overlay_source).unwrap();
    assert!(matches!(
        overlay_runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::Button {
            tone: ButtonTone::Overlay,
            ..
        }
    ));

    let invalid = source.replace("tone: secondary", "tone: neon");
    let diagnostic = compile("invalid_button.ame", &invalid).unwrap_err();
    assert!(diagnostic.message.contains("button tone must be"));
    assert_eq!(diagnostic.source, "invalid_button.ame");
}

#[test]
fn body_text_can_express_typographic_hierarchy_without_a_new_renderer() {
    let source = r#"
app StyledText {
  window { title: "Text" size: 640, 480 min_size: 400, 300 }
  view { Text("Section label", size: 12) }
}
"#;
    let runtime = compile("styled_text.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::TextSized {
            size: 12,
            role: crate::view::TextRole::Body,
            ..
        }
    ));

    let invalid = source.replace("size: 12", "size: 0");
    assert!(
        compile("invalid_text.ame", &invalid)
            .unwrap_err()
            .message
            .contains("text size must be between")
    );
}

#[test]
fn image_data_uri_is_a_first_class_ame_widget() {
    let source = r#"
app ImageCanvas {
  window { title: "Image" size: 640, 480 min_size: 400, 300 }
  view { Image("data:image/jpeg;base64,AA==", 320, 180) }
}
"#;
    let runtime = compile("image_canvas.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::Image {
            width: 320,
            height: 180,
            fit: ImageFit::Cover,
            ..
        }
    ));
}

#[test]
fn host_asset_image_uses_the_versioned_shared_asset_node() {
    let source = r#"
app HostAsset {
  window { title: "Image" size: 640, 480 min_size: 400, 300 }
  view { AssetImage("studio.alpine", 3, 420, 236) }
}
"#;
    let runtime = compile("host_asset.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::AssetImage {
            ref asset_id,
            revision: 3,
            width: 420,
            height: 236,
            fit: ImageFit::Cover,
        } if asset_id == "studio.alpine"
    ));
}

#[test]
fn frame_and_asset_image_dimensions_can_follow_int_bindings() {
    let source = r#"
app ResponsiveArtwork {
  window { title: "Artwork" size: 640, 480 min_size: 400, 300 }
  bind artwork_width: Int = 144;
  view { AssetImage("cover", 1, artwork_width, 81).frame(width: artwork_width, height: 81) }
}
"#;
    let mut runtime = compile("responsive_artwork.ame", source).unwrap();
    let tree = runtime.view_tree().unwrap();
    assert!(matches!(
        tree.root.kind,
        ViewKind::Frame {
            width: Some(144),
            height: Some(81),
            ..
        }
    ));
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::AssetImage {
            width: 144,
            height: 81,
            ..
        }
    ));

    runtime
        .set_binding("artwork_width", Value::Int(176))
        .unwrap();
    let tree = runtime.view_tree().unwrap();
    assert!(matches!(
        tree.root.kind,
        ViewKind::Frame {
            width: Some(176),
            height: Some(81),
            ..
        }
    ));
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::AssetImage {
            width: 176,
            height: 81,
            ..
        }
    ));
}

#[test]
fn relative_frame_uses_parent_fractions_and_keeps_animation_metadata() {
    let source = r#"
app RelativeLayout {
  window { title: "Relative layout" size: 800, 600 min_size: 400, 300 }
  bind panel_ratio: Float = 0.5;
  view {
    Text("Inspector")
      .relative_frame(width: panel_ratio, height: 0.75)
      .animate(duration_ms: 240, easing: ease_out_cubic)
  }
}
"#;
    let mut runtime = compile("relative_layout.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::RelativeFrame {
            width: Some(width), height: Some(0.75), animation: Some(_), ..
        } if (width - 0.5).abs() < f32::EPSILON
    ));
    runtime
        .set_binding("panel_ratio", Value::Float(0.7))
        .unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::RelativeFrame { width: Some(width), .. }
            if (width - 0.7).abs() < f32::EPSILON
    ));
}

#[test]
fn bounded_relative_frame_tracks_dynamic_parent_width_and_limits() {
    let source = r#"
app BoundedRelativeLayout {
  window { title: "Bounded relative layout" size: 1200, 800 min_size: 400, 300 }
  bind panel_ratio: Float = 0.25;
  bind panel_minimum: Int = 180;
  view {
    Text("Inspector")
      .relative_frame(width: panel_ratio, min_width: panel_minimum, max_width: 360)
      .animate(preset: panel)
  }
}
"#;
    let mut runtime = compile("bounded_relative_layout.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::RelativeFrame {
            width: Some(width),
            min_width: Some(180),
            max_width: Some(360),
            animation: Some(animation),
            ..
        } if (width - 0.25).abs() < f32::EPSILON
            && animation == AnimationSpec::preset(MotionPreset::Panel)
    ));
    runtime
        .set_binding("panel_minimum", Value::Int(200))
        .unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::RelativeFrame {
            min_width: Some(200),
            ..
        }
    ));
}

#[test]
fn bounded_relative_frame_accepts_animated_dynamic_height_limits() {
    let source = r#"
app BoundedRelativeHeight {
  window { title: "Bounded relative height" size: 800, 600 min_size: 400, 300 }
  bind panel_ratio: Float = 0.5;
  bind panel_minimum: Int = 180;
  view {
    Text("Inspector")
      .relative_frame(height: panel_ratio, min_height: panel_minimum, max_height: 360)
      .animate(preset: panel)
  }
}
"#;
    let mut runtime = compile("bounded_relative_height.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::RelativeFrame {
            height: Some(height),
            min_height: Some(180),
            max_height: Some(360),
            animation: Some(animation),
            ..
        } if (height - 0.5).abs() < f32::EPSILON
            && animation == AnimationSpec::preset(MotionPreset::Panel)
    ));
    runtime
        .set_binding("panel_minimum", Value::Int(200))
        .unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::RelativeFrame {
            min_height: Some(200),
            ..
        }
    ));
}

#[test]
fn scale_modifier_accepts_binding_and_shared_motion_preset() {
    let source = r#"
app ScaledCard {
  window { title: "Scaled card" size: 640, 480 min_size: 400, 300 }
  bind hover_scale: Float = 1.0;
  view { Text("Card").scale(hover_scale).animate(preset: hover) }
}
"#;
    let mut runtime = compile("scale_modifier.ame", source).unwrap();
    assert!(matches!(runtime.view_tree().unwrap().root.kind,
            ViewKind::Scale { factor, animation: Some(animation) }
                if (factor - 1.0).abs() < f32::EPSILON
                    && animation == AnimationSpec::preset(MotionPreset::Hover)));
    runtime
        .set_binding("hover_scale", Value::Float(1.03))
        .unwrap();
    assert!(matches!(runtime.view_tree().unwrap().root.kind,
            ViewKind::Scale { factor, .. } if (factor - 1.03).abs() < f32::EPSILON));
}

#[test]
fn animated_visibility_tracks_one_bool_for_fade_and_input_gating() {
    let source = r#"
app HoverControls {
  window { title: "Hover controls" size: 640, 480 min_size: 400, 300 }
  bind controls_visible: Bool = false;
  action toggle_controls;
  view {
    Button("Playback controls", action: toggle_controls)
      .animated_visibility(visible: controls_visible, duration_ms: 240, easing: ease_out_cubic)
  }
}
"#;
    let mut runtime = compile("animated_visibility.ame", source).unwrap();
    let tree = runtime.view_tree().unwrap();
    assert!(matches!(
        tree.root.kind,
        ViewKind::IgnorePointer { ignoring: true }
    ));
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::Opacity {
            opacity: 0.0,
            animation: Some(AnimationSpec {
                easing: Easing::EaseOutCubic,
                ..
            }),
            ..
        }
    ));

    runtime
        .set_binding("controls_visible", Value::Bool(true))
        .unwrap();
    let tree = runtime.view_tree().unwrap();
    assert!(matches!(
        tree.root.kind,
        ViewKind::IgnorePointer { ignoring: false }
    ));
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::Opacity { opacity: 1.0, .. }
    ));
}

#[test]
fn aspect_ratio_modifier_lowers_to_a_shared_layout_node() {
    let source = r#"
app ResponsivePreview {
  window { title: "Preview" size: 960, 640 min_size: 520, 400 }
  view { Text("Video preview").aspect_ratio(16.0 / 9.0) }
}
"#;
    let runtime = compile("aspect_ratio.ame", source).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        ViewKind::AspectRatio { ratio } if (ratio - 16.0 / 9.0).abs() < 0.0001
    ));
}

#[test]
fn tab_order_modifier_lowers_to_accessibility_metadata() {
    let source = r#"
app FocusOrderTest {
  window { title: "Focus order" size: 640, 480 min_size: 400, 300 }
  view {
    VStack(spacing: 0) {
      Button("Save", action: save).tab_order(3)
    }
  }
  action save;
}
"#;
    let runtime = compile("tab_order.ame", source).unwrap();
    let tree = runtime.view_tree().unwrap();
    assert_eq!(
        tree.root.children[0]
            .accessibility
            .as_ref()
            .unwrap()
            .tab_order,
        Some(3)
    );
}

#[test]
fn focus_policy_modifier_lowers_to_accessibility_metadata() {
    let source = r#"
app FocusPolicyTest {
  window { title: "Focus policy" size: 640, 480 min_size: 400, 300 }
  view {
    VStack(spacing: 0) {
      Button("Pointer only", action: activate).focus_policy(click_only)
    }
  }
  action activate;
}
"#;
    let runtime = compile("focus_policy.ame", source).unwrap();
    let tree = runtime.view_tree().unwrap();
    assert_eq!(
        tree.root.children[0]
            .accessibility
            .as_ref()
            .unwrap()
            .focus_policy,
        Some(crate::view::FocusPolicy::ClickOnly)
    );
}

#[test]
fn frame_dimension_animation_is_preserved_in_the_view_tree() {
    let source = r#"
app AnimatedFrameTest {
  window { title: "Animated frame" size: 640, 480 min_size: 400, 300 }
  bind panel_width: Int = 180;
  view {
    Text("Inspector")
      .frame(width: panel_width, height: 64)
      .animate(duration_ms: 240, easing: ease_out_cubic)
  }
}
"#;
    let mut runtime = compile("animated_frame.ame", source).unwrap();
    let read_frame = |runtime: &AmeRuntime| match runtime.view_tree().unwrap().root.kind {
        ViewKind::Frame {
            width,
            height,
            animation,
        } => (width, height, animation),
        _ => panic!("expected animated Frame"),
    };

    assert_eq!(
        read_frame(&runtime),
        (
            Some(180),
            Some(64),
            Some(AnimationSpec::new(240, Easing::EaseOutCubic))
        )
    );
    runtime.set_binding("panel_width", Value::Int(240)).unwrap();
    assert_eq!(read_frame(&runtime).0, Some(240));
}

#[test]
fn ame_spacing_expressions_use_theme_density_and_overrides() {
    let source = r#"
app SpacingTokensTest {
  window { title: "Spacing tokens" size: 640, 480 min_size: 400, 300 }
  theme dark {
    density: compact;
    spacing_small: 10;
    spacing_large: 20;
  }
  view {
    VStack(spacing: Spacing(small)) {
      Grid(columns: 2, spacing: Spacing(small)) {
        Text("Spacing")
          .frame(width: Spacing(xlarge), height: Spacing(medium))
      }
      Wrap(item_spacing: Spacing(small), line_spacing: Spacing(large)) {
        Text("One") Text("Two")
      }
    }
  }
}
"#;
    let runtime = compile("spacing_tokens.ame", source).unwrap();
    let theme = crate::app::App::theme(&runtime);
    assert_eq!(theme.density, crate::theme::UiDensity::Compact);
    assert_eq!(theme.spacing.small, 10.0);
    let tree = runtime.view_tree().unwrap();
    assert!(matches!(
        tree.root.kind,
        ViewKind::Stack { spacing: 10, .. }
    ));
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::Grid { spacing: 10, .. }
    ));
    assert!(matches!(
        tree.root.children[0].children[0].kind,
        ViewKind::Frame {
            width: Some(20),
            height: Some(10),
            ..
        }
    ));
    assert!(matches!(
        tree.root.children[1].kind,
        ViewKind::Wrap {
            item_spacing: 10,
            line_spacing: 20
        }
    ));
}

#[test]
fn ame_reduced_motion_preference_is_exposed_to_the_app_host() {
    let source = r#"
app ReducedMotion {
  window { title: "Motion" size: 800, 600 min_size: 400, 300 }
  accessibility { reduced_motion: true }
  view { Text("Panel").padding(8).animate(preset: transition) }
}
"#;
    let runtime = compile("reduced_motion.ame", source).unwrap();
    assert!(App::prefers_reduced_motion(&runtime));
}

#[test]
fn ame_high_contrast_policy_updates_the_runtime_theme() {
    let source = r#"
app HighContrast {
  window { title: "Contrast" size: 800, 600 min_size: 400, 300 }
  theme dark;
  accessibility { high_contrast: true }
  view { Text("Readable") }
}
"#;
    let runtime = compile("high_contrast.ame", source).unwrap();
    let theme = App::theme(&runtime);
    let text = theme.text.to_rgba8();
    assert!(
        (text.r == 0 && text.g == 0 && text.b == 0)
            || (text.r == 255 && text.g == 255 && text.b == 255)
    );
}

#[test]
fn ame_alignment_lowers_to_the_shared_alignment_node() {
    let source = r#"
app AlignedPane {
  window { title: "Aligned" size: 640, 480 min_size: 400, 300 }
  view {
    HStack(spacing: 12) {
      Text("List")
      Align(start) { Card { Text("Details") } }
    }
  }
}
"#;
    let tree = compile("alignment.ame", source)
        .unwrap()
        .view_tree()
        .unwrap();
    fn has_start_alignment(node: &crate::view::ViewNode) -> bool {
        matches!(
            node.kind,
            crate::view::ViewKind::Aligned {
                alignment: CrossAlignment::Start
            }
        ) || node.children.iter().any(has_start_alignment)
    }
    assert!(has_start_alignment(&tree.root));
}

#[test]
fn managed_overlay_options_reach_the_runtime_tree_and_declared_dismiss_action() {
    let source = r#"
app OverlayBehavior {
  window { title: "Overlay" size: 640, 480 min_size: 400, 300 }
  state confirm_dialog: Bool = true;
  action close_dialog { confirm_dialog = false; }
  view {
    ManagedOverlay(confirm_dialog, modal: false, escape_dismiss: false,
      focus_return: true, dismiss_action: close_dialog) {
      base: Button("Background", action: close_dialog)
      overlay: Card { Text("Dialog") }
    }
  }
}
"#;
    let mut runtime = compile("managed-overlay.ame", source).unwrap();
    let tree = runtime.view_tree().unwrap();
    fn find_overlay(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(node.kind, ViewKind::Overlay { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_overlay)
    }
    let overlay = find_overlay(&tree.root).unwrap();
    assert!(matches!(
        overlay.children.get(1).map(|node| &node.kind),
        Some(ViewKind::Center)
    ));
    assert!(matches!(
        overlay.kind,
        ViewKind::Overlay {
            modal: false,
            escape_dismiss: false,
            focus_return: true,
            dismiss_action_id: Some(ref action),
        } if action == "close_dialog"
    ));
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: overlay.id,
            action_id: "close_dialog".to_owned(),
            value: None,
        },
    );
    assert_eq!(runtime.state("confirm_dialog"), Some(&Value::Bool(false)));
}

#[test]
fn managed_overlay_dismisses_its_local_bool_state_when_no_action_is_given() {
    let source = r#"
app LocalOverlayDismiss {
  window { title: "Overlay" size: 640, 480 min_size: 400, 300 }
  state dialog_open: Bool = true;
  view {
    ManagedOverlay(dialog_open) {
      base: Text("Background")
      overlay: Card { Text("Dialog") }
    }
  }
}
"#;
    let mut runtime = compile("managed-overlay-dismiss.ame", source).unwrap();
    let tree = runtime.view_tree().unwrap();
    fn find_overlay(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(node.kind, ViewKind::Overlay { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_overlay)
    }
    let overlay = find_overlay(&tree.root).unwrap();
    let action = tree.overlay_dismiss_action_id(overlay.id).unwrap();
    assert_eq!(action, "__ame_managed_overlay_dismiss__dialog_open");
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: overlay.id,
            action_id: action.to_owned(),
            value: None,
        },
    );
    assert_eq!(runtime.state("dialog_open"), Some(&Value::Bool(false)));
}

#[test]
fn ame_grid_is_a_typed_shared_layout_container() {
    let source = r#"
app WorkspaceGrid {
  window { title: "Grid" size: 640, 480 min_size: 400, 300 }
  view {
    Grid(columns: 2, spacing: 12) {
      Card { Text("One") }
      Card { Text("Two") }
      Card { Text("Three") }
    }
  }
}
"#;
    let tree = compile("grid.ame", source).unwrap().view_tree().unwrap();
    assert!(matches!(
        tree.root.kind,
        crate::view::ViewKind::Grid {
            columns: 2,
            spacing: 12
        }
    ));
    assert_eq!(tree.root.children.len(), 3);
    assert!(
        compile(
            "invalid-grid.ame",
            &source.replace("columns: 2", "columns: 0")
        )
        .is_err()
    );
}

#[test]
fn ame_portal_syntax_builds_a_named_window_level_layer() {
    let source = r#"
app PortalDemo {
  window { title: "Portal" size: 640, 480 min_size: 320, 240 }
  view {
    VStack(spacing: 8) {
      PortalAnchor("search") { Text("Search") }
      Portal("search", placement: below) { Card { Text("Suggestions") } }
    }
  }
}
"#;
    let tree = compile("portal.ame", source).unwrap().view_tree().unwrap();
    let mut pending = vec![&tree.root];
    let mut anchor = false;
    let mut portal = false;
    while let Some(node) = pending.pop() {
        match &node.kind {
            crate::view::ViewKind::PortalAnchor { anchor_id } => {
                anchor = anchor_id == "search";
            }
            crate::view::ViewKind::Portal {
                anchor_id,
                placement: crate::view::PortalPlacement::Below,
            } => portal = anchor_id == "search",
            _ => {}
        }
        pending.extend(node.children.iter());
    }
    assert!(anchor);
    assert!(portal);
}

#[test]
fn ame_adaptive_grid_lowers_to_the_shared_responsive_layout_node() {
    let source = r#"
app ResponsiveLibrary {
  window { title: "Responsive" size: 1000, 700 min_size: 400, 300 }
  theme dark { spacing_small: 10; }
  view {
    AdaptiveGrid(min_item_width: 180, max_columns: 8, spacing: Spacing(small), max_item_width: 220) {
      Card { Text("One") }
      Card { Text("Two") }
      Card { Text("Three") }
    }
  }
}
"#;
    let tree = compile("adaptive-grid.ame", source)
        .unwrap()
        .view_tree()
        .unwrap();
    assert!(matches!(
        tree.root.kind,
        crate::view::ViewKind::AdaptiveGrid {
            min_item_width: 180,
            max_item_width: Some(220),
            max_columns: 8,
            spacing: 10
        }
    ));
    assert_eq!(tree.root.children.len(), 3);
    assert!(
        compile(
            "invalid-adaptive-grid.ame",
            &source.replace("max_columns: 8", "max_columns: 0")
        )
        .is_err()
    );
    assert!(
        compile(
            "invalid-adaptive-grid-width.ame",
            &source.replace("max_item_width: 220", "max_item_width: 160")
        )
        .is_err()
    );
}

#[test]
fn adaptive_grid_keeps_windowed_foreach_lazy_and_primes_full_visible_rows() {
    let source = r#"
app ResponsiveRows {
  window { title: "Responsive" size: 1000, 700 min_size: 400, 300 }
  theme dark { spacing_small: 13; }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view {
    AdaptiveGrid(min_item_width: 180, max_columns: 8, spacing: Spacing(small), max_item_width: 220) {
      ForEach(rows, row, key: id, height: 200, row_height: 100, overscan: 1) {
        Card { Text(row.label) }
      }
    }
  }
}
"#;
    let mut runtime = compile("adaptive-virtual-grid.ame", source).unwrap();
    runtime
        .set_binding(
            "rows",
            Value::List(
                (0..500)
                    .map(|id| {
                        Value::Record(BTreeMap::from([
                            ("id".to_owned(), Value::Int(id)),
                            ("label".to_owned(), Value::String(format!("Row {id}"))),
                        ]))
                    })
                    .collect(),
            ),
        )
        .unwrap();

    let tree = runtime.view_tree().unwrap();
    assert!(matches!(
        tree.root.kind,
        ViewKind::VirtualList {
            grid: Some(crate::view::AdaptiveGridSpec {
                min_item_width: 180,
                max_item_width: Some(220),
                max_columns: 8,
                spacing: 13
            }),
            total_count: 500,
            start_index: 0,
            ..
        }
    ));
    // Five columns fit the 1000px viewport. Prime two visible rows and one
    // overscan row so the first painted frame has no missing grid cells.
    assert_eq!(tree.root.children.len(), 15);
    assert!(tree.root.children.len() < 500);
}

#[test]
fn counter_compiles_dispatches_and_rebuilds_a_shared_tree() {
    let mut runtime = compile("counter.ame", COUNTER).unwrap();
    assert_eq!(runtime.app_name, "Counter");
    assert_eq!(runtime.window.width, 960.0);
    assert_eq!(runtime.window.min_width, 520.0);
    assert_eq!(runtime.state("count"), Some(&Value::Int(0)));
    let before = runtime.view_tree().unwrap();
    let before_json = serde_json::to_value(&before).unwrap();
    assert!(before_json.to_string().contains("Count: 0"));
    assert!(before_json.to_string().contains("increment"));

    runtime.invoke_action("increment").unwrap();
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
    let after_json = serde_json::to_value(runtime.view_tree().unwrap()).unwrap();
    assert!(after_json.to_string().contains("Count: 1"));
}

#[test]
fn runtime_exposes_repaint_flash_setting_to_preview_host() {
    let source = r#"
app RepaintPreview {
  window { title: "Repaint" size: 320, 240 min_size: 160, 120 }
  view { Text("Preview") }
}
"#;
    let mut runtime = compile("repaint_preview.ame", source).unwrap();
    assert!(!crate::app::App::show_repaint_flash_overlay(&runtime));
    runtime.set_repaint_flash_output(true);
    assert!(crate::app::App::show_repaint_flash_overlay(&runtime));
}

#[test]
fn rebinding_task_result_fields_ignores_a_late_previous_result() {
    let source = r#"
app LatestTaskResultDemo {
  window { title: "Latest task result" size: 640, 480 min_size: 320, 240 }
  bind status: String = "loading";
  bind result: String = "";
  view {
    Async(status) {
      loading: Text("Loading")
      error: Text("Failed")
      content: Text(result)
    }
  }
}
"#;
    let mut runtime = compile("latest_task_result.ame", source).unwrap();
    let manager = crate::task::TaskManager::with_max_concurrency(2);
    crate::app::App::on_task_manager_ready(&mut runtime, manager.clone());
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let previous = manager.spawn("Previous search", move |_| {
        started_tx.send(()).unwrap();
        release_rx.recv().unwrap();
        Ok("stale result".to_owned())
    });
    let previous_id = previous.id();
    started_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("previous request should begin");
    runtime
        .bind_task_result("status", "result", None, None, previous, Value::String)
        .unwrap();

    let current = manager.spawn("Current search", |_| Ok("current result".to_owned()));
    let current_id = current.id();
    runtime
        .bind_task_result("status", "result", None, None, current, Value::String)
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while manager
        .snapshot_by_id(current_id.get())
        .is_none_or(|snapshot| !snapshot.status.is_finished())
        && std::time::Instant::now() < deadline
    {
        thread::yield_now();
    }
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::TaskUpdated {
            task_id: current_id.get(),
        },
    );
    assert_eq!(
        runtime.state("result"),
        Some(&Value::String("current result".into()))
    );

    release_tx.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while manager
        .snapshot_by_id(previous_id.get())
        .is_none_or(|snapshot| !snapshot.status.is_finished())
        && std::time::Instant::now() < deadline
    {
        thread::yield_now();
    }
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::TaskUpdated {
            task_id: previous_id.get(),
        },
    );
    assert_eq!(
        runtime.state("result"),
        Some(&Value::String("current result".into()))
    );
}

#[test]
fn localization_resolves_current_locale_and_falls_back_to_default() {
    let source = include_str!("../../examples/localized_settings.ame");
    let mut runtime = compile("localized_settings.ame", source).unwrap();

    let english = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(english.contains("Language settings"));
    assert!(english.contains("Hello, Ame"));
    assert!(english.contains("Search settings…"));

    runtime
        .set_binding("locale", Value::String("ja".to_owned()))
        .unwrap();
    let japanese = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(japanese.contains("言語設定"));
    assert!(japanese.contains("こんにちは、Ameさん"));
    assert!(japanese.contains("設定を検索…"));
    assert!(japanese.contains("変更を保存"));

    runtime
        .set_binding("locale", Value::String("fr".to_owned()))
        .unwrap();
    let fallback = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(fallback.contains("Language settings"));
    assert!(fallback.contains("Save changes"));

    let missing_fallback_key = source.replace("save: \"Save changes\";", "");
    assert!(
        compile("missing_translation.ame", &missing_fallback_key)
            .unwrap_err()
            .message
            .contains("missing from the fallback locale")
    );
}

#[test]
fn capability_sample_compiles_to_shared_scroll_text_area_and_svg_nodes() {
    let source = include_str!("../../examples/ame_capabilities.ame");
    let runtime = compile("ame_capabilities.ame", source).unwrap();
    let json = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(json.contains("scroll_view"));
    assert!(json.contains("text_area"));
    assert!(json.contains("<svg"));
    assert!(json.contains("Documentation"));
    assert!(json.contains("One UI language. Native desktop runtime."));
}

#[test]
fn dock_space_closes_and_reopens_registered_panels_through_runtime_actions() {
    let source = r#"
app DockPanelLifecycle {
  window { title: "Dock" size: 640, 480 min_size: 400, 300 }
  state workspace: String = "";
  action workspace_changed {}
  view {
    DockSpace(layout: workspace, action: workspace_changed,
      initial: DockTabs(id: "tabs", active: "scene") { DockTab("scene") }) {
      DockPanel("scene", "Scene") { Text("Scene view") }
      DockPanel("tools", "Tools") { Text("Tools view") }
    }
  }
}
"#;
    let mut runtime = compile("dock_panel_lifecycle.ame", source).unwrap();
    let initial = runtime.view_tree().unwrap();

    fn find_reopen_selector(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, ViewKind::Select { options, .. }
            if options.iter().any(|option| option.id == "tools"))
        {
            return Some(node.id);
        }
        node.children.iter().find_map(find_reopen_selector)
    }
    let selector = find_reopen_selector(&initial.root).expect("closed panel selector is present");
    let action_id = initial.select_action_id(selector).unwrap().to_owned();
    assert_eq!(
        action_id,
        "__ame_dock__workspace|workspace_changed|open|tabs"
    );
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: selector,
            action_id,
            value: Some(ActionValue::Text("tools".into())),
        },
    );
    let Value::String(opened) = runtime.state("workspace").unwrap().clone() else {
        panic!("workspace binding stays serialized as a string");
    };
    let layout = crate::docking::DockLayout::from_json(&opened).unwrap();
    assert!(
        matches!(layout.root(), crate::docking::DockNode::Tabs { panels, active, .. }
        if panels == &["scene", "tools"] && active == "tools")
    );
    let changed = runtime
        .take_pending_event()
        .expect("workspace change is emitted");
    assert_eq!(changed.name, "workspace_changed");
    assert_eq!(changed.value, Some(ActionValue::Text(opened)));

    let opened_tree = runtime.view_tree().unwrap();
    fn find_close_button(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, ViewKind::Button { label, action_value: Some(panel), .. }
            if label == "×" && panel == "tools")
        {
            return Some(node.id);
        }
        node.children.iter().find_map(find_close_button)
    }
    let close = find_close_button(&opened_tree.root).expect("open panel has a close button");
    let close_action = opened_tree.button_action_id(close).unwrap().to_owned();
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: close,
            action_id: close_action,
            value: Some(ActionValue::Text("tools".into())),
        },
    );
    let Value::String(closed) = runtime.state("workspace").unwrap().clone() else {
        panic!("workspace binding stays serialized as a string");
    };
    let layout = crate::docking::DockLayout::from_json(&closed).unwrap();
    assert!(
        matches!(layout.root(), crate::docking::DockNode::Tabs { panels, active, .. }
        if panels == &["scene"] && active == "scene")
    );
}

#[test]
fn keyed_records_retain_row_identity_after_reorder_and_actions_carry_the_key_path() {
    let source = include_str!("../../examples/ame_keyed_catalog.ame");
    let mut runtime = compile("ame_keyed_catalog.ame", source).unwrap();
    let original = runtime.view_tree().unwrap();
    fn inspect_button(tree: &ViewTree, node: &crate::view::ViewNode) -> Option<NodePath> {
        if tree.button_action_id(node.id) == Some("inspect_entry") {
            return Some(node.identity.clone());
        }
        node.children
            .iter()
            .find_map(|child| inspect_button(tree, child))
    }
    let first_identity = inspect_button(&original, &original.root).unwrap();
    assert!(first_identity.segments.iter().any(|segment| {
        *segment == crate::view::NodePathSegment::Key(StableKey::from(101_i32))
    }));
    let button_node = find_button_node(&original, "inspect_entry").unwrap();
    let action_event = crate::event::AmeEvent::ActionInvoked {
        target: button_node.id,
        action_id: "inspect_entry".to_owned(),
        value: None,
    };
    crate::app::App::on_event(&mut runtime, &action_event);
    assert_eq!(
        runtime.take_pending_event().unwrap().target,
        Some(first_identity.clone())
    );

    let checkbox = find_checkbox_node(&original, "enabled_changed").unwrap();
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: checkbox.id,
            action_id: "enabled_changed".to_owned(),
            value: Some(ActionValue::Checked(true)),
        },
    );
    let row_change = runtime.take_pending_event().unwrap();
    assert_eq!(row_change.value, Some(ActionValue::Checked(true)));
    assert!(row_change.target.unwrap().segments.iter().any(|segment| {
        *segment == crate::view::NodePathSegment::Key(StableKey::from(101_i32))
    }));

    let Value::List(mut rows) = runtime.state("entries").unwrap().clone() else {
        panic!("typed list binding")
    };
    rows.reverse();
    runtime
        .set_binding("entries", Value::List(rows.clone()))
        .unwrap();
    let reordered = runtime.view_tree().unwrap();
    let reordered_identity = find_button_path_for_key(&reordered, "inspect_entry", 101);
    assert_eq!(reordered_identity, first_identity);

    let Value::Record(first) = &mut rows[0] else {
        panic!("record row")
    };
    first.insert("id".to_owned(), Value::Int(205));
    runtime.set_binding("entries", Value::List(rows)).unwrap();
    assert!(
        runtime
            .view_tree()
            .unwrap_err()
            .message
            .contains("duplicate stable key")
    );
}

fn find_button_node<'a>(tree: &'a ViewTree, action: &str) -> Option<&'a crate::view::ViewNode> {
    fn walk<'a>(
        tree: &'a ViewTree,
        node: &'a crate::view::ViewNode,
        action: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        if tree.button_action_id(node.id) == Some(action) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action))
    }
    walk(tree, &tree.root, action)
}

fn find_button_path_for_key(tree: &ViewTree, action: &str, key: i64) -> NodePath {
    fn walk(
        tree: &ViewTree,
        node: &crate::view::ViewNode,
        action: &str,
        key: i64,
    ) -> Option<NodePath> {
        if tree.button_action_id(node.id) == Some(action)
            && node
                .identity
                .segments
                .iter()
                .any(|segment| *segment == crate::view::NodePathSegment::Key(StableKey::from(key)))
        {
            return Some(node.identity.clone());
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action, key))
    }
    walk(tree, &tree.root, action, key).unwrap()
}

fn find_checkbox_node<'a>(tree: &'a ViewTree, action: &str) -> Option<&'a crate::view::ViewNode> {
    fn walk<'a>(
        tree: &'a ViewTree,
        node: &'a crate::view::ViewNode,
        action: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        if tree.checkbox_action_id(node.id) == Some(action) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| walk(tree, child, action))
    }
    walk(tree, &tree.root, action)
}

#[test]
fn host_list_binding_rejects_records_that_do_not_match_declared_fields() {
    let source = include_str!("../../examples/ame_keyed_catalog.ame");
    let mut runtime = compile("ame_keyed_catalog.ame", source).unwrap();
    assert!(
        runtime
            .set_binding("entries", Value::List(vec![Value::Record(BTreeMap::new())]))
            .unwrap_err()
            .message
            .contains("List<CatalogEntry>")
    );
}

#[test]
fn typed_components_reuse_templates_and_follow_bound_state() {
    let source = r#"
app Components {
  window { title: "Components" size: 640, 480 min_size: 400, 300 }
  bind person: String = "Ame";
  component Greeting(name: String) {
    Card { Text("Hello, {name}!") }
  }
  view { Greeting(name: person) }
}
"#;
    let mut runtime = compile("components.ame", source).unwrap();
    let first = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(first.contains("Hello, Ame!"));
    runtime
        .set_binding("person", Value::String("日本語".to_owned()))
        .unwrap();
    let second = serde_json::to_string(&runtime.view_tree().unwrap()).unwrap();
    assert!(second.contains("Hello, 日本語!"));
}

#[test]
fn components_reject_bad_arguments_and_recursive_definitions() {
    let source = r#"
app Components {
  window { title: "Components" size: 640, 480 min_size: 400, 300 }
  bind title: String = "Title";
  component Heading(label: String) { Text("{label}") }
  view { Heading(label: true) }
}
"#;
    assert!(
        compile("component_type.ame", source)
            .unwrap_err()
            .message
            .contains("expects String, got Bool")
    );

    let recursive = source
            .replace("component Heading(label: String) { Text(\"{label}\") }", "component Heading(label: String) { Other(label: label) }\n  component Other(label: String) { Heading(label: label) }")
            .replace("Heading(label: true)", "Heading(label: title)");
    assert!(
        compile("component_recursion.ame", &recursive)
            .unwrap_err()
            .message
            .contains("recursive component")
    );
}

#[test]
fn text_area_uses_typed_host_change_events_and_rejects_wrong_binding_types() {
    let source = r#"
app Editor {
  window { title: "Editor" size: 640, 480 min_size: 400, 300 }
  bind body: String = "日本語";
  action body_changed;
  view { TextArea(body, "本文", 180, action: body_changed) }
}
"#;
    let mut runtime = compile("editor.ame", source).unwrap();
    runtime
        .invoke_action_with_value("body_changed", ActionValue::Text("更新済み".into()))
        .unwrap();
    assert_eq!(
        runtime.take_pending_event().unwrap().value,
        Some(ActionValue::Text("更新済み".into()))
    );
    assert!(
        serde_json::to_string(&runtime.view_tree().unwrap())
            .unwrap()
            .contains("日本語")
    );

    let invalid = source
        .replace("String =", "Bool =")
        .replace("= \"日本語\"", "= true");
    assert!(
        compile("editor.ame", &invalid)
            .unwrap_err()
            .message
            .contains("String value")
    );
}

#[test]
fn new_language_widgets_reject_unbounded_or_zero_dimensions() {
    let base = r#"
app InvalidSize {
  window { title: "Invalid" size: 640, 480 min_size: 400, 300 }
  bind value: String = "";
  action changed;
  view { CONTENT }
}
"#;
    let cases = [
        (
            "TextArea(value, \"\", 0, action: changed)",
            "TextArea height",
        ),
        ("ScrollView(20000) { Text(\"row\") }", "ScrollView height"),
        ("Svg(\"<svg/>\", 0, 10)", "Svg dimensions"),
    ];
    for (content, expected) in cases {
        let source = base.replace("CONTENT", content);
        let error = compile("invalid_size.ame", &source).unwrap_err();
        assert!(error.message.contains(expected), "{error}");
    }
}

#[test]
fn radio_group_language_control_uses_exclusive_selection_and_updates_binding() {
    let source = r#"
app RadioDemo {
  window { title: "Radio demo" size: 420, 240 min_size: 320, 180 }
  bind quality: String = "high";
  view {
    RadioGroup(bind: quality) {
      RadioOption("high", "High quality")
      RadioOption("low", "Low quality")
    }
  }
}
"#;
    let mut runtime = compile("radio_demo.ame", source).expect("RadioGroup parses and lowers");
    let tree = runtime.view_tree().expect("radio view tree builds");
    fn find_radio<'a>(
        node: &'a crate::view::ViewNode,
        key: &str,
    ) -> Option<&'a crate::view::ViewNode> {
        if matches!(&node.kind, ViewKind::RadioButton { key: candidate, .. } if candidate == key) {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| find_radio(child, key))
    }
    let radio = find_radio(&tree.root, "low").expect("second option becomes a radio node");
    let action_id = tree.radio_button_action_id(radio.id).unwrap().to_owned();
    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::ActionInvoked {
            target: radio.id,
            action_id,
            value: Some(ActionValue::Selection {
                group: "ame.radio.quality".to_owned(),
                key: "low".to_owned(),
                mode: crate::event::SelectionMode::Replace,
                anchor_key: None,
            }),
        },
    );
    assert_eq!(
        runtime.state("quality"),
        Some(&Value::String("low".to_owned()))
    );
    let updated = runtime
        .view_tree()
        .expect("binding invalidates the view tree");
    assert!(
        find_radio(&updated.root, "low")
            .is_some_and(|node| matches!(&node.kind, ViewKind::RadioButton { selected: true, .. }))
    );
}

#[test]
fn language_context_menu_supports_separators_and_nested_submenus() {
    let source = r#"
app MenuDemo {
  window { title: "Menu demo" size: 420, 240 min_size: 320, 180 }
  action copy_item;
  action rename_item;
  action delete_item;
  view {
    Text("Target").context_menu() {
      Item("Copy", action: copy_item)
      Separator
      Submenu("Edit") {
        Item("Rename", action: rename_item)
        Submenu("More") {
          Item("Delete", action: delete_item)
        }
      }
    }
  }
}
"#;
    let runtime = compile("nested_menu.ame", source).expect("nested menu parses and lowers");
    let tree = runtime.view_tree().expect("nested context menu builds");
    fn find_menu(node: &crate::view::ViewNode) -> Option<&[crate::view::ContextMenuItem]> {
        if let ViewKind::ContextMenu { items } = &node.kind {
            return Some(items);
        }
        node.children.iter().find_map(find_menu)
    }
    let items = find_menu(&tree.root).expect("context menu appears in the view tree");
    assert_eq!(items.len(), 3);
    assert!(items[1].is_separator);
    assert_eq!(items[2].children[0].action_id, "rename_item");
    assert_eq!(items[2].children[1].children[0].action_id, "delete_item");
}

#[test]
fn declared_theme_selects_the_semantic_palette() {
    let source = COUNTER.replace("app Counter {", "app Counter {\n  theme dark;");
    let runtime = compile("dark.ame", &source).unwrap();
    assert_eq!(
        crate::app::App::theme(&runtime),
        crate::theme::Theme::dark()
    );
}

#[test]
fn system_theme_tracks_native_appearance_changes() {
    let source = COUNTER.replace("app Counter {", "app Counter {\n  theme system;");
    let mut runtime = compile("system_theme.ame", &source).unwrap();
    assert_eq!(
        crate::app::App::theme(&runtime),
        crate::theme::Theme::light()
    );

    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::SystemThemeChanged { dark: true },
    );
    assert_eq!(
        crate::app::App::theme(&runtime),
        crate::theme::Theme::dark()
    );

    crate::app::App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::SystemThemeChanged { dark: false },
    );
    assert_eq!(
        crate::app::App::theme(&runtime),
        crate::theme::Theme::light()
    );
}

#[test]
fn declared_typography_tokens_update_the_runtime_theme() {
    let source = COUNTER.replace(
            "app Counter {",
            "app Counter {\n  theme dark { body_size: 15; input_size: 20; title_size: 30; caption_size: 11; button_small_size: 10; button_regular_size: 15; button_large_size: 18; }",
        );
    let runtime = compile("typography.ame", &source).unwrap();
    let theme = crate::app::App::theme(&runtime);
    assert_eq!(
        theme.typography,
        crate::theme::TypographyTokens {
            body_size: 15,
            input_size: 20,
            title_size: 30,
            caption_size: 11,
            button_small_size: 10,
            button_regular_size: 15,
            button_large_size: 18,
        }
    );

    let invalid = source.replace("body_size: 15", "body_size: 6");
    assert!(
        compile("invalid_typography.ame", &invalid)
            .unwrap_err()
            .message
            .contains("body_size` must be between 8 and 48")
    );
    let invalid_input = source.replace("input_size: 20", "input_size: 6");
    assert!(
        compile("invalid_input_typography.ame", &invalid_input)
            .unwrap_err()
            .message
            .contains("input_size` must be between 8 and 48")
    );
}

#[test]
fn declared_panel_padding_tokens_update_runtime_theme() {
    let source = COUNTER.replace(
        "app Counter {",
        "app Counter {\n  theme dark { panel_padding_x: 28; panel_padding_y: 14; }",
    );
    let runtime = compile("panel_padding.ame", &source).unwrap();
    let theme = crate::app::App::theme(&runtime);
    assert_eq!(theme.panel_padding_x, 28.0);
    assert_eq!(theme.panel_padding_y, 14.0);

    let invalid = source.replace("panel_padding_x: 28", "panel_padding_x: 513");
    assert!(
        compile("invalid_panel_padding.ame", &invalid)
            .unwrap_err()
            .message
            .contains("panel padding must be 0–512")
    );
}

#[test]
fn declared_motion_scale_updates_runtime_theme_and_rejects_out_of_range_values() {
    let source = COUNTER.replace(
        "app Counter {",
        "app Counter {\n  theme dark { motion_scale: 1.75; }",
    );
    let runtime = compile("motion_scale.ame", &source).unwrap();
    assert_eq!(crate::app::App::theme(&runtime).motion_scale, 1.75);

    let invalid = source.replace("1.75", "4.5");
    let error = compile("invalid_motion_scale.ame", &invalid).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("motion_scale must be between 0.25 and 4.0")
    );
}

#[test]
fn inline_button_body_gets_a_private_compiler_owned_action_key() {
    let source = COUNTER
        .replace("state count: Int = 0;", "state count = 0;")
        .replace(
            "Button(\"Add\", action: increment)",
            "Button(\"Add\") { count += 1; }",
        )
        .replace("  action increment {\n    count = count + 1;\n  }\n", "");
    let mut runtime = compile("inline.ame", &source).unwrap();
    let tree = runtime.view_tree().unwrap();
    let action = tree
        .button_action_id(tree.root.children[2].id)
        .expect("inline button action is lowered")
        .to_owned();
    assert!(action.starts_with("__ame_inline_"));

    runtime.invoke_action(&action).unwrap();
    assert_eq!(runtime.state("count"), Some(&Value::Int(1)));
    assert!(
        serde_json::to_string(&runtime.view_tree().unwrap())
            .unwrap()
            .contains("Count: 1")
    );
}

#[test]
fn inline_action_namespace_is_reserved_from_user_declarations() {
    let source = COUNTER.replace("action increment", "action __ame_inline_0");
    let error = compile("reserved.ame", &source).unwrap_err();
    assert!(error.message.contains("are reserved"));
}

#[test]
fn type_errors_have_source_locations_and_do_not_partially_run() {
    let bad = COUNTER.replace("count = count + 1;", "count = true;");
    let error = compile("broken.ame", &bad).unwrap_err();
    assert_eq!(error.source, "broken.ame");
    assert!(error.line > 1 && error.column > 1);
    assert!(error.message.contains("cannot assign Bool to Int"));
}

#[test]
fn unknown_template_names_and_button_actions_are_rejected() {
    let bad_template = COUNTER.replace("{count}", "{missing}");
    assert!(
        compile("template.ame", &bad_template)
            .unwrap_err()
            .message
            .contains("unknown state `missing`")
    );
    let bad_action = COUNTER.replace("action: increment", "action: missing");
    assert!(
        compile("action.ame", &bad_action)
            .unwrap_err()
            .message
            .contains("unknown action `missing`")
    );
}

#[test]
fn action_updates_are_atomic_on_integer_overflow() {
    let source = COUNTER.replace("count: Int = 0", "count: Int = 9223372036854775807");
    let mut runtime = compile("overflow.ame", &source).unwrap();
    assert!(runtime.invoke_action("increment").is_err());
    assert_eq!(runtime.state("count"), Some(&Value::Int(i64::MAX)));
}

#[test]
fn binding_type_mismatch_diagnostics_report_exact_declaration_line() {
    let source = r#"
app TestApp {
  window {
    title: "Test"
    size: 960, 640
    min_size: 400, 300
  }
  bind active_flag: Bool = true;
  view {
    VStack(spacing: 8) {
      Button("Toggle", action: toggle)
    }
  }
  action toggle {
  }
}
"#;
    let mut runtime = compile("test_binding.ame", source).unwrap();
    let err = runtime
        .set_binding("active_flag", Value::String("not_a_bool".into()))
        .unwrap_err();
    assert_eq!(
        err.line, 8,
        "Expected error on declaration line 8 of active_flag"
    );
    assert!(err.message.contains("expects Bool, got String"));
}
