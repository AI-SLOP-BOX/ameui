use super::*;
use crate::app::{CanvasGestureEvent, CanvasGestureKind};
use crate::event::{ActionValue, AmeEvent, TouchPhase};

enum PinchScene {
    Empty,
    Canvas,
    GestureSurface,
}

struct PinchTestApp {
    scene: PinchScene,
    consume_canvas: bool,
    canvas_events: Vec<(String, CanvasGestureEvent)>,
    app_events: Vec<AmeEvent>,
}

impl App for PinchTestApp {
    fn view(&mut self) -> View {
        match self.scene {
            PinchScene::Empty => View::VStack(Vec::new()),
            PinchScene::Canvas => View::Canvas("stage".into()).frame(Some(120), Some(80)),
            PinchScene::GestureSurface => View::gesture_surface(
                Some("zoom".into()),
                None,
                None,
                View::Text("zoom".into()).frame(Some(120), Some(80)),
            ),
        }
    }

    fn on_event(&mut self, event: &AmeEvent) {
        self.app_events.push(event.clone());
    }

    fn on_canvas_gesture(&mut self, canvas_id: &str, event: CanvasGestureEvent) -> bool {
        self.canvas_events.push((canvas_id.to_owned(), event));
        self.consume_canvas
    }
}

#[test]
fn pinch_empty_app_reports_zero_consumed_and_uses_phase_deltas() {
    let app = PinchTestApp {
        scene: PinchScene::Empty,
        consume_canvas: false,
        canvas_events: Vec::new(),
        app_events: Vec::new(),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 320,
            height: 240,
        },
    )
    .unwrap();
    let consumed = harness.pinch_gesture_at(100.0, 100.0, 0.25).unwrap();
    assert_eq!(consumed, 0);
    let phases: Vec<(TouchPhase, f64)> = harness
        .app()
        .app_events
        .iter()
        .filter_map(|e| match e {
            AmeEvent::Pinch { delta, phase } => Some((*phase, *delta)),
            _ => None,
        })
        .collect();
    assert_eq!(
        phases,
        vec![
            (TouchPhase::Started, 0.0),
            (TouchPhase::Moved, 0.25),
            (TouchPhase::Ended, 0.0),
        ]
    );
}

#[test]
fn pinch_hits_canvas_and_respects_consumption() {
    for consume_canvas in [true, false] {
        let app = PinchTestApp {
            scene: PinchScene::Canvas,
            consume_canvas,
            canvas_events: Vec::new(),
            app_events: Vec::new(),
        };
        let mut harness = UiTestHarness::new(
            app,
            Viewport {
                width: 320,
                height: 240,
            },
        )
        .unwrap();
        let consumed = harness.pinch_gesture_at(40.0, 30.0, 0.5).unwrap();
        assert_eq!(consumed, if consume_canvas { 3 } else { 0 });
        assert_eq!(harness.app().canvas_events.len(), 3);
        let deltas: Vec<f64> = harness
            .app()
            .canvas_events
            .iter()
            .filter_map(|(_, ev)| match ev.gesture {
                CanvasGestureKind::Pinch { delta, .. } => Some(delta),
                _ => None,
            })
            .collect();
        assert_eq!(deltas, vec![0.0, 0.5, 0.0]);
        let fallback_count = harness
            .app()
            .app_events
            .iter()
            .filter(|e| matches!(e, AmeEvent::Pinch { .. }))
            .count();
        assert_eq!(fallback_count, if consume_canvas { 0 } else { 3 });

        let outside_consumed = harness.pinch_gesture_at(250.0, 200.0, 0.5).unwrap();
        assert_eq!(outside_consumed, 0);
        assert_eq!(harness.app().canvas_events.len(), 3);
    }
}

#[test]
fn pinch_hits_gesture_surface_and_emits_accumulate_action() {
    let app = PinchTestApp {
        scene: PinchScene::GestureSurface,
        consume_canvas: false,
        canvas_events: Vec::new(),
        app_events: Vec::new(),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 320,
            height: 240,
        },
    )
    .unwrap();
    let consumed = harness.pinch_gesture_at(40.0, 30.0, 0.2).unwrap();
    assert_eq!(consumed, 3);
    let values: Vec<f64> = harness
        .app()
        .app_events
        .iter()
        .filter_map(|e| match e {
            AmeEvent::ActionInvoked {
                action_id,
                value: Some(ActionValue::Number(v)),
                ..
            } if action_id
                == &format!("{}zoom", crate::lang::ACCUMULATE_BINDING_ACTION_PREFIX) =>
            {
                Some(*v)
            }
            _ => None,
        })
        .collect();
    assert_eq!(values, vec![0.0, 0.2, 0.0]);
}
