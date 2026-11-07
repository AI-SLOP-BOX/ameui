//! Drag-and-drop acceptance filtering from `.ame` `DropTarget(accepts: [...])`.

use ame_ui::{
    app::{App, Viewport},
    event::AmeEvent,
    lang::{Value, compile},
    testing::UiTestHarness,
    theme::Theme,
    view::{View, ViewKind, ViewNode},
};

const SOURCE: &str = r#"
app DropZones {
  window { title: "Drop zones" size: 420, 360 min_size: 320, 240 }
  bind last_panel: String = "";
  bind last_text: String = "";
  action started { }
  action import_panel;
  action import_text;
  view {
    VStack(spacing: 12) {
      DragSource("ame.dock.panel.left", action: started) {
        Text("Panel chip").frame(width: 120, height: 32)
      }
      DropTarget(action: import_panel, accepts: [dock_panel], preview: outline) {
        Text("Panel dock").frame(width: 200, height: 60)
      }
      DropTarget(action: import_text, accepts: [text], preview: highlight) {
        Text("Text only").frame(width: 200, height: 60)
      }
    }
  }
}
"#;

struct DropApp {
    ui: ame_ui::lang::AmeRuntime,
}

impl App for DropApp {
    fn window_config(&self) -> ame_ui::app::WindowConfig {
        self.ui.window.clone()
    }

    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        self.ui
            .embedded_view()
            .expect("drop app view should compile")
    }

    fn on_event(&mut self, event: &AmeEvent) {
        self.ui.on_event(event);
    }
}

fn find_label(node: &ViewNode, label: &str) -> Option<ame_ui::view::ViewId> {
    if matches!(&node.kind, ViewKind::Text(text) if text.contains(label)) {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_label(child, label))
}

#[test]
fn drop_targets_filter_incompatible_internal_payloads() {
    let app = DropApp {
        ui: compile("drops.ame", SOURCE).unwrap(),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 420,
            height: 360,
        },
    )
    .unwrap();

    let chip = harness
        .layout_metrics(find_label(&harness.tree().root, "Panel chip").expect("drag source exists"))
        .unwrap()
        .bounds;
    let center = |bounds: [f32; 4]| {
        (
            f64::from(bounds[0] + bounds[2] * 0.5),
            f64::from(bounds[1] + bounds[3] * 0.5),
        )
    };
    let panel_target = find_label(&harness.tree().root, "Panel dock").unwrap();
    let text_target = find_label(&harness.tree().root, "Text only").unwrap();
    let panel_center = center(harness.layout_metrics(panel_target).unwrap().bounds);
    let text_center = center(harness.layout_metrics(text_target).unwrap().bounds);

    // The dock-payload drag is accepted by the `dock_panel` target...
    let source = find_label(&harness.tree().root, "Panel chip").unwrap();
    assert!(
        harness
            .drag_and_drop(source, panel_center.0, panel_center.1)
            .unwrap(),
        "dock_panel target must accept a dock payload"
    );
    // The drop action reaches the host as a typed Drop event; the .ame
    // runtime queues it for the host action handler.
    let pending = harness.app_mut().ui.take_pending_event();
    assert!(
        pending.is_some(),
        "the accepted drop must queue a host action"
    );

    // ...but rejected by the `text`-only target.
    let source = find_label(&harness.tree().root, "Panel chip").unwrap();
    assert!(
        !harness
            .drag_and_drop(source, text_center.0, text_center.1)
            .unwrap(),
        "text-only target must reject a dock payload"
    );
    assert_eq!(
        harness.app().ui.state("last_text"),
        Some(&Value::String("".into())),
        "the text target must not receive the dock payload"
    );
    let _ = chip;
}
