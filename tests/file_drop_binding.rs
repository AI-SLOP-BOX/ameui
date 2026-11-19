//! OS file drop onto an `.ame` `DropTarget(bind: ...)` writes the path into
//! the declared binding without a Rust host action (REQ-397).

use ame_ui::{
    app::{App, Viewport},
    event::AmeEvent,
    lang::{Value, compile},
    testing::UiTestHarness,
    theme::Theme,
    view::{View, ViewKind, ViewNode},
};

const SOURCE: &str = r#"
app FileDropBinding {
  window { title: "File drop binding" size: 420, 320 min_size: 320, 240 }
  theme dark;
  bind dropped: String = "Drop a file here";
  view {
    VStack(spacing: 12) {
      DropTarget(bind: dropped, accepts: [file]) {
        Text("Drop a file here").frame(width: 320, height: 120)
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
            .expect("drop binding app view should compile")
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
fn os_file_drop_over_drop_target_binds_the_dropped_path() {
    let app = DropApp {
        ui: compile("file_drop_binding.ame", SOURCE).expect("drop binding app compiles"),
    };
    let mut harness = UiTestHarness::new(
        app,
        Viewport {
            width: 420,
            height: 320,
        },
    )
    .expect("harness builds");

    let target =
        find_label(&harness.tree().root, "Drop a file here").expect("drop target text exists");
    let bounds = harness
        .layout_metrics(target)
        .expect("drop target reports bounds")
        .bounds;
    let x = f64::from(bounds[0] + bounds[2] * 0.5);
    let y = f64::from(bounds[1] + bounds[3] * 0.5);

    assert!(
        harness
            .drop_file("/tmp/imported.png", x, y)
            .expect("drop is dispatched"),
        "the drop target must claim an OS file drop"
    );

    assert_eq!(
        harness.app().ui.state("dropped"),
        Some(&Value::String("/tmp/imported.png".to_owned())),
        "the dropped path must land in the declared binding without host code"
    );
}
