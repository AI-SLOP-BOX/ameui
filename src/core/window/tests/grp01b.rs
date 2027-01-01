use super::*;

/// REQ-500 pin: hostile clipboard contents must be clamped and diagnosed at
/// the actual paste site. Removing the clamp in `handle_clipboard_shortcut`
/// fails this test twice: the diagnostic is no longer emitted, and the
/// character cap assertion fails if the defense-in-depth clamp is also gone.
#[test]
fn oversized_paste_is_clamped_and_diagnosed_without_growing_the_field() {
    let context = StateContext::default();
    let value = context.state(String::new());
    let callback = value.clone();
    let built = View::TextField(
        crate::view::TextFieldView::new(value.get(), "Note")
            .on_change(move |text| callback.set(text)),
    )
    .build()
    .expect("view builds");
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.actions = built.actions;
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 360,
                height: 160,
            },
            &mut context.view_state_store(),
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("field draws");
    assert!(app.widgets.move_focus(false));
    let primary =
        if crate::platform::DesktopPlatform::current() == crate::platform::DesktopPlatform::MacOs {
            KeyModifiers {
                super_key: true,
                ..Default::default()
            }
        } else {
            KeyModifiers {
                control: true,
                ..Default::default()
            }
        };

    // Case 1: too many scalars, well inside the byte budget.
    let by_chars = "x".repeat(crate::cap_policy::MAX_PASTE_CHARS + 5_000);
    app.clipboard = Some(Box::new(MemoryClipboard {
        text: Some(by_chars),
        ..Default::default()
    }));
    assert!(app.handle_clipboard_shortcut("v", primary));
    assert_eq!(
        value.get().chars().count(),
        crate::cap_policy::MAX_PASTE_CHARS,
        "paste must stop at the character cap"
    );

    // Case 2: few enough scalars but too many bytes (4-byte UTF-8 scalars),
    // which must stop on a character boundary with no partial code point.
    // The cursor is at the end after case 1, so the new text is appended.
    let by_bytes = "😀".repeat(crate::cap_policy::MAX_PASTE_BYTES / 4 + 64);
    app.clipboard = Some(Box::new(MemoryClipboard {
        text: Some(by_bytes.clone()),
        ..Default::default()
    }));
    assert!(app.handle_clipboard_shortcut("v", primary));
    let pasted = value.get();
    let appended = &pasted[crate::cap_policy::MAX_PASTE_CHARS..];
    assert_eq!(appended.len(), crate::cap_policy::MAX_PASTE_BYTES);
    assert_eq!(
        appended,
        &by_bytes[..crate::cap_policy::MAX_PASTE_BYTES],
        "no truncated UTF-8 scalar"
    );
    assert_eq!(
        appended.chars().count(),
        crate::cap_policy::MAX_PASTE_BYTES / 4
    );

    let diagnostics = app
        .app
        .events
        .iter()
        .filter(|event| {
            matches!(
                event,
                AmeEvent::ClipboardFailed {
                    operation: ClipboardOperation::Paste,
                    message,
                } if message.contains("safety cap")
            )
        })
        .count();
    assert_eq!(
        diagnostics, 2,
        "each over-limit paste must emit a diagnostic; got {:?}",
        app.app.events
    );
}

#[test]
fn keyboard_checkbox_activation_updates_state_and_emits_named_actions() {
    let context = StateContext::default();
    let enabled = context.state(false);
    let callback = enabled.clone();
    let built = View::Checkbox(
        CheckboxView::new("Sync", false)
            .action_id("settings.sync.changed")
            .on_toggle(move |checked| callback.set(checked)),
    )
    .build()
    .expect("view builds");
    let id = built.tree.root.id;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.actions = built.actions;
    let mut states = context.view_state_store();
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 360,
                height: 160,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("checkbox view draws");
    assert!(app.widgets.move_focus(false));
    assert_eq!(app.widgets.focused_button_id(), Some(id));

    assert!(!app.activate_focused_control_for_key("Named(Space)", true, true, false));
    assert!(!app.activate_focused_control_for_key("Named(Space)", true, false, true));
    assert!(!app.activate_focused_control_for_key("Named(Enter)", false, false, false));
    assert!(!enabled.get());

    assert!(app.activate_focused_control_for_key("Named(Space)", true, false, false));
    assert!(enabled.get());

    let callback = enabled.clone();
    let rebuilt = View::Checkbox(
        CheckboxView::new("Sync", enabled.get())
            .action_id("settings.sync.changed")
            .on_toggle(move |checked| callback.set(checked)),
    )
    .build()
    .expect("updated checkbox view builds");
    app.last_view_tree = Some(Arc::new(rebuilt.tree.clone()));
    app.actions = rebuilt.actions;
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &rebuilt.tree,
            crate::app::Viewport {
                width: 360,
                height: 160,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("updated checkbox view draws");
    assert!(app.activate_focused_control_for_key("Named(Enter)", true, false, false));
    assert!(!enabled.get());

    assert!(app.app.events.contains(&AmeEvent::CheckboxChanged {
        target: id,
        checked: true,
    }));
    assert!(app.app.events.contains(&AmeEvent::CheckboxChanged {
        target: id,
        checked: false,
    }));
    assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
        target: id,
        action_id: "settings.sync.changed".to_owned(),
        value: Some(event::ActionValue::Checked(true)),
    }));
    assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
        target: id,
        action_id: "settings.sync.changed".to_owned(),
        value: Some(event::ActionValue::Checked(false)),
    }));
}

#[test]
fn enter_activates_a_focused_button_and_reports_its_named_action() {
    let context = StateContext::default();
    let saved = context.state(false);
    let callback = saved.clone();
    let built = View::Button(
        ButtonView::new("Save")
            .action_id("document.save")
            .on_press(move |_| callback.set(true)),
    )
    .build()
    .expect("button view builds");
    let id = built.tree.root.id;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.actions = built.actions;
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 360,
                height: 160,
            },
            &mut context.view_state_store(),
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("button view draws");
    assert!(app.widgets.move_focus(false));

    assert!(app.activate_focused_control_for_key("Named(Enter)", true, false, false));
    assert!(app.activate_focused_control_for_key("Named(Space)", true, false, false));
    assert!(app.widgets.release_focused_button());
    assert!(saved.get());
    assert!(app.app.events.contains(&AmeEvent::ButtonClicked(id)));
    assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
        target: id,
        action_id: "document.save".to_owned(),
        value: None,
    }));
}

#[test]
fn canvas_scroll_is_delivered_in_slot_local_logical_coordinates() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasScrollApp {
            events: Vec::new(),
            consume: true,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    app.pointer_position = Some((f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0));

    assert!(app.dispatch_canvas_scroll(&AmeEvent::Scroll {
        delta_x: 2.0,
        delta_y: -36.0,
    }));
    assert_eq!(
        app.app.events,
        [crate::app::CanvasScrollEvent {
            x: 17.0,
            y: 23.0,
            delta_x: 2.0,
            delta_y: -36.0,
            modifiers: KeyModifiers::default(),
        }]
    );
}

#[test]
fn canvas_scroll_outside_any_slot_is_not_delivered() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasScrollApp {
            events: Vec::new(),
            consume: true,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    lay_out_single_canvas(&mut app, "scene");
    app.pointer_position = Some((0.0, 0.0));

    assert!(
        !app.dispatch_canvas_scroll(&AmeEvent::Scroll {
            delta_x: 0.0,
            delta_y: 10.0,
        }),
        "the wheel outside every canvas must keep scrolling widgets"
    );
    assert!(app.app.events.is_empty());
}

#[test]
fn canvas_gesture_is_delivered_in_slot_local_logical_coordinates() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasGestureApp {
            events: Vec::new(),
            consume: true,
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    app.pointer_position = Some((f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0));

    assert!(app.dispatch_canvas_gesture(&AmeEvent::Pan {
        delta_x: 12.0,
        delta_y: -7.0,
        phase: crate::event::TouchPhase::Moved,
    }));
    assert_eq!(
        app.app.events,
        [crate::app::CanvasGestureEvent {
            x: 17.0,
            y: 23.0,
            gesture: crate::app::CanvasGestureKind::Pan {
                delta_x: 12.0,
                delta_y: -7.0,
                phase: crate::event::TouchPhase::Moved,
            },
            modifiers: KeyModifiers::default(),
        }]
    );
}

#[test]
fn canvas_pointer_focus_routes_keys_and_clears_when_clicking_outside() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasKeyboardApp {
            keys: Vec::new(),
            focus: Vec::new(),
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    let (x, y) = (f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0);
    assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x,
        y,
    }));
    assert!(app.dispatch_canvas_key(&AmeEvent::Key {
        key: "a".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers::default(),
    }));
    assert_eq!(app.app.keys.len(), 1);
    assert_eq!(app.app.focus, [true]);
    assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
        button: crate::event::PointerButton::Primary,
        x,
        y,
    }));

    assert!(!app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x: 301.0,
        y: 201.0,
    }));
    assert_eq!(
        app.app.focus,
        [true, false],
        "pressing outside every canvas must release canvas keyboard focus"
    );
    assert!(!app.dispatch_canvas_key(&AmeEvent::Key {
        key: "a".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers::default(),
    }));
}

#[test]
fn native_ime_commit_reaches_the_bound_text_field() {
    let source = r#"
app NativeImeApp {
  window { title: "Ime" size: 400, 300 min_size: 300, 200 }
  theme dark;
  bind query: String = "";
  view { Padding(12) { TextField(query, "placeholder") } }
}
"#;
    let runtime = crate::lang::compile("native_ime_app.ame", source).expect("app compiles");
    let context = StateContext::default();
    let mut app = AmeApplication::new(runtime, context.clone(), context.view_state_store());
    let tree = app.app.view_tree().expect("tree builds");
    let field = tree
        .root
        .children
        .first()
        .and_then(|padding| padding.children.first())
        .expect("text field node");
    app.last_view_tree = Some(std::sync::Arc::new(tree.clone()));
    app.widgets
        .set_focused_text_field(Some(field.identity.clone()));
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 300,
            },
            &mut app.view_state,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("field paints");

    app.dispatch_pointer_event_for_test(&AmeEvent::ImeCommit("普通に".to_owned()));

    println!("DBG focused={:?}", app.widgets.focused_text_value());
    assert_eq!(
        app.app.state_json("query"),
        Some(serde_json::json!("普通に")),
        "native IME commit must flow through insert_text into the binding"
    );
}

#[test]
fn focus_loss_clears_stuck_modifiers_and_ime_commit_guard() {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.modifiers = KeyModifiers {
        control: true,
        alt: true,
        super_key: true,
        shift: true,
    };
    app.ime_enabled = true;
    app.ime_composing = true;
    app.last_ime_commit_at = Some(std::time::Instant::now());

    app.handle_focus_lost();

    assert_eq!(app.modifiers, KeyModifiers::default());
    assert!(!app.ime_enabled);
    assert!(!app.ime_composing);
    assert!(app.last_ime_commit_at.is_none());
}

#[test]
fn ime_commit_bypasses_debounce_so_controlled_value_updates_immediately() {
    let context = StateContext::default();
    let tree =
        View::TextField(crate::view::TextFieldView::new("", "設定を検索...").with_debounce_ms(300))
            .build()
            .expect("text field builds")
            .tree;
    let field = tree.root.clone();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(tree.clone()));
    app.widgets
        .set_focused_text_field(Some(field.identity.clone()));
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 120,
            },
            &mut app.view_state,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("field paints");

    app.dispatch_text_and_overlay_key_event(
        None,
        &AmeEvent::ImePreedit {
            text: "こんにちは".to_owned(),
            cursor_range: Some((0, "こんにちは".len())),
        },
    );
    app.dispatch_text_and_overlay_key_event(None, &AmeEvent::ImeCommit("こんにちは".to_owned()));

    assert!(
        app.text_change_debounces.is_empty(),
        "IME commit must clear pending debounce for the committed field"
    );
    assert!(app.debounce_due.is_none());
    assert!(
        app.app.events.contains(&AmeEvent::TextFieldChanged(
            field.id,
            "こんにちは".to_owned()
        )),
        "IME commit must dispatch TextFieldChanged immediately even when debounce_ms > 0"
    );
}

#[test]
fn backspace_bypasses_debounce_so_deleted_characters_do_not_revert() {
    let context = StateContext::default();
    let tree = View::TextField(
        crate::view::TextFieldView::new("こんにちは", "設定を検索...").with_debounce_ms(300),
    )
    .build()
    .expect("text field builds")
    .tree;
    let field = tree.root.clone();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(tree.clone()));
    app.widgets
        .set_focused_text_field(Some(field.identity.clone()));
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 120,
            },
            &mut app.view_state,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("field paints");

    // Seed a pending debounce entry and verify discrete deletion clears it and dispatches immediately.
    app.widgets.edit_key("Named(End)", KeyModifiers::default());
    app.notify_text_change(field.id, "こんにちは".to_owned());
    assert_eq!(app.text_change_debounces.len(), 1);
    let (id, value) = app
        .widgets
        .edit_key("Named(Backspace)", KeyModifiers::default())
        .expect("backspace edits focused field");
    app.dispatch_text_change_immediate(id, value);

    assert!(app.text_change_debounces.is_empty());
    assert!(app.debounce_due.is_none());
    assert!(
        app.app
            .events
            .contains(&AmeEvent::TextFieldChanged(field.id, "こんにち".to_owned())),
        "Backspace must dispatch TextFieldChanged immediately even when debounce_ms > 0"
    );
}

#[test]
fn soft_keyboard_backspace_deletes_exactly_one_character() {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    let built = View::TextField(crate::view::TextFieldView::new("abc", "Name"))
        .build()
        .expect("field builds");
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 320,
                height: 120,
            },
            &mut app.view_state,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("field draws");
    assert!(app.widgets.move_focus(false));
    assert_eq!(app.widgets.focused_text_value().as_deref(), Some("abc"));

    app.dispatch_platform_backspace(None);
    assert_eq!(
        app.widgets.focused_text_value().as_deref(),
        Some("ab"),
        "soft-keyboard backspace must delete exactly one character per press"
    );
    app.dispatch_platform_backspace(None);
    assert_eq!(app.widgets.focused_text_value().as_deref(), Some("a"));
}

#[test]
fn plain_character_text_input_drives_selection_type_ahead() {
    use crate::view::View;

    let tree = View::VStack(vec![
        View::selection_item(
            View::Text("Alpha".to_owned()),
            "files",
            "alpha",
            "files.select",
            false,
        ),
        View::selection_item(
            View::Text("Renault".to_owned()),
            "files",
            "renault",
            "files.select",
            false,
        ),
        View::selection_item(
            View::Text("Renders".to_owned()),
            "files",
            "renders",
            "files.select",
            false,
        ),
    ])
    .build()
    .expect("selection rows build")
    .tree;
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 240,
            },
            &mut app.view_state,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("selection rows draw");
    app.last_view_tree = Some(std::sync::Arc::new(tree.clone()));
    assert!(app.widgets.move_focus(false));

    app.dispatch_text_and_overlay_key_event(None, &AmeEvent::TextInput("r".to_owned()));
    let target = tree.root.children[1].id;
    assert!(
        app.app.events.iter().any(|event| matches!(
            event,
            AmeEvent::ActionInvoked {
                target: emitted,
                value: Some(crate::event::ActionValue::Selection { group, key, .. }),
                ..
            } if *emitted == target && group == "files" && key == "renault"
        )),
        "plain TextInput must feed type-ahead selection, got {:?}",
        app.app.events
    );
}

#[test]
fn notify_text_change_keeps_earliest_pending_debounce_due() {
    let context = StateContext::default();
    let tree = View::VStack(vec![
        View::TextField(crate::view::TextFieldView::new("a", "A").with_debounce_ms(100)),
        View::TextField(crate::view::TextFieldView::new("b", "B").with_debounce_ms(500)),
    ])
    .build()
    .expect("fields build")
    .tree;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(tree.clone()));
    let first = tree.root.children[0].id;
    let second = tree.root.children[1].id;
    app.notify_text_change(first, "a1".to_owned());
    let earliest = app
        .debounce_due
        .expect("first field schedules a debounce deadline");
    app.notify_text_change(second, "b1".to_owned());
    assert_eq!(
        app.debounce_due,
        Some(earliest),
        "editing a later field must not push the earliest pending deadline forward"
    );
}

struct NativeMenuRecordingApp {
    native: Vec<String>,
}

impl App for NativeMenuRecordingApp {
    fn on_event(&mut self, _event: &AmeEvent) {}
    fn on_native_menu_action(&mut self, id: &str) {
        self.native.push(id.to_owned());
    }
}

#[test]
fn context_menu_enter_invokes_native_menu_action() {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        NativeMenuRecordingApp { native: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    let action_id = format!("__ame_native_menu__:quit");
    assert!(app.widgets.open_dynamic_context_menu_at(
        crate::view::ViewId(1),
        10.0,
        10.0,
        vec![crate::view::ContextMenuItem::new(action_id, "Quit")],
    ));
    app.dispatch_text_and_overlay_key_event(
        None,
        &AmeEvent::Key {
            key: "Named(Enter)".to_owned(),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        },
    );
    assert_eq!(app.app.native, vec!["quit".to_owned()]);
}
