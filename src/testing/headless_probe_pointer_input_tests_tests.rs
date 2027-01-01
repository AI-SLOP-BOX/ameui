use super::*;
use crate::view::View;

struct PointerCaptureApp {
    events: Vec<crate::app::CanvasPointerEvent>,
}

impl App for PointerCaptureApp {
    fn view(&mut self) -> View {
        View::canvas("probe.input").frame(None, Some(120))
    }

    fn on_canvas_pointer_event(
        &mut self,
        canvas_id: &str,
        event: crate::app::CanvasPointerEvent,
    ) -> bool {
        if canvas_id == "probe.input" {
            self.events.push(event);
            return true;
        }
        false
    }
}

#[test]
fn harness_can_send_pressure_tilt_and_pointer_id() {
    let mut harness = UiTestHarness::new(
        PointerCaptureApp { events: Vec::new() },
        Viewport {
            width: 320,
            height: 240,
        },
    )
    .unwrap();
    let mut input = CanvasPointerInput::mouse(
        crate::app::CanvasPointerPhase::Down,
        12.0,
        34.0,
        crate::event::KeyModifiers::default(),
    );
    input.pressure = Some(0.5);
    input.tilt = Some([0.3, -0.2]);
    input.pointer_id = Some(7);
    input.kind = Some(crate::app::CanvasPointerKind::Stylus);
    harness.canvas_pointer_with("probe.input", input).unwrap();
    let event = harness.app().events.last().expect("pointer event recorded");
    assert_eq!(event.pressure, Some(0.5));
    assert_eq!(event.tilt, Some([0.3, -0.2]));
    assert_eq!(event.pointer_id, Some(7));
    assert_eq!(event.kind, crate::app::CanvasPointerKind::Stylus);
    assert_eq!((event.x, event.y), (12.0, 34.0));
}

#[test]
fn existing_canvas_pointer_api_stays_source_compatible() {
    let mut harness = UiTestHarness::new(
        PointerCaptureApp { events: Vec::new() },
        Viewport {
            width: 320,
            height: 240,
        },
    )
    .unwrap();
    harness
        .canvas_pointer(
            "probe.input",
            crate::app::CanvasPointerPhase::Moved,
            5.0,
            6.0,
            crate::event::KeyModifiers::default(),
        )
        .unwrap();
    let event = harness.app().events.last().expect("pointer event recorded");
    assert_eq!(event.kind, crate::app::CanvasPointerKind::Mouse);
    assert_eq!(event.pointer_id, None);
    assert_eq!(event.tilt, None);
}
