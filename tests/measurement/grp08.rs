use super::*;

/// PIN (REQ-468): the pure semantic-tree exporter must describe an `.ame`
/// button with its role, accessible label, enabled state, and physical bounds.
/// The test builds a real compiled tree so a stub that only echoes hardcoded
/// values cannot satisfy it.
#[test]
fn req468_export_button_role_label_enabled_and_physical_bounds() {
    use ame_ui::semantic_export::semantic_tree;

    let source = r#"
app SemanticExportProbe {
  window { title: "SemanticExportProbe" size: 480, 360 min_size: 320, 240 }
  action export;
  view {
    Button("Export", action: export).frame(width: 140, height: 44)
  }
}
"#;
    let runtime = compile("semantic_export_probe.ame", source).expect("compiles");
    let harness = UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 480,
            height: 360,
        },
    )
    .expect("harness builds");

    // 2x scale factor: the declared 140x44 logical frame becomes 280x88
    // physical pixels in the exported JSON.
    let exported = semantic_tree(&harness.tree(), 2.0);
    let nodes = exported
        .as_array()
        .unwrap_or_else(|| panic!("semantic tree must be a JSON array, got {exported}"));

    let button = nodes
        .iter()
        .find(|node| {
            node.get("role").and_then(|value| value.as_str()) == Some("button")
                && node
                    .get("label")
                    .and_then(|value| value.as_str())
                    .is_some_and(|label| label.contains("Export"))
        })
        .unwrap_or_else(|| panic!("no Export button in semantic tree: {exported}"));

    assert_eq!(
        button.get("enabled").and_then(|value| value.as_bool()),
        Some(true),
        "an enabled .ame button must export enabled=true"
    );

    let bounds = button
        .get("bounds")
        .and_then(|value| value.as_array())
        .unwrap_or_else(|| panic!("button must export bounds: {button}"));
    assert_eq!(bounds.len(), 4, "bounds must be [x, y, w, h]");
    let values = bounds
        .iter()
        .map(|value| value.as_f64().expect("numeric bound"))
        .collect::<Vec<_>>();
    assert!(
        values[2] > 0.0 && values[3] > 0.0,
        "bounds must be non-zero: {values:?}"
    );
    assert_eq!(values[2], 280.0, "140 logical px at 2x must be 280");
    assert_eq!(values[3], 88.0, "44 logical px at 2x must be 88");
}
