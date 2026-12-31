use super::*;

#[test]
fn viewport_insets_resize_and_offset_root_layout_content() {
    let runtime = crate::lang::compile(
        "inset_layout_probe.ame",
        r#"
app InsetLayoutProbe {
  window { title: "Inset" size: 320, 400 }
  view {
    VStack(spacing: 0) { Text("Body") }
  }
}
"#,
    )
    .expect("compile");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 320,
            height: 400,
        },
    )
    .expect("harness builds");
    harness.capture_snapshot().expect("base snapshot");
    let base_origin = harness
        .renderer
        .layout_origin()
        .expect("base layout origin");
    harness
        .renderer
        .set_viewport_insets(crate::view::EdgeInsets {
            top: 50,
            right: 0,
            bottom: 0,
            left: 30,
        });
    harness.snapshot_cache = None;
    harness.render_frame_no_readback().expect("inset frame");
    let inset_origin = harness
        .renderer
        .layout_origin()
        .expect("inset layout origin");
    assert!(
        inset_origin[0] > base_origin[0],
        "left inset must offset the layout origin: base={base_origin:?} inset={inset_origin:?}"
    );
    assert!(
        inset_origin[1] > base_origin[1],
        "top inset must offset the layout origin: base={base_origin:?} inset={inset_origin:?}"
    );
}
