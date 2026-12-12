use super::*;

#[test]
fn system_tray_config_rejects_bad_pixels_and_duplicate_commands() {
    use crate::app::{SystemTrayConfig, TrayMenuItem};

    let valid = || {
        SystemTrayConfig::new(
            "Ame UI",
            vec![255; 16 * 16 * 4],
            16,
            16,
            vec![TrayMenuItem::new("show", "Show")],
        )
    };
    assert!(validate_system_tray_config(&valid()).is_ok());

    let mut bad_icon = valid();
    bad_icon.icon_rgba.pop();
    assert!(validate_system_tray_config(&bad_icon).is_err());

    let mut duplicate = valid();
    duplicate
        .items
        .push(TrayMenuItem::new("show", "Show Again"));
    assert!(validate_system_tray_config(&duplicate).is_err());

    let mut reserved = valid();
    reserved.items[0].id = "__ame_tray__nested".to_owned();
    assert!(validate_system_tray_config(&reserved).is_err());
}

#[test]
fn physical_resize_and_pointer_coordinates_use_logical_pixels() {
    assert_eq!(logical_size(1800, 1200, 1.5), (1200, 800));
    let event = AmeEvent::PointerMoved { x: 301.0, y: 99.0 };
    let source = WindowEvent::Resized(PhysicalSize::new(1800, 1200));
    assert_eq!(
        to_logical_event(&event, &source, 2.0),
        AmeEvent::PointerMoved { x: 150.5, y: 49.5 }
    );
}

#[test]
fn stylus_pointer_samples_are_scaled_to_logical_window_coordinates() {
    let source = WindowEvent::Resized(PhysicalSize::new(1800, 1200));
    let input = AmeEvent::StylusPointer {
        phase: crate::event::StylusPointerPhase::Moved,
        pointer_id: 7,
        x: 300.0,
        y: 150.0,
        button: None,
        pressure: Some(0.75),
        tilt: Some([0.1, -0.2]),
        coalesced_samples: vec![crate::app::CanvasPointerSample {
            x: 280.0,
            y: 140.0,
            pressure: Some(0.5),
            tilt: Some([0.05, -0.1]),
        }],
    };

    assert_eq!(
        to_logical_event(&input, &source, 2.0),
        AmeEvent::StylusPointer {
            phase: crate::event::StylusPointerPhase::Moved,
            pointer_id: 7,
            x: 150.0,
            y: 75.0,
            button: None,
            pressure: Some(0.75),
            tilt: Some([0.1, -0.2]),
            coalesced_samples: vec![crate::app::CanvasPointerSample {
                x: 140.0,
                y: 70.0,
                pressure: Some(0.5),
                tilt: Some([0.05, -0.1]),
            }],
        }
    );
}

#[test]
fn sub_one_scale_factor_is_not_clamped_to_one() {
    assert_eq!(logical_size(800, 480, 0.8), (1000, 600));
}

#[test]
fn resize_redraws_are_immediate_then_coalesced_to_about_60_fps() {
    let now = Instant::now();
    assert_eq!(next_resize_redraw(None, now), now);

    let last_frame = now - std::time::Duration::from_millis(5);
    assert_eq!(
        next_resize_redraw(Some(last_frame), now),
        last_frame + std::time::Duration::from_millis(16)
    );

    let last_frame = now - std::time::Duration::from_millis(20);
    assert!(next_resize_redraw(Some(last_frame), now) <= now);
}

#[test]
fn enter_is_not_submitted_while_ime_is_composing() {
    assert!(!should_submit_enter("Named(Enter)", true, false, true));
    assert!(should_submit_enter("Named(Enter)", true, false, false));
    assert!(!should_submit_enter("Named(Enter)", false, false, false));
    assert!(!should_submit_enter("Named(Enter)", true, true, false));
}

#[test]
fn trailing_enter_right_after_ime_commit_is_suppressed() {
    let now = std::time::Instant::now();
    assert!(!ime_commit_recently_suppressed(None, now));
    assert!(ime_commit_recently_suppressed(Some(now), now));
    assert!(ime_commit_recently_suppressed(
        Some(now),
        now + std::time::Duration::from_millis(IME_COMMIT_ENTER_GUARD_MS),
    ));
    assert!(!ime_commit_recently_suppressed(
        Some(now),
        now + std::time::Duration::from_millis(IME_COMMIT_ENTER_GUARD_MS + 1),
    ));
}

#[test]
fn ime_enabled_and_active_preedit_are_tracked_separately() {
    use winit::event::Ime;

    let mut composing = false;
    composing = next_ime_composition_state(composing, &Ime::Enabled);
    assert!(!composing, "enabling the platform IME is not composition");
    composing = next_ime_composition_state(composing, &Ime::Preedit("にほん".into(), None));
    assert!(composing);
    composing = next_ime_composition_state(composing, &Ime::Preedit(String::new(), None));
    assert!(!composing, "an empty preedit cancels composition");
    composing = next_ime_composition_state(composing, &Ime::Preedit("日本語".into(), None));
    composing = next_ime_composition_state(composing, &Ime::Commit("日本語".into()));
    assert!(!composing, "commit ends composition");
}

#[test]
fn focus_loss_cancels_text_area_preedit_without_losing_selection() {
    let value = "予定の確認\n議事録を作る";
    let context = StateContext::default();
    let built = View::TextArea(TextAreaView::new(value, "").height(180))
        .build()
        .expect("TextArea builds");
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 520,
                height: 320,
            },
            &mut context.view_state_store(),
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("TextArea draws");
    assert!(app.widgets.move_focus(false));
    assert!(
        app.widgets
            .edit_key(
                "Named(ArrowLeft)",
                KeyModifiers {
                    shift: true,
                    ..Default::default()
                }
            )
            .is_none()
    );
    assert_eq!(app.widgets.selected_text().as_deref(), Some("る"));
    assert!(
        app.widgets
            .update_preedit("変更中".to_owned(), Some((0, 3)))
    );
    app.ime_enabled = true;
    app.ime_composing = true;

    app.handle_focus_lost();

    assert!(!app.ime_composing);
    assert!(!app.ime_enabled);
    assert!(app.widgets.has_text_focus());
    assert_eq!(app.widgets.focused_text_value().as_deref(), Some(value));
    assert_eq!(app.widgets.selected_text().as_deref(), Some("る"));
}

#[test]
fn clipboard_html_access_round_trips_through_memory_host() {
    let mut clipboard = MemoryClipboard::default();
    assert_eq!(clipboard.get_html().unwrap(), None);
    clipboard
        .set_html("<b>hello</b>".to_owned())
        .expect("memory host stores html");
    assert_eq!(
        clipboard.get_html().unwrap().as_deref(),
        Some("<b>hello</b>")
    );
    assert_eq!(clipboard.get_text().unwrap(), None);
}

#[test]
fn default_clipboard_html_impl_reports_unsupported() {
    struct TextOnlyClipboard;

    impl ClipboardAccess for TextOnlyClipboard {
        fn get_text(&mut self) -> Result<Option<String>, String> {
            Ok(Some("plain".to_owned()))
        }

        fn set_text(&mut self, _text: String) -> Result<(), String> {
            Ok(())
        }
    }

    let mut host = TextOnlyClipboard;
    assert!(host.get_html().is_err());
    assert!(host.set_html("<b>x</b>".to_owned()).is_err());
}

#[test]
fn clipboard_shortcuts_follow_platform_modifier_conventions() {
    assert_eq!(
        clipboard_command(
            "c",
            KeyModifiers {
                control: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::Linux,
        ),
        Some(ClipboardCommand::Copy)
    );
    assert_eq!(
        clipboard_command(
            "v",
            KeyModifiers {
                super_key: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::MacOs,
        ),
        Some(ClipboardCommand::Paste)
    );
    assert_eq!(
        clipboard_command(
            "x",
            KeyModifiers {
                control: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::MacOs,
        ),
        None,
        "macOS uses Command rather than Control"
    );
    assert_eq!(
        clipboard_command(
            "c",
            KeyModifiers {
                control: true,
                alt: true,
                ..Default::default()
            },
            crate::platform::DesktopPlatform::Windows,
        ),
        None
    );
}

#[test]
fn copy_cut_and_paste_operate_on_the_focused_text_selection() {
    let context = StateContext::default();
    let value = context.state("Ame UI".to_owned());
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
    assert_eq!(app.widgets.edit_key("a", primary), None);
    app.clipboard = Some(Box::new(MemoryClipboard::default()));

    app.ime_enabled = true;
    app.ime_composing = false;
    assert!(app.handle_clipboard_event(&AmeEvent::Key {
        key: "c".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: primary,
    }));
    app.ime_composing = true;
    assert!(!app.handle_clipboard_event(&AmeEvent::Key {
        key: "c".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: primary,
    }));
    app.ime_composing = false;

    assert!(app.handle_clipboard_shortcut("c", primary));
    assert_eq!(
        app.clipboard
            .as_mut()
            .unwrap()
            .get_text()
            .unwrap()
            .as_deref(),
        Some("Ame UI")
    );
    app.clipboard = Some(Box::new(MemoryClipboard {
        text: None,
        fail_writes: true,
        html: None,
    }));
    assert!(app.handle_clipboard_shortcut("x", primary));
    assert_eq!(value.get(), "Ame UI", "failed copy must not delete text");
    assert!(app.app.events.contains(&AmeEvent::ClipboardFailed {
        operation: ClipboardOperation::Cut,
        message: "clipboard is read-only".to_owned(),
    }));
    app.clipboard = Some(Box::new(MemoryClipboard::default()));
    assert!(app.handle_clipboard_shortcut("x", primary));
    assert_eq!(value.get(), "");
    assert!(app.handle_clipboard_shortcut("v", primary));
    assert_eq!(value.get(), "Ame UI");
    assert!(app.app.events.contains(&AmeEvent::TextFieldChanged(
        built.tree.root.id,
        String::new(),
    )));
    assert!(app.app.events.contains(&AmeEvent::TextFieldChanged(
        built.tree.root.id,
        "Ame UI".to_owned(),
    )));
}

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
