#![allow(unused_imports)]
use super::*;

/// A host that consumes canvas pointer events and records raw deltas.
struct LockCanvasApp {
    inner: crate::lang::AmeRuntime,
    deltas: Vec<(f64, f64, bool)>,
    clicks: Vec<u32>,
    moves: Vec<usize>,
    phases: Vec<crate::app::CanvasPointerPhase>,
}

impl App for LockCanvasApp {
    fn view(&mut self) -> View {
        App::view(&mut self.inner)
    }
    fn on_canvas_pointer_event(
        &mut self,
        _canvas_id: &str,
        event: crate::app::CanvasPointerEvent,
    ) -> bool {
        self.phases.push(event.phase);
        self.deltas.push((event.delta_x, event.delta_y, event.locked));
        if event.phase == crate::app::CanvasPointerPhase::Down {
            self.clicks.push(event.click_count);
        }
        if event.phase == crate::app::CanvasPointerPhase::Moved {
            self.moves.push(event.coalesced_samples.len());
        }
        true
    }
    fn canvas_accessibility_items(
        &self,
        _canvas_id: &str,
    ) -> Vec<crate::app::CanvasAccessibilityItem> {
        vec![crate::app::CanvasAccessibilityItem {
            label: "EQ".into(),
            role: crate::app::CanvasItemRole::Button,
            x: 10.0,
            y: 10.0,
            width: 120.0,
            height: 80.0,
            value: None,
            selected: None,
            tooltip: Some("Pro-Q 3 (BYPASSED)".into()),
        }]
    }
    fn theme(&self) -> crate::theme::Theme {
        self.inner.theme()
    }
    fn asset_store(&self) -> crate::asset::AssetStore {
        self.inner.asset_store()
    }
    fn try_shared_view_tree_arc(
        &mut self,
    ) -> Result<Option<std::sync::Arc<crate::view::ViewTree>>, String> {
        self.inner.try_shared_view_tree_arc()
    }
}

fn harness() -> UiTestHarness<LockCanvasApp> {
    let runtime = crate::lang::compile(
        "req543.ame",
        r##"
app Req543Canvas {
  window { title: "REQ-543" size: 640, 360 min_size: 420, 240 }
  view {
    Grow(1) { Canvas("viewport_3d") }
  }
}
"##,
    )
    .expect("REQ-543 repro compiles");
    UiTestHarness::new(
        LockCanvasApp {
            inner: runtime,
            deltas: Vec::new(),
            clicks: Vec::new(),
            moves: Vec::new(),
            phases: Vec::new(),
        },
        crate::app::Viewport { width: 640, height: 360 },
    )
    .expect("harness builds")
}

#[test]
fn canvas_pointer_lock_delta_reaches_host_unclamped() {
    let mut harness = harness();
    // Values far outside the viewport are the reason locked mode exists.
    assert!(harness.canvas_pointer_lock_delta("viewport_3d", 4096.0, -8192.0));
    assert_eq!(
        harness.app().deltas,
        vec![(4096.0, -8192.0, true)],
        "raw device motion must not be clamped or re-centred"
    );
}

#[test]
fn canvas_pointer_lock_delta_preserves_order_and_zero_samples() {
    let mut harness = harness();
    assert!(harness.canvas_pointer_lock_delta("viewport_3d", 0.0, 0.0));
    assert!(harness.canvas_pointer_lock_delta("viewport_3d", -12.5, 7.25));
    assert_eq!(
        harness.app().deltas,
        vec![(0.0, 0.0, true), (-12.5, 7.25, true)]
    );
}

#[test]
fn double_click_canvas_delivers_platform_independent_click_counts() {
    let mut harness = harness();
    let consumed = harness
        .double_click_canvas("viewport_3d", 120.0, 80.0, 4.0, -4.0)
        .expect("double click dispatch");
    assert_eq!(consumed, [true, true]);
    assert_eq!(harness.app().clicks, vec![1, 2]);
}

#[test]
fn canvas_moved_batches_coalesce_intermediate_points() {
    let mut harness = harness();
    assert!(harness
        .canvas_moved_batch(
            "viewport_3d",
            &[(10.0, 10.0), (20.0, 20.0), (30.0, 30.0), (40.0, 40.0)],
        )
        .expect("batch dispatch"));
    assert_eq!(harness.app().moves, vec![3]);
}

#[test]
fn canvas_hover_emits_enter_moved_and_leave_phases() {
    let mut harness = harness();
    harness.move_pointer(100.0, 100.0).expect("move onto canvas");
    harness.move_pointer(140.0, 120.0).expect("move inside canvas");
    harness.pointer_leave().expect("leave window");
    assert_eq!(
        harness.app().phases,
        vec![
            crate::app::CanvasPointerPhase::Enter,
            crate::app::CanvasPointerPhase::Moved,
            crate::app::CanvasPointerPhase::Moved,
            crate::app::CanvasPointerPhase::Leave,
        ]
    );
}

#[test]
fn canvas_accessibility_item_tooltip_shows_after_hover_delay() {
    let mut harness = harness();
    harness.move_pointer(60.0, 60.0).expect("move over canvas item");
    assert!(
        harness.painted_tooltip_rect().is_none(),
        "tooltip must wait for hover delay before appearing"
    );
    harness
        .advance_time_by(std::time::Duration::from_millis(600))
        .expect("advance hover timer");
    assert!(
        harness.painted_tooltip_rect().is_some(),
        "canvas item tooltip must paint via shared HoverMachine after delay"
    );
}

#[test]
fn send_back_requested_delivers_back_event_to_app() {
    let mut harness = harness();
    let should_exit = harness
        .send_back_requested()
        .expect("back request dispatches");
    assert!(
        !should_exit,
        "default App::on_back_requested swallows back navigation"
    );
}

#[test]
fn send_app_message_delivers_event_and_rebuilds() {
    let mut harness = harness();
    harness
        .send_app_message("tick")
        .expect("app message dispatches and rebuilds");
}
