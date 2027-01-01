use super::*;

#[test]
fn rtl_root_reverses_hstack_visual_order() {
    let source = r#"
app RtlProbe {
  window { title: "RTL" size: 360, 120 min_size: 240, 80 }
  action first;
  action second;
  view {
HStack(spacing: 8) {
  Button("First", action: first)
  Button("Second", action: second)
}
  }
}
"#;
    let runtime = crate::lang::compile("rtl_probe.ame", source).expect("compiles");
    let tree = runtime.view_tree().expect("view tree");
    let context = crate::state::StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::default();
    renderer.set_text_direction(crate::rtl_layout::TextDirection::Rtl);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &crate::theme::Theme::light(),
            1.0,
        )
        .expect("draws");
    assert!(renderer.button_bounds.len() >= 2);
    assert!(
        renderer.button_bounds[0].x > renderer.button_bounds[1].x,
        "RTL layout must place the first button on the right"
    );
}
