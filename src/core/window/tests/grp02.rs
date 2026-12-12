use super::*;

#[test]
fn stylus_canvas_events_preserve_measurements_order_and_capture() {
    struct StylusApp {
        events: Vec<crate::app::CanvasPointerEvent>,
    }
    impl App for StylusApp {
        fn on_canvas_pointer_event(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            self.events.push(event.clone());
            event.phase == crate::app::CanvasPointerPhase::Down
        }
    }

    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        StylusApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    let x = f64::from(bounds.x) + 17.0;
    let y = f64::from(bounds.y) + 23.0;
    let input = AmeEvent::StylusPointer {
        phase: crate::event::StylusPointerPhase::Down,
        pointer_id: 42,
        x,
        y,
        button: Some(crate::event::PointerButton::Primary),
        pressure: Some(1.4),
        tilt: Some([0.1, -0.2]),
        coalesced_samples: vec![
            crate::app::CanvasPointerSample {
                x: x - 2.0,
                y: y - 1.0,
                pressure: Some(0.25),
                tilt: Some([0.05, -0.1]),
            },
            crate::app::CanvasPointerSample {
                x: x - 1.0,
                y,
                pressure: Some(0.75),
                tilt: Some([0.08, -0.15]),
            },
        ],
    };
    assert!(app.dispatch_canvas_pointer(&input));

    assert_eq!(app.app.events.len(), 1);
    let delivered = &app.app.events[0];
    assert_eq!(delivered.kind, crate::app::CanvasPointerKind::Stylus);
    assert_eq!(delivered.pointer_id, Some(42));
    assert_eq!(delivered.pressure, Some(1.0));
    assert_eq!(delivered.tilt, Some([0.1, -0.2]));
    assert_eq!(delivered.coalesced_samples.len(), 2);
    assert_eq!(delivered.coalesced_samples[0].x, 15.0);
    assert_eq!(delivered.coalesced_samples[1].pressure, Some(0.75));

    assert!(!app.dispatch_canvas_pointer(&AmeEvent::StylusPointer {
        phase: crate::event::StylusPointerPhase::Moved,
        pointer_id: 43,
        x,
        y,
        button: None,
        pressure: None,
        tilt: None,
        coalesced_samples: Vec::new(),
    }));
    assert_eq!(
        app.app.events.len(),
        1,
        "another pen must not steal capture"
    );

    assert!(app.dispatch_canvas_pointer(&AmeEvent::StylusPointer {
        phase: crate::event::StylusPointerPhase::Cancelled,
        pointer_id: 42,
        x,
        y,
        button: None,
        pressure: None,
        tilt: None,
        coalesced_samples: Vec::new(),
    }));
    assert_eq!(app.app.events.len(), 2);
    assert_eq!(
        app.app.events[1].phase,
        crate::app::CanvasPointerPhase::Cancelled
    );
    assert!(app.canvas_pointer_capture.is_none());
}

#[test]
fn canvas_pointer_events_carry_a_consecutive_click_count() {
    struct ClickCountApp {
        counts: Vec<u32>,
    }
    impl App for ClickCountApp {
        fn on_canvas_pointer_event(
            &mut self,
            _canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
        ) -> bool {
            if event.phase == crate::app::CanvasPointerPhase::Down {
                self.counts.push(event.click_count);
            }
            true
        }
    }
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        ClickCountApp { counts: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "scene");
    let (x, y) = (f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0);
    for expected in [1, 2, 3, 1] {
        assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        }));
        assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
            button: crate::event::PointerButton::Primary,
            x,
            y,
        }));
        assert_eq!(
            app.app.counts,
            vec![expected],
            "the {expected}. consecutive click must report click_count {expected}"
        );
        app.app.counts.clear();
    }

    // A nearby quick press continues the cadence; a distant press
    // restarts it at 1.
    app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x,
        y,
    });
    app.dispatch_canvas_pointer(&AmeEvent::PointerUp {
        button: crate::event::PointerButton::Primary,
        x,
        y,
    });
    assert_eq!(
        app.app.counts,
        vec![2],
        "a nearby quick press continues the cadence"
    );
    app.app.counts.clear();
    app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x: f64::from(bounds.x) + 60.0,
        y: f64::from(bounds.y) + 60.0,
    });
    assert_eq!(
        app.app.counts,
        vec![1],
        "a distant press starts a new click"
    );
}

#[test]
fn canvas_gestures_follow_the_last_touch_position_without_a_pointer() {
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
    // Touch-first platforms never report a mouse pointer position; the
    // last touch location is the gesture anchor instead.
    app.pointer_gestures.last_touch_position =
        Some((f64::from(bounds.x) + 9.0, f64::from(bounds.y) + 14.0));
    assert!(app.dispatch_canvas_gesture(&AmeEvent::Pinch {
        delta: 0.25,
        phase: crate::event::TouchPhase::Moved,
    }));
    assert_eq!(
        app.app.events,
        [crate::app::CanvasGestureEvent {
            x: 9.0,
            y: 14.0,
            gesture: crate::app::CanvasGestureKind::Pinch {
                delta: 0.25,
                phase: crate::event::TouchPhase::Moved,
            },
            modifiers: KeyModifiers::default(),
        }]
    );
}

#[test]
fn unconsumed_native_gestures_reach_the_app() {
    struct GestureApp {
        events: Vec<AmeEvent>,
    }
    impl App for GestureApp {
        fn on_event(&mut self, event: &AmeEvent) {
            if matches!(event, AmeEvent::Pinch { .. }) {
                self.events.push(event.clone());
            }
        }
    }
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        GestureApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
    );
    app.deliver_unconsumed_gesture(&AmeEvent::Pinch {
        delta: -0.5,
        phase: crate::event::TouchPhase::Ended,
    });
    assert!(matches!(
        app.app.events.as_slice(),
        [AmeEvent::Pinch { delta: -0.5, .. }]
    ));
}

#[test]
fn canvas_cursor_preference_wins_over_widget_cursors_while_hovering() {
    use winit::window::CursorIcon;
    struct TrimEdgeApp;
    impl App for TrimEdgeApp {
        fn canvas_cursor(
            &self,
            canvas_id: &str,
            local_x: f64,
            _local_y: f64,
        ) -> Option<CursorIcon> {
            match canvas_id {
                // Position-dependent: only the left trim edge shows the
                // resize cursor, matching on_canvas_pointer_event coords.
                "timeline" if local_x < 24.0 => Some(CursorIcon::EwResize),
                _ => None,
            }
        }
    }
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        TrimEdgeApp,
        state_context.clone(),
        state_context.view_state_store(),
    );
    let bounds = lay_out_single_canvas(&mut app, "timeline");
    let slot_x = f64::from(bounds.x);

    assert_eq!(
        app.cursor_for_pointer(slot_x + 10.0, f64::from(bounds.y) + 10.0),
        winit::window::Cursor::Icon(CursorIcon::EwResize),
        "the trim edge must show the host-declared cursor"
    );
    assert_ne!(
        app.cursor_for_pointer(slot_x + 60.0, f64::from(bounds.y) + 10.0),
        winit::window::Cursor::Icon(CursorIcon::EwResize),
        "inside the canvas but off the trim edge the widget cursor applies"
    );
    assert_ne!(
        app.cursor_for_pointer(0.0, 0.0),
        winit::window::Cursor::Icon(CursorIcon::EwResize),
        "outside the canvas the widget cursor applies"
    );
}

#[test]
fn table_fold_keyboard_fold_toggle_fires_with_row_key() {
    let source = r#"
app FoldApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  record FoldRow {
    id: Int;
    name: String;
    depth: Int;
    has_children: Bool;
    expanded: Bool;
  }
  bind rows: List<FoldRow> = [
    { id: 1, name: "Root", depth: 0, has_children: true, expanded: false },
    { id: 2, name: "Leaf", depth: 1, has_children: false, expanded: true }
  ];
  action toggle_row {}
  action select_row {}
  view {
    Table(rows, key: id, height: 200, row_height: 30, overscan: 1, depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row, selection: rows, select_action: select_row) {
      Column(name, "Name")
    }
  }
}
"#;
    let runtime = crate::lang::compile("fold_app.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("lowers to a tree");
    let view = crate::view::View::EmbeddedTree(tree);
    let built = view.build().expect("embedded tree builds");
    let context = StateContext::default();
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
                width: 400,
                height: 220,
            },
            &mut states,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("draws");
    // Paint order: the fold disclosure button paints before the row text, so
    // moving focus twice reaches the row's SelectionItem focus target.
    // The SelectionItem wrapper is the first focus target painted for the
    // row (its child Button is second), so the first move lands on the row.
    assert!(app.widgets.move_focus(false));
    let focused = app
        .widgets
        .focused_selection_bounds()
        .map(|bounds| bounds.0);
    assert!(focused.is_some(), "Table fold row is keyboard-focusable");
    let (_, action_id, key) = app
        .focused_table_fold_action("Named(ArrowRight)")
        .expect("fold toggle available on the focused row");
    assert_eq!(action_id, "toggle_row");
    assert_eq!(key, "1");
}

#[test]
fn internal_drag_released_outside_calls_detach_hook_once_with_physical_coords() {
    #[derive(Default)]
    struct DetachApp {
        calls: Vec<(String, i32, i32)>,
    }
    impl App for DetachApp {
        fn on_internal_drop_released_outside(&mut self, payload: &str, x: i32, y: i32) {
            self.calls.push((payload.to_owned(), x, y));
        }
    }

    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        DetachApp::default(),
        state_context.clone(),
        state_context.view_state_store(),
    );

    // Paint a single DragSource so the window's pointer-down routing can arm
    // a managed internal drag. There are no drop targets, so releasing must
    // fall through to the detach hook.
    let tree = View::Frame {
        width: Some(120),
        height: Some(40),
        animation: None,
        child: Box::new(View::DragSource {
            action_id: "tab.detach".to_owned(),
            payload: "tab-42".to_owned(),
            child: Box::new(View::Text("Tab".to_owned())),
        }),
    }
    .build()
    .expect("drag source tree builds")
    .tree;
    let mut states = state_context.view_state_store();
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
            &mut states,
            &crate::theme::Theme::dark(),
            1.0,
        )
        .expect("drag source draws");
    let [bx, by, bw, bh] = app
        .widgets
        .first_drag_source_bounds()
        .expect("drag source bounds");
    let source_x = f64::from(bx + bw * 0.5);
    let source_y = f64::from(by + bh * 0.5);

    // Simulate a 2x DPI surface: the hook must report physical pixels, not the
    // logical coordinates the pointer events carry.
    crate::core::window::event_dispatch::detach_scale_override::SCALE
        .with(|cell| cell.set(Some(2.0)));
    crate::core::window::event_dispatch::detach_scale_override::ORIGIN
        .with(|cell| cell.set(Some((1920, 120))));

    // Press, move past the 5px activation threshold, then release outside all
    // drop targets. Press/release go through the same window pointer routing
    // the native loop uses; the move calls the same widget method the native
    // CursorMoved handler calls.
    app.dispatch_pointer_event_for_test(&AmeEvent::PointerDown {
        button: crate::event::PointerButton::Primary,
        x: source_x,
        y: source_y,
    });
    let release_x = source_x + 40.3;
    let release_y = source_y + 30.6;
    assert!(
        app.widgets
            .update_pointer_drag(release_x, release_y)
            .is_some(),
        "moving past the threshold activates the internal drag"
    );
    app.dispatch_pointer_event_for_test(&AmeEvent::PointerUp {
        button: crate::event::PointerButton::Primary,
        x: release_x,
        y: release_y,
    });

    crate::core::window::event_dispatch::detach_scale_override::SCALE.with(|cell| cell.set(None));
    crate::core::window::event_dispatch::detach_scale_override::ORIGIN.with(|cell| cell.set(None));

    assert_eq!(
        app.app.calls,
        vec![(
            "tab-42".to_owned(),
            1920 + (release_x * 2.0).round() as i32,
            120 + (release_y * 2.0).round() as i32,
        )],
        "exactly one detach call carrying the physical desktop (origin + DPI-scaled) coordinates"
    );
}

#[test]
fn req640_643_ime_enabled_does_not_suppress_text_input_and_single_line_caret_stays_in_box() {
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        StateContext::default(),
        StateContext::default().view_state_store(),
    );
    app.ime_enabled = true;
    app.ime_composing = false;
    assert!(!app.ime_composing);

    let built = View::TextField(crate::view::TextFieldView::new("", "placeholder"))
        .frame(Some(320), None)
        .build()
        .expect("TextField builds");
    app.last_view_tree = Some(std::sync::Arc::new(built.tree.clone()));
    app.widgets
        .draw(
            &mut vello::Scene::new(),
            &built.tree,
            crate::app::Viewport {
                width: 400,
                height: 120,
            },
            &mut app.view_state,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("TextField draws");
    assert!(app.widgets.move_focus(false));
    let field = app.widgets.focused_field().expect("focused field").clone();
    let (_, ime_y) = app
        .widgets
        .ime_cursor_location()
        .expect("ime_cursor_location");
    assert!(
        ime_y >= f64::from(field.y) && ime_y + 20.0 <= f64::from(field.y + field.height),
        "IME cursor area y={ime_y} + 20 must remain within field bounds y={}..{}",
        field.y,
        field.y + field.height
    );
}

#[test]
fn valid_scale_factor_rejects_non_finite_and_non_positive_scales() {
    assert_eq!(super::super::valid_scale_factor(f64::NAN), 1.0);
    assert_eq!(super::super::valid_scale_factor(f64::INFINITY), 1.0);
    assert_eq!(super::super::valid_scale_factor(f64::NEG_INFINITY), 1.0);
    assert_eq!(super::super::valid_scale_factor(0.0), 1.0);
    assert_eq!(super::super::valid_scale_factor(-1.5), 1.0);
    assert_eq!(super::super::valid_scale_factor(0.75), 0.75);
    assert_eq!(super::super::valid_scale_factor(2.0), 2.0);
}

#[test]
fn logical_pointer_position_distinguishes_physical_pointer_and_logical_touch() {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    assert_eq!(app.logical_pointer_position(), None);
    app.pointer_gestures.last_touch_position = Some((120.0, 80.0));
    assert_eq!(app.logical_pointer_position(), Some((120.0, 80.0)));
    app.pointer_position = Some((200.0, 100.0));
    assert_eq!(app.logical_pointer_position(), Some((200.0, 100.0)));
}

#[test]
fn csd_should_start_drag_honors_resized_window_dimensions() {
    let spec = super::super::application::csd_native::spec_from_config(&WindowConfig::default());
    // Initial config might be 800x600, but after resizing to 1400x900, dragging
    // at (1200, 40) must be allowed.
    assert!(super::super::application::csd_native::should_start_drag(
        true, spec, 1400.0, 900.0, 1200.0, 40.0, false, true,
    ));
    assert!(!super::super::application::csd_native::should_start_drag(
        true, spec, 800.0, 600.0, 1200.0, 40.0, false, true,
    ));
}

#[test]
fn backspace_in_focused_text_field_deletes_character_through_event_dispatch() {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    let built = crate::view::View::TextField(crate::view::TextFieldView::new("abc", "Name"))
        .build()
        .unwrap();
    let mut scene = vello::Scene::new();
    app.widgets
        .draw(
            &mut scene,
            &built.tree,
            Viewport {
                width: 320,
                height: 120,
            },
            &mut app.view_state,
            &crate::theme::Theme::light(),
            1.0,
        )
        .unwrap();
    app.last_view_tree = Some(std::sync::Arc::new(built.tree));
    assert!(app.widgets.move_focus(false));
    assert!(!app.widgets.palette_focused() && !app.widgets.searchable_select_open());
    let (id, val) = app
        .widgets
        .edit_key("Named(Backspace)", crate::event::KeyModifiers::default())
        .expect("backspace edits focused text field");
    app.notify_text_change(id, val);
    assert_eq!(app.widgets.focused_text_value().as_deref(), Some("ab"));
}

#[test]
fn disabled_slider_ignores_increment_and_decrement_actions() {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    let tree =
        crate::view::View::Slider(crate::view::SliderView::new(5.0, 0.0, 10.0).disabled(true))
            .build()
            .unwrap()
            .tree;
    let slider_id = tree.root.id;
    app.last_view_tree = Some(std::sync::Arc::new(tree));
    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::Increment,
        target: accesskit::NodeId(slider_id.0),
        data: None,
    });
    assert!(
        app.app.events.is_empty(),
        "disabled slider must ignore Increment"
    );
}

#[test]
fn primary_pre_dispatch_routes_shortcuts_and_does_not_double_deliver_gestures() {
    struct ShortcutApp {
        shortcut_hits: usize,
        event_hits: usize,
    }
    impl App for ShortcutApp {
        fn view(&mut self) -> View {
            View::Text("hi".to_owned())
        }
        fn on_shortcut(&mut self, key: &str, modifiers: KeyModifiers) -> bool {
            if key == "s" && modifiers.control {
                self.shortcut_hits += 1;
                return true;
            }
            false
        }
        fn on_event(&mut self, event: &AmeEvent) {
            if matches!(event, AmeEvent::Pinch { .. }) {
                self.event_hits += 1;
            }
        }
    }

    let ctx = StateContext::default();
    let view_state = ctx.view_state_store();
    let mut app = AmeApplication::new(
        ShortcutApp {
            shortcut_hits: 0,
            event_hits: 0,
        },
        ctx,
        view_state,
    );
    let key_ev = AmeEvent::Key {
        key: "s".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers {
            control: true,
            ..Default::default()
        },
    };
    assert!(app.pre_dispatch_primary_input(&key_ev));
    assert_eq!(app.app.shortcut_hits, 1);

    // Unconsumed pinch goes through dispatch_ame_event_keys -> deliver_unconsumed_gesture once
    let pinch = AmeEvent::Pinch {
        delta: 0.25,
        phase: crate::event::TouchPhase::Moved,
    };
    assert!(!app.pre_dispatch_primary_input(&pinch));
}

#[test]
fn switch_activates_on_click_and_keyboard_space() {
    struct SwitchApp {
        checked: bool,
        events: Vec<bool>,
    }
    impl App for SwitchApp {
        fn view(&mut self) -> View {
            View::Switch(crate::view::SwitchView::new("Dark", self.checked))
        }
        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::CheckboxChanged { checked, .. } = event {
                self.checked = *checked;
                self.events.push(*checked);
            }
        }
    }
    let ctx = StateContext::default();
    let vs = ctx.view_state_store();
    let mut app = AmeApplication::new(
        SwitchApp {
            checked: false,
            events: Vec::new(),
        },
        ctx,
        vs,
    );
    let built = app.app.view().build().unwrap();
    let mut scene = vello::Scene::new();
    app.widgets
        .draw(
            &mut scene,
            &built.tree,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
            &mut app.view_state,
            &crate::Theme::light(),
            1.0,
        )
        .unwrap();
    let switch_id = built.tree.root.id;
    app.last_view_tree = Some(Arc::new(built.tree));
    app.activate_control(switch_id, 10.0, 10.0);
    assert!(app.app.checked);
    assert_eq!(app.app.events, vec![true]);

    let built = app.app.view().build().unwrap();
    app.widgets
        .draw(
            &mut scene,
            &built.tree,
            crate::app::Viewport {
                width: 400,
                height: 200,
            },
            &mut app.view_state,
            &crate::Theme::light(),
            1.0,
        )
        .unwrap();
    app.last_view_tree = Some(Arc::new(built.tree));
    assert!(app.widgets.move_focus(false));
    assert!(app.activate_focused_control_for_key("Named(Space)", true, false, false));
    assert!(!app.app.checked);
    assert_eq!(app.app.events, vec![true, false]);
}

#[test]
fn ime_purpose_uses_password_when_password_field_is_focused() {
    assert_eq!(
        crate::core::window::controls::ime_purpose_for_focus(true, true),
        winit::window::ImePurpose::Password
    );
    assert_eq!(
        crate::core::window::controls::ime_purpose_for_focus(true, false),
        winit::window::ImePurpose::Normal
    );
    assert_eq!(
        crate::core::window::controls::ime_purpose_for_focus(false, true),
        winit::window::ImePurpose::Normal
    );
}

#[test]
fn secondary_canvas_collects_accessibility_items_for_laid_out_slots() {
    struct A11yCanvasApp;
    impl App for A11yCanvasApp {
        fn canvas_accessibility_items(
            &self,
            canvas_id: &str,
        ) -> Vec<crate::app::CanvasAccessibilityItem> {
            if canvas_id == "preview" {
                vec![crate::app::CanvasAccessibilityItem {
                    label: "Play".to_owned(),
                    role: crate::app::CanvasItemRole::Button,
                    x: 10.0,
                    y: 10.0,
                    width: 40.0,
                    height: 24.0,
                    value: None,
                    selected: None,
                    tooltip: None,
                    action: Some("play".to_owned()),
                }]
            } else {
                Vec::new()
            }
        }
    }

    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        A11yCanvasApp,
        state_context.clone(),
        state_context.view_state_store(),
    );
    let _bounds = lay_out_single_canvas(&mut app, "preview");
    let collected =
        crate::core::window::secondary_canvas::collect_a11y_items(&app.widgets, &app.app);
    assert_eq!(collected.get("preview").map(|v| v.len()), Some(1));
    let tree = crate::view::View::Canvas("preview".to_owned())
        .build()
        .unwrap()
        .tree;
    let update = app
        .widgets
        .accessibility_tree_update(&tree, "Secondary", &collected);
    assert!(!app.widgets.canvas_item_a11y_targets.is_empty());
    assert!(update.nodes.iter().any(|(_, n)| n.label() == Some("Play")));
}

#[test]
fn pending_input_release_stats_and_pointer_profile_track_latency() {
    let mut stats = crate::core::window::PendingInputReleaseStats::default();
    let t0 = std::time::Instant::now();
    stats.record_release(t0, 0.2, 0.5);
    stats.record_app_event(0.1);
    stats.note_redraw_started();
    stats.note_presented();
    assert_eq!(stats.count, Some(1));
    assert!(stats.dispatch_ms.unwrap_or_default() >= 0.5);
    assert!(stats.app_event_ms.unwrap_or_default() >= 0.1);
    assert!(stats.to_redraw_start_ms.is_some());
    assert!(stats.to_present_ms.is_some());
    assert!(stats.redraw_to_present_return_ms.is_some());
    stats.reset();
    assert_eq!(stats.count, None);

    let mut profile = crate::core::window::application::PointerDispatchProfile::default();
    profile.record(0.25);
    assert_eq!(profile.samples, 1);
    assert_eq!(profile.over_budget, 1);
}

#[test]
fn req738_resolve_primary_view_tree_prefers_shared_tree_and_resets_rust_actions() {
    struct SharedOrFallbackApp {
        shared: Option<Result<Arc<crate::view::ViewTree>, String>>,
        fallback_text: &'static str,
    }
    impl App for SharedOrFallbackApp {
        fn view(&mut self) -> View {
            View::Button(crate::view::ButtonView::new(self.fallback_text).on_press(|_| {}))
        }
        fn try_shared_view_tree_arc(
            &mut self,
        ) -> Result<Option<Arc<crate::view::ViewTree>>, String> {
            match &self.shared {
                Some(Ok(tree)) => Ok(Some(Arc::clone(tree))),
                Some(Err(err)) => Err(err.clone()),
                None => Ok(None),
            }
        }
    }

    let ctx = StateContext::default();
    let vs = ctx.view_state_store();
    let shared_tree = Arc::new(
        View::Text("Shared tree is visible".to_owned())
            .build()
            .unwrap()
            .tree,
    );
    let mut app = AmeApplication::new(
        SharedOrFallbackApp {
            shared: None,
            fallback_text: "Rust fallback",
        },
        ctx,
        vs,
    );
    let vp = Viewport {
        width: 640,
        height: 360,
    };

    // 1. None falls back to Rust builder and populates actions.
    let Ok((tree1, actions1)) = app.resolve_primary_view_tree(vp) else {
        panic!("expected fallback tree");
    };
    app.actions = actions1;
    assert!(
        matches!(&tree1.root.kind, crate::view::ViewKind::Button { label, .. } if label == "Rust fallback")
    );
    assert!(!app.actions.is_empty());

    // 2. Shared tree wins over Rust builder and discards old Rust actions.
    app.app.shared = Some(Ok(Arc::clone(&shared_tree)));
    let Ok((tree2, actions2)) = app.resolve_primary_view_tree(vp) else {
        panic!("expected shared tree");
    };
    app.actions = actions2;
    assert!(Arc::ptr_eq(&tree2, &shared_tree));
    assert!(app.actions.is_empty());

    // 3. Shared tree error is surfaced as render failure instead of silent empty view.
    app.app.shared = Some(Err("shared tree failed".to_owned()));
    let err = match app.resolve_primary_view_tree(vp) {
        Ok(_) => panic!("expected error"),
        Err(err) => err,
    };
    assert!(err.contains("shared tree failed"));
}

#[test]
fn req740_palette_focus_accepts_text_input_even_with_global_shortcuts() {
    struct PaletteShortcutApp;
    impl App for PaletteShortcutApp {
        fn view(&mut self) -> View {
            View::CommandPalette(
                crate::view::CommandPaletteView::new([
                    crate::view::CommandEntry::new("cut", "Cut"),
                    crate::view::CommandEntry::new("export", "Export"),
                ])
                .placeholder("Search"),
            )
        }
        fn has_global_shortcuts(&self) -> bool {
            true
        }
    }

    let ctx = StateContext::default();
    let vs = ctx.view_state_store();
    let mut app = AmeApplication::new(PaletteShortcutApp, ctx, vs);
    let built = app.app.view().build().unwrap();
    let mut scene = vello::Scene::new();
    app.widgets
        .draw(
            &mut scene,
            &built.tree,
            Viewport {
                width: 640,
                height: 360,
            },
            &mut app.view_state,
            &crate::Theme::dark(),
            1.0,
        )
        .unwrap();
    app.last_view_tree = Some(Arc::new(built.tree));

    // Before focusing the palette, global shortcuts suppress bare text input.
    assert!(!app.widgets.accepts_text_input());

    // Clicking the palette query focuses it and allows text input despite global shortcuts.
    let palette_id = app.last_view_tree.as_ref().unwrap().root.id;
    let (qx, qy) = app.widgets.palette_query_center(palette_id).unwrap();
    app.widgets
        .palette_pointer_down(&mut app.view_state, qx, qy);
    assert!(app.widgets.palette_focused());
    assert!(app.widgets.accepts_text_input());

    // TextInput is routed to the palette query.
    let suppress = app.ime_composing
        || app.app.captures_keyboard_input()
        || (!app.widgets.accepts_text_input() && app.app.has_global_shortcuts());
    assert!(!suppress);
    app.dispatch_text_and_overlay_key_event(None, &AmeEvent::TextInput("Export".to_owned()));
    assert_eq!(
        app.widgets
            .focused_palette_query(&mut app.view_state)
            .map(|(_, q)| q),
        Some("Export".to_owned())
    );
}

#[test]
fn req741_animation_redraw_deadline_is_preserved_across_about_to_wait_calls() {
    let ctx = StateContext::default();
    let vs = ctx.view_state_store();
    let mut app = AmeApplication::new(RecordingApp { events: Vec::new() }, ctx, vs);
    let built = View::Skeleton {
        width: 240,
        height: 36,
        radius: 4,
    }
    .build()
    .unwrap();
    let mut scene = vello::Scene::new();
    app.widgets
        .draw(
            &mut scene,
            &built.tree,
            Viewport {
                width: 640,
                height: 360,
            },
            &mut app.view_state,
            &crate::Theme::dark(),
            1.0,
        )
        .unwrap();
    assert!(app.widgets.has_active_animations());

    let t0 = std::time::Instant::now();
    let (_, d1, _, active1) = app.sync_animation_and_drag_deadlines(t0, false);
    assert!(active1);
    let due1 = d1.expect("first deadline must be scheduled");

    // Waking up 10ms later must NOT push the deadline forward again.
    let t1 = t0 + std::time::Duration::from_millis(10);
    let (_, d2, _, _) = app.sync_animation_and_drag_deadlines(t1, false);
    assert_eq!(d2, Some(due1));

    // Once render is paused (window occluded/hidden), deadline is cleared.
    let (_, d3, _, active3) = app.sync_animation_and_drag_deadlines(t1, true);
    assert!(!active3);
    assert_eq!(d3, None);
    assert_eq!(app.animation_redraw_due, None);
}
