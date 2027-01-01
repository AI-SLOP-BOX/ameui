use super::*;

use crate::event::PointerButton;

struct LockHostApp {
    lock: bool,
    canvas_events: Vec<crate::app::CanvasPointerEvent>,
    host_events: Vec<AmeEvent>,
}

impl App for LockHostApp {
    fn on_event(&mut self, event: &AmeEvent) {
        self.host_events.push(event.clone());
    }

    fn on_canvas_pointer_event(
        &mut self,
        _canvas_id: &str,
        event: crate::app::CanvasPointerEvent,
    ) -> bool {
        self.canvas_events.push(event.clone());
        event.phase == crate::app::CanvasPointerPhase::Down
    }

    fn canvas_pointer_lock_requested(&self, canvas_id: &str) -> bool {
        self.lock && canvas_id == "scene"
    }

    fn canvas_cursor_spec(
        &self,
        _canvas_id: &str,
        _x: f64,
        _y: f64,
    ) -> Option<crate::app::CanvasCursorSpec> {
        Some(crate::app::CanvasCursorSpec::Named("orbit".to_owned()))
    }
}

fn harness(lock: bool) -> AmeApplication<LockHostApp> {
    let context = StateContext::default();
    let mut app = AmeApplication::new(
        LockHostApp {
            lock,
            canvas_events: Vec::new(),
            host_events: Vec::new(),
        },
        context.clone(),
        context.view_state_store(),
    );
    let tree = crate::view::View::Canvas("scene".to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let mut scene = vello::Scene::new();
    app.widgets
        .draw_with_canvas(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 300,
                height: 200,
            },
            &mut app.view_state,
            &crate::theme::Theme::default(),
            1.0,
            |_, _, _| {},
        )
        .expect("canvas lays out");
    app
}

fn press_canvas(app: &mut AmeApplication<LockHostApp>) {
    let bounds = app.widgets.canvas_bounds("scene").expect("canvas bounds");
    let x = f64::from(bounds.x) + 20.0;
    let y = f64::from(bounds.y) + 30.0;
    assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerDown {
        button: PointerButton::Primary,
        x,
        y,
    }));
}

#[test]
fn locked_canvas_receives_raw_unclamped_deltas_and_host_event() {
    let mut app = harness(true);
    press_canvas(&mut app);
    // A headless harness has no native window, so no real grab is installed;
    // simulate the successful `CursorGrabMode::Locked` call.
    app.pointer_gestures.native_pointer_confined = true;

    app.handle_device_mouse_motion((4096.0, -8192.0));

    assert_eq!(
        app.app.host_events,
        vec![AmeEvent::PointerLockDelta {
            delta_x: 4096.0,
            delta_y: -8192.0,
        }]
    );
    let delta = app
        .app
        .canvas_events
        .last()
        .expect("a canvas delta event was delivered");
    assert_eq!(delta.phase, crate::app::CanvasPointerPhase::Moved);
    assert_eq!(delta.delta_x, 4096.0);
    assert_eq!(delta.delta_y, -8192.0);
    assert!(delta.locked);
    assert_eq!(delta.x, 20.0);
    assert_eq!(delta.y, 30.0);
    assert!(app.canvas_pointer_capture.is_some());
}

#[test]
fn non_finite_device_delta_is_dropped_without_touching_app_state() {
    let mut app = harness(true);
    press_canvas(&mut app);
    app.pointer_gestures.native_pointer_confined = true;
    let before = app.app.host_events.len();
    app.handle_device_mouse_motion((f64::NAN, 4.0));
    assert_eq!(app.app.host_events.len(), before);
    assert_eq!(app.app.canvas_events.len(), 1, "only the Down event");
}

#[test]
fn unlocked_canvas_ignores_device_deltas() {
    let mut app = harness(false);
    press_canvas(&mut app);
    app.pointer_gestures.native_pointer_confined = true;
    app.handle_device_mouse_motion((8.0, 9.0));
    assert!(app.app.host_events.is_empty());
    assert_eq!(app.app.canvas_events.len(), 1, "only the Down event");
}

#[test]
fn named_canvas_cursor_spec_is_offered_by_the_host() {
    let app = harness(true);
    assert_eq!(
        app.app.canvas_cursor_spec("scene", 1.0, 2.0),
        Some(crate::app::CanvasCursorSpec::Named("orbit".to_owned()))
    );
}

#[test]
fn cancelling_canvas_capture_releases_native_pointer_grab() {
    let mut app = harness(true);
    press_canvas(&mut app);
    app.pointer_gestures.native_pointer_confined = true;
    app.canvas_pointer_capture = Some(CanvasPointerCapture {
        canvas_id: "missing".to_owned(),
        pointer_id: None,
        kind: crate::app::CanvasPointerKind::Mouse,
        last_x: 0.0,
        last_y: 0.0,
        raw_delta_x: 0.0,
        raw_delta_y: 0.0,
    });
    assert!(app.dispatch_canvas_pointer(&AmeEvent::PointerMoved { x: 4.0, y: 5.0 }));
    assert!(app.canvas_pointer_capture.is_none());
    assert!(!app.pointer_gestures.native_pointer_confined);
    assert!(matches!(
        app.app.canvas_events.last(),
        Some(event) if event.phase == crate::app::CanvasPointerPhase::Cancelled
    ));
}
