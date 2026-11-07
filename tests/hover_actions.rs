//! Pointer enter/exit actions from `.ame` `.on_hover` modifiers.

use ame_ui::{
    app::{App, Viewport},
    event::AmeEvent,
    lang::{Value, compile},
    testing::UiTestHarness,
    theme::Theme,
    view::View,
};

struct HoverApp {
    ui: ame_ui::lang::AmeRuntime,
}

impl App for HoverApp {
    fn window_config(&self) -> ame_ui::app::WindowConfig {
        self.ui.window.clone()
    }

    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        self.ui
            .embedded_view()
            .expect("hover app view should compile")
    }

    fn on_event(&mut self, event: &AmeEvent) {
        self.ui.on_event(event);
    }
}

const SOURCE: &str = r#"
app HoverCard {
  window { title: "Hover card" size: 400, 300 min_size: 320, 240 }
  bind control_offset: Int = -64;
  action reveal_controls { control_offset = 0; }
  action hide_controls { control_offset = -64; }
  view {
    Card {
      Text("Artwork")
        .frame(width: 220, height: 140)
        .on_hover(enter: reveal_controls, exit: hide_controls, exit_delay_ms: 420)
    }
  }
}
"#;

fn hover_bounds(harness: &UiTestHarness<HoverApp>) -> Option<(f64, f64, f64, f64)> {
    fn find(node: &ame_ui::view::ViewNode) -> Option<ame_ui::view::ViewId> {
        if matches!(node.kind, ame_ui::view::ViewKind::HoverAction { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find)
    }
    let id = find(&harness.tree().root)?;
    let bounds = harness.layout_metrics(id)?.bounds;
    Some((
        f64::from(bounds[0]),
        f64::from(bounds[1]),
        f64::from(bounds[2]),
        f64::from(bounds[3]),
    ))
}

#[test]
fn on_hover_fires_enter_then_delayed_exit() {
    let app = HoverApp {
        ui: compile("hover.ame", SOURCE).unwrap(),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 400,
            height: 300,
        },
    )
    .unwrap();
    let (x, y, width, height) = hover_bounds(&harness).unwrap();
    assert_eq!(
        harness.app().ui.state("control_offset"),
        Some(&Value::Int(-64))
    );

    // Entering the card fires the enter action.
    harness
        .move_pointer(x + width / 2.0, y + height / 2.0)
        .unwrap();
    assert_eq!(
        harness.app().ui.state("control_offset"),
        Some(&Value::Int(0)),
        "enter action should reveal the controls"
    );

    // Leaving starts the delayed exit; before it elapses nothing changes.
    harness.move_pointer(x - 40.0, y - 40.0).unwrap();
    assert_eq!(
        harness.app().ui.state("control_offset"),
        Some(&Value::Int(0))
    );

    // After the 420ms delay the exit action hides the controls again.
    harness
        .advance_time_by(std::time::Duration::from_millis(430))
        .unwrap();
    assert_eq!(
        harness.app().ui.state("control_offset"),
        Some(&Value::Int(-64)),
        "delayed exit should hide the controls"
    );
}

#[test]
fn reentering_before_the_exit_delay_cancels_the_queued_exit() {
    let app = HoverApp {
        ui: compile("hover-reenter.ame", SOURCE).unwrap(),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 400,
            height: 300,
        },
    )
    .unwrap();
    let (x, y, width, height) = hover_bounds(&harness).unwrap();
    harness
        .move_pointer(x + width / 2.0, y + height / 2.0)
        .unwrap();
    assert_eq!(
        harness.app().ui.state("control_offset"),
        Some(&Value::Int(0))
    );

    harness.move_pointer(x - 40.0, y - 40.0).unwrap();
    harness
        .advance_time_by(std::time::Duration::from_millis(200))
        .unwrap();
    // Re-enter before the 420ms delay elapses: the queued exit is cancelled.
    harness
        .move_pointer(x + width / 2.0, y + height / 2.0)
        .unwrap();
    harness
        .advance_time_by(std::time::Duration::from_millis(300))
        .unwrap();
    assert_eq!(
        harness.app().ui.state("control_offset"),
        Some(&Value::Int(0)),
        "re-entering must cancel the queued exit"
    );

    // A later real exit still fires.
    harness.move_pointer(x - 40.0, y - 40.0).unwrap();
    harness
        .advance_time_by(std::time::Duration::from_millis(430))
        .unwrap();
    assert_eq!(
        harness.app().ui.state("control_offset"),
        Some(&Value::Int(-64))
    );
}
