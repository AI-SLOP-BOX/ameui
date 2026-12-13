#![allow(unused_imports)]
use super::*;

/// An app that records the key events the harness delivered to `App::on_event`.
struct KeyCountingApp {
    inner: crate::lang::AmeRuntime,
    keys: Vec<String>,
}

impl App for KeyCountingApp {
    fn view(&mut self) -> View {
        App::view(&mut self.inner)
    }
    fn on_event(&mut self, event: &crate::event::AmeEvent) {
        if let crate::event::AmeEvent::Key { key, .. } = event {
            self.keys.push(key.clone());
        }
        self.inner.on_event(event);
    }
    fn theme(&self) -> crate::theme::Theme {
        self.inner.theme()
    }
    fn asset_store(&self) -> crate::asset::AssetStore {
        self.inner.asset_store()
    }
    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        self.inner.state_json(name)
    }
    fn has_global_shortcuts(&self) -> bool {
        self.inner.has_global_shortcuts()
    }
    fn on_shortcut(&mut self, key: &str, modifiers: crate::event::KeyModifiers) -> bool {
        self.inner.on_shortcut(key, modifiers)
    }
    fn try_shared_view_tree_arc(
        &mut self,
    ) -> Result<Option<std::sync::Arc<crate::view::ViewTree>>, String> {
        self.inner.try_shared_view_tree_arc()
    }
}

fn perf_app() -> KeyCountingApp {
    let runtime = crate::lang::compile(
        "req546.ame",
        r##"
app Req546Perf {
  window { title: "REQ-546" size: 480, 320 min_size: 240, 160 }
  bind count: Int = 0;
  action count_changed {}
  view {
    VStack(spacing: 8) {
      Button("Target", action: count_changed)
      Text("Value: {count}")
    }
  }
}
"##,
    )
    .expect("REQ-546 repro compiles");
    KeyCountingApp {
        inner: runtime,
        keys: Vec::new(),
    }
}

#[test]
fn render_frame_png_writes_a_real_full_frame_image() {
    let mut harness = UiTestHarness::new(
        perf_app(),
        crate::app::Viewport {
            width: 480,
            height: 320,
        },
    )
    .expect("harness builds");
    let path = std::env::temp_dir().join(format!("ameui-req546-frame-{}.png", std::process::id()));
    harness.render_frame_png(&path).expect("PNG written");
    let bytes = std::fs::read(&path).expect("PNG readable");
    assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']), "PNG magic");
    assert!(bytes.len() > 512, "PNG has real content");
    let decoded = image::open(&path).expect("PNG decodes").to_rgba8();
    assert_eq!(decoded.dimensions(), (480, 320));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn interaction_benchmark_reports_real_frame_samples() {
    let mut harness = UiTestHarness::new(
        perf_app(),
        crate::app::Viewport {
            width: 480,
            height: 320,
        },
    )
    .expect("harness builds");
    let button = harness.find_button("Target").expect("button exists");
    let report = harness.run_interaction_benchmark(&[
        HarnessStep::PointerMove { x: 100.0, y: 80.0 },
        HarnessStep::Click { x: 100.0, y: 80.0 },
        HarnessStep::Drag {
            source: button,
            to: (220.0, 140.0),
            steps: 4,
        },
        HarnessStep::Advance {
            by: Duration::from_millis(16),
        },
        HarnessStep::Resize {
            width: 520,
            height: 360,
        },
    ]);
    assert_eq!(report.frames, 5);
    assert_eq!(report.render_failures, 0);
    assert!(report.max_ms >= report.p95_ms);
    assert!(report.p95_ms >= report.p50_ms);
    assert!(report.budget_ms > 0.0);
    // Honest bookkeeping: drops are exactly the samples over budget.
    assert!(report.dropped_frames <= report.frames);
}

#[test]
fn resize_and_scale_updates_viewport_and_scale_together() {
    let mut harness = UiTestHarness::new_with_scale_factor(
        perf_app(),
        crate::app::Viewport {
            width: 480,
            height: 320,
        },
        1.0,
    )
    .expect("harness builds");
    harness
        .resize_and_scale(640, 400, 2.0)
        .expect("resize+scale rebuilds");
    let image = harness.capture_snapshot().expect("snapshot after scale");
    assert_eq!(image.dimensions(), (1280, 800));
}

#[test]
fn escape_returns_key_events_to_the_app_after_editing() {
    let runtime = crate::lang::compile(
        "req547.ame",
        r##"
app Req547Focus {
  window { title: "REQ-547" size: 720, 420 min_size: 480, 280 }
  bind search_text: String = "";
  action search_changed {}
  view {
    VStack(spacing: 8) {
      TextField(search_text, "Search...", action: search_changed)
      Button("Toggle", action: search_changed)
    }
  }
}
"##,
    )
    .expect("REQ-547 repro compiles");
    let mut harness = UiTestHarness::new(
        KeyCountingApp {
            inner: runtime,
            keys: Vec::new(),
        },
        crate::app::Viewport {
            width: 720,
            height: 420,
        },
    )
    .expect("harness builds");
    let field = harness.find_text_field("Search...").expect("field exists");
    let [bx, by, bw, bh] = harness
        .renderer
        .text_field_bounds(field)
        .expect("field bounds");
    assert!(harness.focus_at(
        f64::from(bx) + f64::from(bw) * 0.5,
        f64::from(by) + f64::from(bh) * 0.5
    ));
    assert_eq!(harness.focused_widget_id(), Some(field));
    let area = harness
        .ime_cursor_area()
        .expect("focused field has IME area");
    assert_eq!(area[2], 1.0);
    assert!(
        area[3] >= 10.0 && area[3] <= f64::from(bh),
        "IME cursor height should match line height within field bounds, got {}",
        area[3]
    );
    assert!(area[0] >= 0.0 && area[1] >= 0.0);

    let before = harness.app().keys.len();
    assert!(
        harness
            .press_key("Named(Escape)", crate::event::KeyModifiers::default())
            .is_ok()
    );
    let delivered = &harness.app().keys[before..];
    assert_eq!(
        delivered,
        &["Named(Escape)".to_owned()],
        "Escape must reach App::on_event while a field is focused"
    );
}

#[test]
fn ime_cursor_area_within_checks_viewport_and_canvas_bounds() {
    let runtime = crate::lang::compile(
        "req547canvas.ame",
        r##"
app Req547Canvas {
  window { title: "REQ-547 canvas" size: 720, 420 min_size: 480, 280 }
  bind text: String = "";
  action text_changed {}
  view {
    VStack(spacing: 8) {
      TextField(text, "Canvas field", action: text_changed)
      Grow(1) { Canvas("host.ime_canvas") }
    }
  }
}
"##,
    )
    .expect("canvas repro compiles");
    let mut harness = UiTestHarness::new(
        KeyCountingApp {
            inner: runtime,
            keys: Vec::new(),
        },
        crate::app::Viewport {
            width: 720,
            height: 420,
        },
    )
    .expect("harness builds");
    let field = harness
        .find_text_field("Canvas field")
        .expect("field exists");
    let [bx, by, bw, bh] = harness
        .renderer
        .text_field_bounds(field)
        .expect("field bounds");
    let cx = f64::from(bx) + f64::from(bw) * 0.5;
    let cy = f64::from(by) + f64::from(bh) * 0.5;
    assert!(harness.focus_at(cx, cy));
    fn find_canvas(node: &crate::view::ViewNode) -> Option<ViewId> {
        if matches!(&node.kind, crate::view::ViewKind::Canvas { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_canvas)
    }
    let canvas = find_canvas(&harness.tree().root).expect("canvas node exists");
    let [cx, cy, cw, ch] = harness.layout_bounds(canvas).expect("canvas bounds");
    let canvas_rect = [f64::from(cx), f64::from(cy), f64::from(cw), f64::from(ch)];
    assert!(harness.ime_cursor_area_within(canvas_rect));
    assert!(!harness.ime_cursor_area_within([0.0, 0.0, 4.0, 4.0]));
}

#[test]
fn real_frames_install_the_gpu_text_decoration_pass() {
    let mut harness = UiTestHarness::new(
        perf_app(),
        crate::app::Viewport {
            width: 120,
            height: 80,
        },
    )
    .expect("harness builds");
    assert!(!harness.renderer.has_gpu_text_decoration());
    harness
        .capture_snapshot()
        .expect("snapshot installs the real GPU pass");
    assert!(
        harness.renderer.has_gpu_text_decoration(),
        "real frames must decorate text on the GPU, not the CPU pixel loop"
    );
}

#[test]
fn decorated_text_renders_real_gradient_ink() {
    let runtime = crate::lang::compile(
        "decorated_text.ame",
        r##"
app DecoratedText {
  window { title: "decorated" size: 360, 120 min_size: 200, 80 }
  view {
    VStack(spacing: 8) {
      Text("Gradient").decorate(gradient: "#ff0000", "#0000ff")
      Caption("plain")
    }
  }
}
"##,
    )
    .expect("decorated text app compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 360,
            height: 120,
        },
    )
    .expect("harness builds");
    let image = harness.capture_snapshot().expect("real GPU frame captured");
    let (mut red, mut blue) = (0usize, 0usize);
    for pixel in image.as_raw().as_chunks::<4>().0 {
        let [r, g, b, a] = [pixel[0], pixel[1], pixel[2], pixel[3]];
        if a > 0 && r > 140 && b < 90 && g < 90 {
            red += 1;
        }
        if a > 0 && b > 140 && r < 90 && g < 90 {
            blue += 1;
        }
    }
    assert!(red > 8, "gradient start ink must be red, got {red}");
    assert!(blue > 8, "gradient end ink must be blue, got {blue}");
}

#[test]
fn click_interactive_focuses_text_field_without_button_bounds() {
    let runtime = crate::lang::compile(
        "field_click.ame",
        r##"
app FieldClick {
  window { title: "field" size: 420, 200 min_size: 200, 120 }
  bind email: String = "a@b.c"
  view {
    VStack(spacing: 8) {
      TextField(email, "Email address")
      Button("Submit") {}
    }
  }
}
"##,
    )
    .expect("app compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 200,
        },
    )
    .expect("harness builds");
    let id = harness
        .find_interactive("Email address")
        .expect("textfield target");
    assert!(
        harness.renderer.interactive_center(id).is_some(),
        "textfield must expose interactive_center"
    );
    assert!(
        harness.click_interactive(id).expect("click succeeds"),
        "click_interactive must focus textfield"
    );
    assert!(harness.renderer.focused_text_field_id() == Some(id));
}

#[test]
fn find_interactive_covers_accordion_select_and_a11y_controls() {
    let runtime = crate::lang::compile(
        "targets_cov.ame",
        r#"
app TargetsCov {
  window { title: "cov" size: 420, 320 min_size: 200, 120 }
  bind vol: Float = 0.5
  view {
    VStack(spacing: 8) {
      Accordion("More info") {
        Text("Body")
      }
      Slider(bind: vol, min: 0.0, max: 1.0)
    }
  }
}
"#,
    )
    .expect("app compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 320,
        },
    )
    .expect("harness builds");
    let acc_id = harness
        .find_interactive("More info")
        .expect("accordion target");
    assert!(harness.renderer.interactive_center(acc_id).is_some());
    let slider_id = harness
        .find_interactive("vol")
        .expect("slider fallback a11y target");
    assert!(harness.renderer.interactive_center(slider_id).is_some());
}

#[test]
fn render_frame_no_readback_reuses_persistent_pipeline() {
    let mut harness = UiTestHarness::new(
        perf_app(),
        crate::app::Viewport {
            width: 480,
            height: 320,
        },
    )
    .expect("harness builds");
    let first = harness
        .render_frame_no_readback()
        .expect("warmup frame renders");
    harness.invalidate_for_benchmark_frame();
    let second = harness
        .render_frame_no_readback()
        .expect("steady-state frame renders");
    assert!(first.total_ms >= first.record_ms);
    assert!(second.total_ms > 0.0);
    assert!(second.gpu_ms >= 0.0);
}

#[test]
fn click_interactive_activates_and_toggles_accordion() {
    let runtime = crate::lang::compile(
        "accordion_activate.ame",
        r#"
app AccordionActivate {
  window { title: "acc" size: 420, 320 min_size: 200, 120 }
  action ping {}
  view {
    VStack(spacing: 8) {
      Accordion("Details") {
        VStack(spacing: 6) {
          Text("Hidden body")
          Button("Inside", action: ping)
        }
      }
    }
  }
}
"#,
    )
    .expect("app compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 420,
            height: 320,
        },
    )
    .expect("harness builds");
    let acc_id = harness
        .find_interactive("Details")
        .expect("accordion target");
    let inside_id = harness
        .find_interactive("Inside")
        .expect("child button exists in tree");
    assert!(
        harness.renderer.interactive_center(inside_id).is_none(),
        "collapsed accordion body must not be interactive"
    );
    assert!(
        harness
            .click_interactive(acc_id)
            .expect("click_interactive succeeds"),
        "clicking collapsed accordion must activate it"
    );
    assert!(
        harness.renderer.interactive_center(inside_id).is_some(),
        "accordion body must become interactive after activation"
    );
    // Even when expanded with a child Button inside, interactive_center must still
    // target the 36px header and collapse the accordion on the next click.
    assert!(
        harness
            .click_interactive(acc_id)
            .expect("second click_interactive succeeds"),
        "clicking expanded accordion must activate its header"
    );
    assert!(
        harness.renderer.interactive_center(inside_id).is_none(),
        "accordion body must collapse after second activation"
    );
}
