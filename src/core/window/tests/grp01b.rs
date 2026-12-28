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
fn emit_cancelled_primary_touch_sends_single_cancelled_event_and_clears_active_touch() {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.pointer_gestures.active_touch = Some(ActiveTouch {
        pointer_id: 7,
        pressure: Some(0.5),
        start_x: 10.0,
        start_y: 20.0,
        last_x: 34.0,
        last_y: 56.0,
        move_delta_x: 24.0,
        move_delta_y: 36.0,
        scroll_can_x: false,
        scroll_can_y: false,
        scrolling: false,
        down_dispatched: true,
    });

    assert!(app.emit_cancelled_primary_touch());
    assert!(app.pointer_gestures.active_touch.is_none());
    // Calling again after clear must not duplicate the terminal phase.
    assert!(!app.emit_cancelled_primary_touch());

    let touch_events: Vec<_> = app
        .app
        .events
        .iter()
        .filter(|event| matches!(event, AmeEvent::Touch { .. }))
        .collect();
    assert_eq!(touch_events.len(), 1);
    assert!(matches!(
        touch_events[0],
        AmeEvent::Touch {
            pointer_id: 7,
            phase: crate::event::TouchPhase::Cancelled,
            x,
            y,
            pressure: Some(p),
        } if (*x - 34.0).abs() < f64::EPSILON
            && (*y - 56.0).abs() < f64::EPSILON
            && (*p - 0.5).abs() < f32::EPSILON
    ));
}

#[test]
fn focus_loss_emits_cancelled_for_active_primary_touch_once() {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.pointer_gestures.active_touch = Some(ActiveTouch {
        pointer_id: 9,
        pressure: None,
        start_x: 15.0,
        start_y: 25.0,
        last_x: 45.0,
        last_y: 65.0,
        move_delta_x: 30.0,
        move_delta_y: 40.0,
        scroll_can_x: false,
        scroll_can_y: false,
        scrolling: false,
        down_dispatched: true,
    });

    app.handle_focus_lost();
    assert!(app.pointer_gestures.active_touch.is_none());
    // A second focus loss must not emit a duplicate Cancelled event.
    app.handle_focus_lost();

    let touch_events: Vec<_> = app
        .app
        .events
        .iter()
        .filter(|event| matches!(event, AmeEvent::Touch { .. }))
        .collect();
    assert_eq!(touch_events.len(), 1);
    assert!(matches!(
        touch_events[0],
        AmeEvent::Touch {
            pointer_id: 9,
            phase: crate::event::TouchPhase::Cancelled,
            x,
            y,
            pressure: None,
        } if (*x - 45.0).abs() < f64::EPSILON && (*y - 65.0).abs() < f64::EPSILON
    ));
}

#[test]
fn synthetic_touch_routes_canvas_pointer_down_move_up() {
    struct RecordingCanvasPointerApp {
        events: Vec<crate::app::CanvasPointerEvent>,
    }

    impl App for RecordingCanvasPointerApp {
        fn on_canvas_pointer_event(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            self.events.push(event);
            true
        }
    }

    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasPointerApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    let (x0, y0) = (f64::from(bounds.x) + 12.0, f64::from(bounds.y) + 18.0);
    let (x1, y1) = (x0 + 20.0, y0 + 10.0);

    app.pointer_gestures.active_touch = Some(ActiveTouch {
        pointer_id: 1,
        pressure: None,
        start_x: x0,
        start_y: y0,
        last_x: x0,
        last_y: y0,
        move_delta_x: 0.0,
        move_delta_y: 0.0,
        scroll_can_x: false,
        scroll_can_y: false,
        scrolling: false,
        down_dispatched: false,
    });
    app.dispatch_primary_touch_event(None, 1, crate::event::TouchPhase::Started, x0, y0);
    if let Some(active) = app.pointer_gestures.active_touch.as_mut() {
        active.last_x = x1;
        active.last_y = y1;
        active.move_delta_x = x1 - x0;
        active.move_delta_y = y1 - y0;
    }
    app.dispatch_primary_touch_event(None, 1, crate::event::TouchPhase::Moved, x1, y1);
    app.dispatch_primary_touch_event(None, 1, crate::event::TouchPhase::Ended, x1, y1);

    let phases: Vec<_> = app.app.events.iter().map(|event| event.phase).collect();
    assert_eq!(
        phases.first().copied(),
        Some(crate::app::CanvasPointerPhase::Down)
    );
    assert_eq!(
        phases.last().copied(),
        Some(crate::app::CanvasPointerPhase::Up)
    );
    assert!(
        phases.len() >= 3,
        "expected intermediate move/enter event, got {phases:?}"
    );
}

#[test]
fn accessibility_set_value_enforces_editable_and_length_limits() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let enabled = View::TextField(crate::view::TextFieldView::new("", "enabled"));
    let disabled = View::TextField(crate::view::TextFieldView::new("", "disabled").disabled(true));
    let read_only =
        View::TextField(crate::view::TextFieldView::new("", "readonly").read_only(true));
    let tree = View::VStack(vec![enabled, disabled, read_only])
        .build()
        .expect("builds")
        .tree;
    let enabled_a11y =
        crate::widgets::accessibility::stable_accesskit_id(&tree.root.children[0].identity);
    let disabled_a11y =
        crate::widgets::accessibility::stable_accesskit_id(&tree.root.children[1].identity);
    let readonly_a11y =
        crate::widgets::accessibility::stable_accesskit_id(&tree.root.children[2].identity);
    let mut scene = vello::Scene::new();
    let mut states = state_context.view_state_store();
    app.widgets
        .draw(
            &mut scene,
            &tree,
            Viewport {
                width: 400,
                height: 300,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("draws");
    app.last_view_tree = Some(std::sync::Arc::new(tree));

    // Disabled, read-only, and stale targets must never emit TextChanged.
    for target in [disabled_a11y.0, readonly_a11y.0, 999_999] {
        app.handle_accessibility_action(accesskit::ActionRequest {
            action: accesskit::Action::SetValue,
            target_tree: accesskit::TreeId::ROOT,
            target_node: accesskit::NodeId(target),
            data: Some(accesskit::ActionData::Value("blocked".into())),
        });
    }
    let changed_before = app
        .app
        .events
        .iter()
        .filter(|e| matches!(e, AmeEvent::TextFieldChanged(..)))
        .count();
    assert_eq!(changed_before, 0);

    // Enabled target normalizes line breaks and clamps oversized payloads.
    let oversized = format!(
        "a\nb\r\n{}",
        "x".repeat(crate::cap_policy::MAX_PASTE_CHARS + 50)
    );
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::SetValue,
        target_tree: accesskit::TreeId::ROOT,
        target_node: enabled_a11y,
        data: Some(accesskit::ActionData::Value(oversized.into())),
    });
    let changed_values: Vec<&str> = app
        .app
        .events
        .iter()
        .filter_map(|e| match e {
            AmeEvent::TextFieldChanged(_, value) => Some(value.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(changed_values.len(), 1);
    assert!(!changed_values[0].contains('\n'));
    assert!(!changed_values[0].contains('\r'));
    assert_eq!(
        changed_values[0].chars().count(),
        crate::cap_policy::MAX_PASTE_CHARS
    );
}
