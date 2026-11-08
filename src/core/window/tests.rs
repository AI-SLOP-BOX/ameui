#[cfg(test)]
use super::*;
use crate::{
    event::AmeEvent,
    view::{ButtonView, CheckboxView, TextAreaView, View},
};
use winit::dpi::PhysicalSize;

#[test]
fn explicit_positions_are_treated_as_restorable_floating_placements() {
    assert!(is_floating_placement(Some(WindowPlacement::BottomRight)));
    assert!(is_floating_placement(Some(WindowPlacement::AtPhysical {
        x: 400,
        y: 250
    })));
    assert!(!is_floating_placement(Some(WindowPlacement::Current)));
    assert!(!is_floating_placement(Some(WindowPlacement::Restore)));
    assert!(!is_floating_placement(None));
}

#[test]
fn pending_interaction_keeps_first_release_and_aggregates_releases_before_present() {
    let started_at = Instant::now();
    let mut pending = PendingInteraction::new(started_at);
    pending.record_primary_release(started_at, started_at + Duration::from_millis(2), 3.0, 5.0);
    pending.record_primary_release(
        started_at + Duration::from_millis(10),
        started_at + Duration::from_millis(12),
        4.0,
        6.0,
    );

    assert_eq!(pending.started_at, started_at);
    assert_eq!(pending.pre_dispatch_ms, 4.0);
    assert_eq!(pending.dispatch_ms, 18.0);
    assert_eq!(pending.app_event_ms, 7.0);
    assert_eq!(pending.widget_dispatch_ms, 11.0);
}

#[test]
fn text_click_count_requires_same_field_time_and_position() {
    let started = Instant::now();
    let click = |at, x, y, field_id, count| TextClickState {
        at,
        x,
        y,
        field_id,
        count,
    };

    let field_a = crate::view::ViewId(7);
    let field_b = crate::view::ViewId(8);
    let first = click(started, 20.0, 30.0, field_a, 1);
    assert_eq!(
        next_text_click_count(
            Some(first),
            field_a,
            22.0,
            30.0,
            started + Duration::from_millis(500)
        ),
        2,
        "the inclusive time and distance limits still count as a double click"
    );
    assert_eq!(
        next_text_click_count(
            Some(first),
            field_b,
            20.0,
            30.0,
            started + Duration::from_millis(100)
        ),
        1,
        "clicks in a different text field start a new sequence"
    );
    assert_eq!(
        next_text_click_count(
            Some(first),
            field_a,
            24.01,
            30.0,
            started + Duration::from_millis(100)
        ),
        1,
        "clicks farther than four logical pixels start a new sequence"
    );
    assert_eq!(
        next_text_click_count(
            Some(first),
            field_a,
            20.0,
            30.0,
            started + Duration::from_millis(501)
        ),
        1,
        "clicks after the double-click interval start a new sequence"
    );
}

#[test]
fn text_click_count_cycles_triple_clicks_back_to_single_click() {
    let started = Instant::now();
    let first = TextClickState {
        at: started,
        x: 20.0,
        y: 30.0,
        field_id: crate::view::ViewId(7),
        count: 1,
    };
    let second = TextClickState {
        at: started + Duration::from_millis(100),
        count: 2,
        ..first
    };
    let third = TextClickState {
        at: started + Duration::from_millis(200),
        count: 3,
        ..first
    };

    let field_id = crate::view::ViewId(7);
    assert_eq!(
        next_text_click_count(Some(first), field_id, 20.0, 30.0, second.at),
        2
    );
    assert_eq!(
        next_text_click_count(Some(second), field_id, 20.0, 30.0, third.at),
        3
    );
    assert_eq!(
        next_text_click_count(
            Some(third),
            field_id,
            20.0,
            30.0,
            started + Duration::from_millis(300)
        ),
        1,
        "a fourth click begins a new sequence instead of remaining stuck at triple-click"
    );
}

#[test]
fn pointer_positions_convert_between_client_and_desktop_spaces() {
    let origin = PhysicalPosition::new(-1920, 120);
    let desktop = desktop_position_from_client(origin, PhysicalPosition::new(10.4, 20.6))
        .expect("finite cursor position converts");
    assert_eq!(desktop, (-1910, 141));
    assert_eq!(
        logical_position_in_window(desktop, origin, 2.0),
        (5.0, 10.5)
    );
    assert_eq!(
        desktop_position_from_client(origin, PhysicalPosition::new(f64::NAN, 0.0)),
        None
    );
}

#[test]
fn floating_window_restore_keeps_offscreen_windows_reachable_on_nearest_monitor() {
    let monitors = [
        (
            PhysicalPosition::new(-1920, 0),
            PhysicalSize::new(1920, 1080),
        ),
        (PhysicalPosition::new(0, 0), PhysicalSize::new(2560, 1440)),
    ];
    let restored = keep_window_reachable(
        PhysicalPosition::new(-5000, 1000),
        PhysicalSize::new(800, 600),
        monitors,
    );
    assert_eq!(restored, PhysicalPosition::new(-2656, 1000));
    let visible_width = (restored.x + 800).min(-1920 + 1920) - restored.x.max(-1920);
    let visible_height = (restored.y + 600).min(1080) - restored.y.max(0);
    assert!(visible_width >= 64);
    assert!(visible_height >= 48);
}

#[test]
fn valid_negative_monitor_positions_and_reachable_partial_placements_are_preserved() {
    let monitor = (
        PhysicalPosition::new(-1920, 0),
        PhysicalSize::new(1920, 1080),
    );
    let requested = PhysicalPosition::new(-1800, 120);
    assert_eq!(
        keep_window_reachable(requested, PhysicalSize::new(900, 700), [monitor]),
        requested
    );

    let partly_visible = PhysicalPosition::new(2496, 1392);
    assert_eq!(
        keep_window_reachable(
            partly_visible,
            PhysicalSize::new(800, 600),
            [(PhysicalPosition::new(0, 0), PhysicalSize::new(2560, 1440),)]
        ),
        partly_visible
    );
}

#[test]
fn window_placement_is_unchanged_when_monitor_geometry_is_unavailable() {
    let requested = PhysicalPosition::new(-4000, 3000);
    assert_eq!(
        keep_window_reachable(requested, PhysicalSize::new(800, 600), []),
        requested
    );
}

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

struct RecordingApp {
    events: Vec<AmeEvent>,
}

#[derive(Default)]
struct MemoryClipboard {
    text: Option<String>,
    fail_writes: bool,
}

impl ClipboardAccess for MemoryClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        Ok(self.text.clone())
    }

    fn set_text(&mut self, text: String) -> Result<(), String> {
        if self.fail_writes {
            return Err("clipboard is read-only".to_owned());
        }
        self.text = Some(text);
        Ok(())
    }
}

impl App for RecordingApp {
    fn on_event(&mut self, event: &AmeEvent) {
        self.events.push(event.clone());
    }
}

#[derive(Default)]
struct OutsideDropRecordingApp {
    released: Vec<(String, i32, i32)>,
}

impl App for OutsideDropRecordingApp {
    fn on_internal_drop_released_outside(&mut self, payload: &str, desktop_x: i32, desktop_y: i32) {
        self.released
            .push((payload.to_owned(), desktop_x, desktop_y));
    }
}

#[test]
fn unhandled_managed_release_reaches_the_source_app_with_desktop_position() {
    let state_context = StateContext::default();
    let mut source = AmeApplication::new_with_id(
        OutsideDropRecordingApp::default(),
        state_context.clone(),
        state_context.view_state_store(),
        1,
    );
    source.managed_window_group = true;
    let mut group = AmeWindowGroup {
        apps: vec![source],
        window_keys: HashMap::from([("main".to_owned(), 1)]),
        modal_parent_apps: HashMap::new(),
        managed_drag: Some(ManagedPointerDrag {
            source_app_id: 1,
            payload: "dock.panel.scene".to_owned(),
            preview_app_id: None,
            last_activity: Instant::now(),
        }),
        state_context: Some(state_context),
        window_manager: None,
        window_factory: None,
        next_app_id: 2,
        event_loop_proxy: None,
    };

    group.finish_managed_drop_at(1, (-420, 180));

    assert!(group.managed_drag.is_none());
    assert_eq!(
        group.apps[0].app.released,
        [("dock.panel.scene".to_owned(), -420, 180)]
    );
}

#[test]
fn closing_a_modal_child_releases_its_parent_window() {
    let state_context = StateContext::default();
    let parent = AmeApplication::new_with_id(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
        1,
    );
    let child = AmeApplication::new_with_id(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
        2,
    );
    let mut group = AmeWindowGroup {
        apps: vec![parent, child],
        window_keys: HashMap::from([("main".to_owned(), 1), ("confirm".to_owned(), 2)]),
        modal_parent_apps: HashMap::from([(2, 1)]),
        managed_drag: None,
        state_context: Some(state_context),
        window_manager: None,
        window_factory: None,
        next_app_id: 3,
        event_loop_proxy: None,
    };

    assert!(group.has_open_modal_child(1));
    group.remove_window_key(2);
    assert!(!group.has_open_modal_child(1));
    assert!(group.window_keys.contains_key("main"));
}

#[test]
fn managed_pointer_drag_routes_to_a_sibling_window_drop_target() {
    use crate::{
        app::Viewport,
        event::{ActionValue, DropPosition},
        view::{ButtonView, DropAccept, View, ViewId, ViewKind, ViewNode},
    };

    fn find_node(node: &ViewNode, drag_source: bool) -> Option<ViewId> {
        let matches = if drag_source {
            matches!(node.kind, ViewKind::DragSource { .. })
        } else {
            matches!(node.kind, ViewKind::DropTarget { .. })
        };
        matches.then_some(node.id).or_else(|| {
            node.children
                .iter()
                .find_map(|child| find_node(child, drag_source))
        })
    }

    let state_context = StateContext::default();
    let mut source = AmeApplication::new_with_id(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
        1,
    );
    source.managed_window_group = true;
    let source_tree = View::drag_source(
        "dock.panel",
        "scene",
        View::Button(ButtonView::new("Scene")),
    )
    .build()
    .expect("source tree builds")
    .tree;
    source
        .runtime
        .widgets
        .draw(
            &mut Scene::new(),
            &source_tree,
            Viewport {
                width: 240,
                height: 160,
            },
            &mut source.runtime.view_state,
            &crate::theme::Theme::default(),
            1.0,
        )
        .expect("source tree lays out");
    let source_id = find_node(&source_tree.root, true).expect("drag source node exists");
    let source_bounds = source
        .runtime
        .widgets
        .layout_bounds(source_id)
        .expect("drag source bounds exist");
    let source_origin = source
        .runtime
        .widgets
        .layout_origin()
        .expect("source layout origin exists");
    let start_x = f64::from(source_origin[0] + source_bounds[0] + source_bounds[2] * 0.5);
    let start_y = f64::from(source_origin[1] + source_bounds[1] + source_bounds[3] * 0.5);
    assert!(source.runtime.widgets.begin_pointer_drag(start_x, start_y));
    assert!(
        source
            .runtime
            .widgets
            .update_pointer_drag(start_x + 8.0, start_y)
            .is_some()
    );
    source.handle_pointer_left();
    assert_eq!(
        source
            .runtime
            .widgets
            .active_pointer_drag_payload()
            .as_deref(),
        Some("scene")
    );

    let mut destination = AmeApplication::new_with_id(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
        2,
    );
    destination.managed_window_group = true;
    let destination_tree = View::drop_target_with_options(
        "dock.group.inspector",
        vec![DropAccept::Internal],
        crate::view::DropPreview::Dock,
        View::Card(vec![View::Text("Inspector".to_owned())]),
    )
    .build()
    .expect("destination tree builds")
    .tree;
    destination
        .runtime
        .widgets
        .draw(
            &mut Scene::new(),
            &destination_tree,
            Viewport {
                width: 320,
                height: 220,
            },
            &mut destination.runtime.view_state,
            &crate::theme::Theme::default(),
            1.0,
        )
        .expect("destination tree lays out");
    let target_id = find_node(&destination_tree.root, false).expect("drop target node exists");
    let target_bounds = destination
        .runtime
        .widgets
        .layout_bounds(target_id)
        .expect("drop target bounds exist");
    let target_origin = destination
        .runtime
        .widgets
        .layout_origin()
        .expect("destination layout origin exists");
    let target_x = f64::from(target_origin[0] + target_bounds[0] + target_bounds[2] * 0.5);
    let target_y = f64::from(target_origin[1] + target_bounds[1] + target_bounds[3] * 0.5);

    let mut group = AmeWindowGroup {
        apps: vec![source, destination],
        window_keys: HashMap::from([("main".to_owned(), 1), ("inspector".to_owned(), 2)]),
        modal_parent_apps: HashMap::new(),
        managed_drag: None,
        state_context: Some(state_context),
        window_manager: None,
        window_factory: None,
        next_app_id: 3,
        event_loop_proxy: None,
    };
    group.refresh_managed_pointer_drag(1);
    group.route_managed_pointer_move(2, target_x, target_y);

    let (target, action, payload, position) = group.apps[1]
        .runtime
        .widgets
        .external_internal_drop_target_at(target_x, target_y)
        .expect("sibling window drop target receives the active payload");
    assert_eq!(payload, "scene");
    assert_eq!(position, DropPosition::Inside);
    group.apps[1].notify_drop_action(target, action, payload, position);
    assert!(matches!(
        group.apps[1].app.events.as_slice(),
        [AmeEvent::ActionInvoked {
            action_id,
            value: Some(ActionValue::Drop { payload, position: DropPosition::Inside }),
            ..
        }] if action_id == "dock.group.inspector" && payload == "scene"
    ));

    group.clear_managed_pointer_drag();
    assert!(group.managed_drag.is_none());
    assert_eq!(
        group.apps[0].runtime.widgets.active_pointer_drag_payload(),
        None
    );
    assert_eq!(
        group.apps[1]
            .runtime
            .widgets
            .external_internal_drop_target_at(target_x, target_y),
        None
    );
}

struct RecordingCanvasScrollApp {
    events: Vec<crate::app::CanvasScrollEvent>,
    consume: bool,
}

impl App for RecordingCanvasScrollApp {
    fn on_canvas_scroll(&mut self, _canvas_id: &str, event: crate::app::CanvasScrollEvent) -> bool {
        self.events.push(event);
        self.consume
    }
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
    let tree = View::Canvas("scene".to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let mut scene = vello::Scene::new();
    app.runtime
        .widgets
        .draw_with_canvas(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 300,
                height: 200,
            },
            &mut app.runtime.view_state,
            &crate::theme::Theme::default(),
            1.0,
            |_, _, _| {},
        )
        .expect("canvas lays out");
    let bounds = app
        .runtime
        .widgets
        .canvas_bounds("scene")
        .expect("canvas bounds recorded");
    app.runtime.pointer_position = Some((f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0));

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

struct RecordingCanvasGestureApp {
    events: Vec<crate::app::CanvasGestureEvent>,
    consume: bool,
}

impl App for RecordingCanvasGestureApp {
    fn on_canvas_gesture(
        &mut self,
        _canvas_id: &str,
        event: crate::app::CanvasGestureEvent,
    ) -> bool {
        self.events.push(event);
        self.consume
    }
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
    let tree = View::Canvas("scene".to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let mut scene = vello::Scene::new();
    app.runtime
        .widgets
        .draw_with_canvas(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 300,
                height: 200,
            },
            &mut app.runtime.view_state,
            &crate::theme::Theme::default(),
            1.0,
            |_, _, _| {},
        )
        .expect("canvas lays out");
    let bounds = app
        .runtime
        .widgets
        .canvas_bounds("scene")
        .expect("canvas bounds recorded");
    app.runtime.pointer_position = Some((f64::from(bounds.x) + 17.0, f64::from(bounds.y) + 23.0));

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

struct RecordingCanvasKeyboardApp {
    keys: Vec<crate::app::CanvasKeyEvent>,
    focus: Vec<bool>,
    ime: Vec<crate::app::CanvasImeEvent>,
}

impl App for RecordingCanvasKeyboardApp {
    fn on_canvas_pointer_event(
        &mut self,
        _canvas_id: &str,
        event: crate::app::CanvasPointerEvent,
    ) -> bool {
        event.phase == crate::app::CanvasPointerPhase::Down
    }

    fn on_canvas_focus_changed(&mut self, _canvas_id: &str, focused: bool) {
        self.focus.push(focused);
    }

    fn on_canvas_key_event(&mut self, _canvas_id: &str, event: crate::app::CanvasKeyEvent) -> bool {
        self.keys.push(event);
        true
    }

    fn on_canvas_ime_event(&mut self, _canvas_id: &str, event: crate::app::CanvasImeEvent) -> bool {
        self.ime.push(event);
        true
    }

    fn canvas_ime_cursor_area(&self, _canvas_id: &str) -> Option<(f64, f64, f64, f64)> {
        Some((10.0, 20.0, 2.0, 16.0))
    }
}

#[test]
fn canvas_pointer_focus_routes_keys_and_clears_when_clicking_outside() {
    let state_context = StateContext::default();
    let mut app = AmeApplication::new(
        RecordingCanvasKeyboardApp {
            keys: Vec::new(),
            focus: Vec::new(),
            ime: Vec::new(),
        },
        state_context.clone(),
        state_context.view_state_store(),
    );
    let tree = View::Canvas("scene".to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let mut scene = vello::Scene::new();
    app.runtime
        .widgets
        .draw_with_canvas(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 300,
                height: 200,
            },
            &mut app.runtime.view_state,
            &crate::theme::Theme::default(),
            1.0,
            |_, _, _| {},
        )
        .expect("canvas lays out");
    let bounds = app
        .runtime
        .widgets
        .canvas_bounds("scene")
        .expect("canvas bounds recorded");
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

    // IME preedit and commit route to the focused canvas slot.
    assert!(app.dispatch_canvas_ime(&AmeEvent::ImePreedit {
        text: "kana".to_owned(),
        cursor_range: Some((0, 4)),
    }));
    assert!(app.dispatch_canvas_ime(&AmeEvent::ImeCommit("仮名".to_owned())));
    assert_eq!(
        app.app.ime,
        vec![
            crate::app::CanvasImeEvent::Preedit {
                text: "kana".to_owned(),
                cursor_range: Some((0, 4)),
            },
            crate::app::CanvasImeEvent::Commit("仮名".to_owned()),
        ]
    );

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
    assert_eq!(app.app.focus, [true, false]);
    assert!(!app.dispatch_canvas_key(&AmeEvent::Key {
        key: "a".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers::default(),
    }));
}

#[test]
fn failed_managed_window_initialization_only_removes_that_window() {
    let state_context = StateContext::default();
    let active_state = state_context.view_state_store();
    let mut survivor = AmeApplication::new_with_id(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        active_state,
        1,
    );
    survivor.exit_on_close = false;
    let mut failed = AmeApplication::new_with_id(
        RecordingApp { events: Vec::new() },
        state_context.clone(),
        state_context.view_state_store(),
        2,
    );
    failed.exit_on_close = false;
    failed.close_requested = true;

    let mut group = AmeWindowGroup {
        apps: vec![survivor, failed],
        window_keys: HashMap::from([("main".to_owned(), 1), ("inspector".to_owned(), 2)]),
        modal_parent_apps: HashMap::new(),
        managed_drag: None,
        state_context: Some(state_context),
        window_manager: None,
        window_factory: None,
        next_app_id: 3,
        event_loop_proxy: None,
    };

    assert!(!group.prune_failed_apps());
    assert_eq!(group.apps.len(), 1);
    assert_eq!(group.apps[0].app_id, 1);
    assert_eq!(group.window_keys, HashMap::from([("main".to_owned(), 1)]));
    assert!(group.apps[0].app.events.is_empty());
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
fn surface_retries_are_bounded_to_one_attempt_per_frame_interval() {
    let now = Instant::now();
    assert_eq!(
        surface_retry_deadline(now),
        now + std::time::Duration::from_millis(16)
    );
}

#[test]
fn enter_is_not_submitted_while_ime_is_composing() {
    assert!(!should_submit_enter("Named(Enter)", true, false, true));
    assert!(should_submit_enter("Named(Enter)", true, false, false));
    assert!(!should_submit_enter("Named(Enter)", false, false, false));
    assert!(!should_submit_enter("Named(Enter)", true, true, false));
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
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.runtime
        .widgets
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
    assert!(app.runtime.widgets.move_focus(false));
    assert!(
        app.runtime
            .widgets
            .edit_key(
                "Named(ArrowLeft)",
                KeyModifiers {
                    shift: true,
                    ..Default::default()
                }
            )
            .is_none()
    );
    assert_eq!(app.runtime.widgets.selected_text().as_deref(), Some("る"));
    assert!(
        app.runtime
            .widgets
            .update_preedit("変更中".to_owned(), Some((0, 3)))
    );
    app.runtime.ime_enabled = true;
    app.runtime.ime_composing = true;

    app.handle_focus_lost();

    assert!(!app.runtime.ime_composing);
    assert!(!app.runtime.ime_enabled);
    assert!(app.runtime.widgets.has_text_focus());
    assert_eq!(
        app.runtime.widgets.focused_text_value().as_deref(),
        Some(value)
    );
    assert_eq!(app.runtime.widgets.selected_text().as_deref(), Some("る"));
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
            .on_change(move |text| callback.set(text))
            .change_action_id("document.rename"),
    )
    .build()
    .expect("view builds");
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.runtime.actions = built.actions;
    app.runtime
        .widgets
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
    assert!(app.runtime.widgets.move_focus(false));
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
    assert_eq!(app.runtime.widgets.edit_key("a", primary), None);
    app.runtime.clipboard = Some(Box::new(MemoryClipboard::default()));

    app.runtime.ime_enabled = true;
    app.runtime.ime_composing = false;
    assert!(app.handle_clipboard_event(&AmeEvent::Key {
        key: "c".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: primary,
    }));
    app.runtime.ime_composing = true;
    assert!(!app.handle_clipboard_event(&AmeEvent::Key {
        key: "c".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: primary,
    }));
    app.runtime.ime_composing = false;

    assert!(app.handle_clipboard_shortcut("c", primary));
    assert_eq!(
        app.runtime
            .clipboard
            .as_mut()
            .unwrap()
            .get_text()
            .unwrap()
            .as_deref(),
        Some("Ame UI")
    );
    app.runtime.clipboard = Some(Box::new(MemoryClipboard {
        text: None,
        fail_writes: true,
    }));
    assert!(app.handle_clipboard_shortcut("x", primary));
    assert_eq!(value.get(), "Ame UI", "failed copy must not delete text");
    assert!(app.app.events.contains(&AmeEvent::ClipboardFailed {
        operation: ClipboardOperation::Cut,
        message: "clipboard is read-only".to_owned(),
    }));
    app.runtime.clipboard = Some(Box::new(MemoryClipboard::default()));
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

#[test]
fn accessibility_set_value_updates_the_bound_text_field_state() {
    let context = StateContext::default();
    let value = context.state("old value".to_owned());
    let callback = value.clone();
    let built = View::TextField(
        crate::view::TextFieldView::new(value.get(), "Document name")
            .on_change(move |text| callback.set(text))
            .change_action_id("document.rename"),
    )
    .build()
    .expect("text field builds");
    let id = built.tree.root.id;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.runtime.actions = built.actions;
    app.runtime
        .widgets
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
        .expect("text field lays out for accessibility actions");

    app.handle_accessibility_action(accesskit::ActionRequest {
        target: accesskit::NodeId(id.0 + 1),
        action: accesskit::Action::SetValue,
        data: Some(accesskit::ActionData::Value(
            "renamed from screen reader".into(),
        )),
    });

    assert_eq!(value.get(), "renamed from screen reader");
    assert!(app.app.events.iter().any(|event| matches!(
        event,
        AmeEvent::TextFieldChanged(target, text)
            if *target == id && text == "renamed from screen reader"
    )));
}

#[test]
fn accessibility_set_value_is_ignored_for_non_text_controls() {
    let context = StateContext::default();
    let built = View::Button(ButtonView::new("Save"))
        .build()
        .expect("button builds");
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));

    app.handle_accessibility_action(accesskit::ActionRequest {
        target: accesskit::NodeId(built.tree.root.id.0 + 1),
        action: accesskit::Action::SetValue,
        data: Some(accesskit::ActionData::Value("unexpected".into())),
    });

    assert!(app.app.events.is_empty());
}

#[test]
fn accessibility_text_selection_updates_the_focused_editor_by_grapheme() {
    let context = StateContext::default();
    let built = View::TextField(crate::view::TextFieldView::new("a🙂e\u{301}", "Text"))
        .build()
        .expect("text field builds");
    let id = built.tree.root.id;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.runtime
        .widgets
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
        .expect("text field lays out for accessibility actions");
    let text_run = crate::widgets::WidgetRenderer::accessibility_text_run_id(id);

    app.handle_accessibility_action(accesskit::ActionRequest {
        target: accesskit::NodeId(id.0 + 1),
        action: accesskit::Action::SetTextSelection,
        data: Some(accesskit::ActionData::SetTextSelection(
            accesskit::TextSelection {
                anchor: accesskit::TextPosition {
                    node: text_run,
                    character_index: 1,
                },
                focus: accesskit::TextPosition {
                    node: text_run,
                    character_index: 3,
                },
            },
        )),
    });

    assert_eq!(
        app.runtime.widgets.selected_text().as_deref(),
        Some("🙂e\u{301}")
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
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.runtime.actions = built.actions;
    let mut states = context.view_state_store();
    app.runtime
        .widgets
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
    assert!(app.runtime.widgets.move_focus(false));
    assert_eq!(app.runtime.widgets.focused_button_id(), Some(id));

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
    app.runtime.last_view_tree = Some(Arc::new(rebuilt.tree.clone()));
    app.runtime.actions = rebuilt.actions;
    app.runtime
        .widgets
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
fn enter_activates_a_tab_focused_selection_item_and_reports_its_selection_value() {
    let context = StateContext::default();
    let built = View::selection_item(
        View::Text("Layer 1".to_owned()),
        "layers",
        "layer-1",
        "layers.select",
        false,
    )
    .build()
    .expect("selection item builds");
    let id = built.tree.root.id;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.runtime.actions = built.actions;
    let mut states = context.view_state_store();
    app.runtime
        .widgets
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
        .expect("selection item draws");

    assert!(app.runtime.widgets.move_focus(false));
    assert_eq!(app.runtime.widgets.focused_button_id(), Some(id));
    assert!(app.activate_focused_control_for_key("Named(Enter)", true, false, false));
    assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
        target: id,
        action_id: "layers.select".to_owned(),
        value: Some(event::ActionValue::Selection {
            group: "layers".to_owned(),
            key: "layer-1".to_owned(),
            mode: event::SelectionMode::Replace,
            anchor_key: None,
        }),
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
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.runtime.actions = built.actions;
    app.runtime
        .widgets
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
    assert!(app.runtime.widgets.move_focus(false));

    assert!(app.activate_focused_control_for_key("Named(Enter)", true, false, false));
    assert!(app.activate_focused_control_for_key("Named(Space)", true, false, false));
    assert!(app.runtime.widgets.release_focused_button());
    assert!(saved.get());
    assert!(app.app.events.contains(&AmeEvent::ButtonClicked(id)));
    assert!(app.app.events.contains(&AmeEvent::ActionInvoked {
        target: id,
        action_id: "document.save".to_owned(),
        value: None,
    }));
}

#[test]
fn accessibility_set_value_updates_editor_and_publishes_text_change() {
    let context = StateContext::default();
    let value = context.state("old value".to_owned());
    let callback = value.clone();
    let built = View::TextField(
        crate::view::TextFieldView::new(value.get(), "Document name")
            .on_change(move |text| callback.set(text))
            .change_action_id("document.rename"),
    )
    .build()
    .expect("text field builds");
    let id = built.tree.root.id;
    let mut app = AmeApplication::new(
        RecordingApp { events: Vec::new() },
        context.clone(),
        context.view_state_store(),
    );
    app.runtime.last_view_tree = Some(Arc::new(built.tree.clone()));
    app.runtime.actions = built.actions;
    app.runtime
        .widgets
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
        .expect("text field lays out");

    app.handle_accessibility_action(accesskit::ActionRequest {
        target: accesskit::NodeId(id.0 + 1),
        action: accesskit::Action::SetValue,
        data: Some(accesskit::ActionData::Value(
            "renamed from screen reader".into(),
        )),
    });

    let action_values: Vec<_> = app
        .app
        .events
        .iter()
        .filter_map(|event| match event {
            AmeEvent::ActionInvoked { value, .. } => value.clone(),
            _ => None,
        })
        .collect();
    let widget_value = app.runtime.widgets.focused_text_value();
    assert_eq!(value.get(), "renamed from screen reader");
    assert_eq!(
        widget_value.as_deref(),
        Some("renamed from screen reader"),
        "the widget editor must hold the screen-reader value"
    );
    assert!(
        action_values.iter().any(|value| matches!(
            value,
            event::ActionValue::Text(text) if text == "renamed from screen reader"
        )),
        "TextChange action must carry the new text, got {action_values:?}"
    );
}
