use super::*;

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

#[test]
fn accessibility_focus_clears_active_ime_composition_before_typing() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let tree = View::VStack(vec![
        View::TextField(crate::view::TextFieldView::new("", "first")),
        View::TextField(crate::view::TextFieldView::new("", "second")),
    ])
    .build()
    .expect("builds")
    .tree;
    let second_a11y =
        crate::widgets::accessibility::stable_accesskit_id(&tree.root.children[1].identity);
    let first_identity = tree.root.children[0].identity.clone();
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
    app.widgets.set_focused_text_field(Some(first_identity));
    assert!(
        app.widgets
            .update_preedit("にほん".to_owned(), Some((0, "にほん".len())))
    );
    app.ime_composing = true;
    app.canvas_pointer_focus = Some("scene".to_owned());
    app.widgets.focused_canvas_item = Some(("scene".to_owned(), 0));
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::Focus,
        target_tree: accesskit::TreeId::ROOT,
        target_node: second_a11y,
        data: None,
    });
    assert!(!app.ime_composing);
    assert!(app.canvas_pointer_focus.is_none());
    assert!(app.widgets.focused_canvas_item.is_none());
    let focused = app.widgets.focused_field().expect("second field focused");
    assert!(focused.editor.get().preedit.is_empty());
    assert!(app.widgets.insert_text("x").is_some());
}

#[test]
fn accessibility_set_value_updates_widget_text_caret_and_undo() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let tree = View::TextField(crate::view::TextFieldView::new("old", "value"))
        .build()
        .expect("builds")
        .tree;
    let field_a11y = crate::widgets::accessibility::stable_accesskit_id(&tree.root.identity);
    let mut scene = vello::Scene::new();
    let mut states = state_context.view_state_store();
    app.widgets
        .draw(
            &mut scene,
            &tree,
            Viewport {
                width: 400,
                height: 120,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("draws");
    app.last_view_tree = Some(std::sync::Arc::new(tree));
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::SetValue,
        target_tree: accesskit::TreeId::ROOT,
        target_node: field_a11y,
        data: Some(accesskit::ActionData::Value("new".into())),
    });
    assert_eq!(app.widgets.focused_text_value().as_deref(), Some("new"));
    let editor = app.widgets.focused_field().expect("focused").editor.get();
    assert_eq!(editor.cursor, 3);
    assert_eq!(editor.anchor, 3);
    let (_, undone) = app
        .widgets
        .edit_key(
            "z",
            KeyModifiers {
                control: true,
                ..Default::default()
            },
        )
        .expect("undo restores previous value");
    assert_eq!(undone, "old");
}

#[test]
fn accessibility_activates_select_option_and_palette_rows() {
    use crate::view::{CommandEntry, CommandPaletteView, SelectOption, SelectView, View};

    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    let select_tree = View::VStack(vec![View::Select(
        SelectView::new(
            "a",
            [
                SelectOption::new("a", "Alpha"),
                SelectOption::new("b", "Beta"),
                SelectOption::new("c", "Gamma"),
            ],
        )
        .action_id("pick"),
    )])
    .build()
    .expect("select tree builds")
    .tree;
    let select_id = select_tree.root.children[0].id;
    let mut scene = vello::Scene::new();
    app.widgets
        .draw(
            &mut scene,
            &select_tree,
            Viewport {
                width: 400,
                height: 300,
            },
            &mut app.view_state,
            &crate::Theme::light(),
            1.0,
        )
        .expect("select draws");
    app.last_view_tree = Some(std::sync::Arc::new(select_tree));
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::Click,
        target_tree: accesskit::TreeId::ROOT,
        target_node: crate::widgets::accessibility::select_option_accesskit_id(select_id, 1),
        data: None,
    });
    assert!(
        app.app.events.iter().any(|event| matches!(
            event,
            AmeEvent::ActionInvoked { action_id, value: Some(crate::event::ActionValue::Text(value)), .. }
                if action_id == "pick" && value == "b"
        )),
        "select option Click must commit the requested option: {:?}",
        app.app.events
    );

    let palette_tree = View::CommandPalette(
        CommandPaletteView::new([
            CommandEntry::new("alpha", "Alpha"),
            CommandEntry::new("beta", "Beta"),
        ])
        .action_id("run"),
    )
    .build()
    .expect("palette tree builds")
    .tree;
    let palette_id = palette_tree.root.id;
    let mut scene = vello::Scene::new();
    app.widgets
        .draw(
            &mut scene,
            &palette_tree,
            Viewport {
                width: 400,
                height: 300,
            },
            &mut app.view_state,
            &crate::Theme::light(),
            1.0,
        )
        .expect("palette draws");
    app.last_view_tree = Some(std::sync::Arc::new(palette_tree));
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::SetValue,
        target_tree: accesskit::TreeId::ROOT,
        target_node: crate::widgets::accessibility::palette_query_accesskit_id(palette_id),
        data: Some(accesskit::ActionData::Value("be".into())),
    });
    assert!(app.widgets.palette_focused());
    assert_eq!(
        app.widgets.focused_palette_query(&mut app.view_state),
        Some((palette_id, "be".to_owned()))
    );
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::Click,
        target_tree: accesskit::TreeId::ROOT,
        target_node: crate::widgets::accessibility::palette_command_accesskit_id(palette_id, 0),
        data: None,
    });
    assert!(
        app.app.events.iter().any(|event| matches!(
            event,
            AmeEvent::ActionInvoked { action_id, value: Some(crate::event::ActionValue::Text(value)), .. }
                if action_id == "run" && value == "beta"
        )),
        "palette row Click must activate that row: {:?}",
        app.app.events
    );
}

#[test]
fn accessibility_focus_respects_the_modal_focus_trap() {
    use crate::view::{ButtonView, View};

    fn find_button(node: &crate::view::ViewNode, label: &str) -> Option<crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::Button { label: current, .. } if current == label)
        {
            return Some(node.clone());
        }
        node.children
            .iter()
            .find_map(|child| find_button(child, label))
    }

    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    let tree = View::overlay_with_dismissal(
        View::Button(ButtonView::new("Outside").action_id("outside")),
        View::Button(ButtonView::new("Inside").action_id("inside")),
        "close-modal",
    )
    .build()
    .expect("overlay tree builds")
    .tree;
    let outside = find_button(&tree.root, "Outside").expect("outside button");
    let inside = find_button(&tree.root, "Inside").expect("inside button");
    let mut scene = vello::Scene::new();
    app.widgets
        .draw(
            &mut scene,
            &tree,
            Viewport {
                width: 480,
                height: 320,
            },
            &mut app.view_state,
            &crate::Theme::light(),
            1.0,
        )
        .expect("overlay draws");
    app.last_view_tree = Some(std::sync::Arc::new(tree));

    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::Focus,
        target_tree: accesskit::TreeId::ROOT,
        target_node: crate::widgets::accessibility::stable_accesskit_id(&outside.identity),
        data: None,
    });
    assert_eq!(app.widgets.focused_identity(), None);
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::Focus,
        target_tree: accesskit::TreeId::ROOT,
        target_node: crate::widgets::accessibility::stable_accesskit_id(&inside.identity),
        data: None,
    });
    assert_eq!(app.widgets.focused_identity(), Some(&inside.identity));
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::Focus,
        target_tree: accesskit::TreeId::ROOT,
        target_node: crate::widgets::accessibility::stable_accesskit_id(&outside.identity),
        data: None,
    });
    assert_eq!(
        app.widgets.focused_identity(),
        Some(&inside.identity),
        "background focus must stay trapped inside the modal"
    );
}

#[test]
fn focus_loss_cancels_active_bottom_sheet_drag() {
    let tree = View::BottomSheetPanel {
        dismiss_action: Some("close_sheet".to_owned()),
        child: Box::new(View::Text("Sheet".to_owned())),
    }
    .build()
    .expect("bottom sheet builds")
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
                width: 360,
                height: 640,
            },
            &mut app.view_state,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("sheet draws");
    let bounds = app
        .widgets
        .bottom_sheet_bounds()
        .first()
        .cloned()
        .expect("sheet bounds recorded");
    let x = f64::from(bounds.x + bounds.width * 0.5);
    let y = f64::from(bounds.y + bounds.height * 0.5);
    assert!(app.widgets.begin_bottom_sheet_drag(x, y).is_some());
    assert!(app.widgets.update_bottom_sheet_drag(x, y + 10.0));

    app.handle_focus_lost();
    assert!(
        !app.widgets.update_bottom_sheet_drag(x, y + 20.0),
        "focus loss must cancel an active bottom-sheet drag"
    );
}

#[test]
fn focus_loss_cancels_active_deck_switcher_drag() {
    let tree = crate::view::View::deck_switcher(
        crate::deck_switcher::DeckConfig {
            card_width: 220.0,
            card_height: 300.0,
            stack_offset: 40.0,
            axis_lock_threshold: 8.0,
            dismiss_distance: 100.0,
            dismiss_velocity: 900.0,
            ..crate::deck_switcher::DeckConfig::default()
        },
        [
            crate::view::View::Text("Home".to_owned()),
            crate::view::View::Text("Docs".to_owned()),
        ],
    )
    .build()
    .expect("deck builds")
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
                width: 360,
                height: 480,
            },
            &mut app.view_state,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("deck draws");
    let bounds = app.widgets.deck_switcher_bounds()[0].clone();
    let start_x = f64::from(bounds.x + bounds.width * 0.5);
    let start_y = f64::from(bounds.y + bounds.height * 0.5);
    assert!(app.widgets.begin_deck_switcher_drag(start_x, start_y).is_some());
    assert!(app.widgets.update_deck_switcher_drag(start_x - 260.0, start_y));

    app.handle_focus_lost();
    assert!(
        !app.widgets.update_deck_switcher_drag(start_x - 300.0, start_y),
        "focus loss must cancel an active deck-switcher drag"
    );
}
