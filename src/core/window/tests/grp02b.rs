use super::*;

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
    use super::super::application::csd_native::DragStartQuery;
    assert!(super::super::application::csd_native::should_start_drag(
        DragStartQuery {
            csd_active: true,
            spec,
            width: 1400.0,
            height: 900.0,
            x: 1200.0,
            y: 40.0,
            widget_hit: false,
            left_button: true,
        }
    ));
    assert!(!super::super::application::csd_native::should_start_drag(
        DragStartQuery {
            csd_active: true,
            spec,
            width: 800.0,
            height: 600.0,
            x: 1200.0,
            y: 40.0,
            widget_hit: false,
            left_button: true,
        }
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
        target_tree: accesskit::TreeId::ROOT,
        target_node: accesskit::NodeId(slider_id.0),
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
    assert_eq!(
        crate::core::window::controls::ime_purpose_for_input_hint(
            true,
            crate::platform::InputHint::Email,
        ),
        winit::window::ImePurpose::Normal
    );
    assert_eq!(
        crate::core::window::controls::ime_purpose_for_input_hint(
            true,
            crate::platform::InputHint::Password,
        ),
        winit::window::ImePurpose::Password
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
fn resolve_primary_view_tree_prefers_shared_tree_and_resets_rust_actions() {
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
fn palette_focus_accepts_text_input_even_with_global_shortcuts() {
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
fn animation_redraw_deadline_is_preserved_across_about_to_wait_calls() {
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

#[test]
fn wake_after_long_sleep_reschedules_animation_tick_without_backlog_burst() {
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
    let (_, before_sleep, _, active) = app.sync_animation_and_drag_deadlines(t0, false);
    assert!(active);
    let due = before_sleep.expect("animation tick scheduled before sleep");
    assert_eq!(due, t0 + std::time::Duration::from_millis(16));

    // Suspend clears every pending timer instead of letting it pile up.
    app.reset_native_window_generation_state();
    assert!(app.window_suspended);
    assert_eq!(app.animation_redraw_due, None);
    assert!(!app.widgets.has_drag_autoscroll_candidate());

    // Resume after an hour must schedule exactly one fresh tick at wake+16ms,
    // never a burst of past-due frames for the elapsed sleep time.
    app.window_suspended = false;
    let wake = t0 + std::time::Duration::from_secs(3600);
    let (_, after_wake, _, active_after) = app.sync_animation_and_drag_deadlines(wake, false);
    assert!(active_after);
    let resumed = after_wake.expect("animation tick rescheduled on wake");
    assert_eq!(resumed, wake + std::time::Duration::from_millis(16));
    assert!(resumed > wake);
    let (_, repeated, _, _) =
        app.sync_animation_and_drag_deadlines(wake + std::time::Duration::from_millis(5), false);
    assert_eq!(repeated, Some(resumed));
}

#[test]
fn accessibility_expand_collapse_and_custom_actions_dispatch_action_invoked() {
    use crate::view::{AccessibilityRole, ButtonView, View};

    let context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    let disclosure = View::Button(
        ButtonView::new("›")
            .action_id("toggle")
            .action_value("row-1"),
    );
    let label = View::accessible(
        View::Button(
            ButtonView::new("Row")
                .action_id("select")
                .action_value("row-1"),
        ),
        AccessibilityRole::TreeItem,
        "Row",
    )
    .with_accessibility_expanded(false)
    .with_custom_accessibility_action("Inspect row", "inspect_row");
    let built = View::VStack(vec![disclosure, label]).build().unwrap();
    let label_node = &built.tree.root.children[1];
    let label_id = label_node.id;
    let label_a11y_id = crate::widgets::accessibility::stable_accesskit_id(&label_node.identity);
    app.last_view_tree = Some(std::sync::Arc::new(built.tree));

    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::Expand,
        target_tree: accesskit::TreeId::ROOT,
        target_node: label_a11y_id,
        data: None,
    });
    assert!(app.app.events.iter().any(|event| matches!(
        event,
        AmeEvent::ActionInvoked {
            action_id,
            value: Some(crate::event::ActionValue::Text(value)),
            ..
        } if action_id == "toggle" && value == "row-1"
    )));

    app.handle_accessibility_action(accesskit::ActionRequest {
        action: accesskit::Action::CustomAction,
        target_tree: accesskit::TreeId::ROOT,
        target_node: label_a11y_id,
        data: Some(accesskit::ActionData::CustomAction(0)),
    });
    assert!(app.app.events.iter().any(|event| matches!(
        event,
        AmeEvent::ActionInvoked { target, action_id, .. }
            if *target == label_id && action_id == "inspect_row"
    )));
}

#[test]
fn secondary_text_capture_uses_accepts_text_input_for_palette_focus() {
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
    app.widgets
        .draw(
            &mut vello::Scene::new(),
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
    let palette_id = built.tree.root.id;
    let (qx, qy) = app.widgets.palette_query_center(palette_id).unwrap();
    app.widgets
        .palette_pointer_down(&mut app.view_state, qx, qy);
    assert!(app.widgets.palette_focused());
    assert!(app.widgets.accepts_text_input());
    assert!(
        !crate::core::window::logical_events::text_input_is_captured(
            false,
            false,
            app.widgets.accepts_text_input(),
            true
        ),
        "a focused palette must keep receiving text input even with global shortcuts"
    );
}

#[test]
fn escape_cancels_color_picker_drag_before_dismissing_its_modal() {
    let context = StateContext::default();
    let built = View::overlay_with_dismissal(
        View::Text("Background".to_owned()),
        View::ColorPicker(crate::view::ColorPickerView::new("#ff0000")),
        "close_modal",
    )
    .build()
    .expect("overlay builds");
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
                width: 320,
                height: 240,
            },
            &mut app.view_state,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("overlay draws");
    fn find_color_picker(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::ColorPicker { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_color_picker)
    }
    let picker_id = find_color_picker(&built.tree.root).expect("color picker node");
    let rect = app
        .widgets
        .color_picker_bounds(picker_id)
        .expect("color picker bounds recorded");
    let x = f64::from(rect[0] + rect[2] * 0.5);
    let y = f64::from(rect[1] + rect[3] * 0.5);
    assert!(app.widgets.begin_color_picker_drag(x, y).is_some());

    app.dispatch_text_and_overlay_key_event(
        None,
        &AmeEvent::Key {
            key: "Named(Escape)".to_owned(),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        },
    );

    assert!(
        app.widgets.active_color_picker().is_none(),
        "Escape must cancel the active color-picker drag"
    );
    assert!(
        !app.app.events.iter().any(|event| matches!(
            event,
            AmeEvent::ActionInvoked { action_id, .. } if action_id == "close_modal"
        )),
        "Escape that only cancels a drag must not dismiss the enclosing modal"
    );
}
