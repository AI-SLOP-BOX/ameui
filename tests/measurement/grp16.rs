use super::*;

use ame_ui::lang::AmeRuntime;

/// A pair of settings rows with deliberately mismatched declared label widths.
/// Without an `AlignGroup` the controls columns start at different X; with one
/// they must share a single X (REQ-450).
fn rows_source(group: bool) -> String {
    let container = if group {
        "AlignGroup(\"settings_labels\")"
    } else {
        "VStack(spacing: 8)"
    };
    format!(
        r#"
app AlignGroupProbe {{
  window {{ title: "AlignGroupProbe" size: 480, 300 min_size: 320, 200 }}
  bind language: String = "English"
  bind folder: String = "/tmp/exports"
  action edit_language {{}}
  action edit_folder {{}}
  view {{
    {container} {{
      SettingsRow("Language", label_width: 100) {{
        TextField(language, "Pick language", action: edit_language)
      }}
      SettingsRow("Default Project Folder", label_width: 260) {{
        TextField(folder, "Pick folder", action: edit_folder)
      }}
    }}
  }}
}}
"#
    )
}

fn build(group: bool) -> UiTestHarness<AmeRuntime> {
    let source = rows_source(group);
    let runtime = compile("req450_align_group.ame", &source).expect("source compiles");
    UiTestHarness::new(
        runtime,
        Viewport {
            width: 480,
            height: 300,
        },
    )
    .expect("harness builds")
}

fn contains_text(node: &ViewNode, label: &str) -> bool {
    if matches!(&node.kind, ViewKind::Text(text) if text == label) {
        return true;
    }
    node.children
        .iter()
        .any(|child| contains_text(child, label))
}

/// Locate a lowered settings row by its label Text leaf and return the logical
/// X of its value-side node (`children[1]`, the `.grow(1)` controls HStack).
fn value_side_x(harness: &UiTestHarness<AmeRuntime>, label: &str) -> f32 {
    fn find_row<'a>(node: &'a ViewNode, label: &str) -> Option<&'a ViewNode> {
        if node.children.len() >= 2
            && matches!(&node.children[0].kind, ViewKind::Frame { .. })
            && contains_text(&node.children[0], label)
        {
            return Some(node);
        }
        node.children
            .iter()
            .find_map(|child| find_row(child, label))
    }
    let row = find_row(&harness.tree().root, label).unwrap_or_else(|| {
        panic!("settings row `{label}` should lower to a HStack with a Frame label")
    });
    assert!(
        matches!(&row.children[1].kind, ViewKind::Grow { .. }),
        "value side should be the grown controls HStack"
    );
    harness
        .layout_metrics(row.children[1].id)
        .unwrap_or_else(|| panic!("value-side node for `{label}` should have layout metrics"))
        .bounds[0]
}

/// PIN (REQ-450): `AlignGroup` auto-aligns the value side of heterogeneous
/// settings rows (short "Language" vs long "Default Project Folder") to one X,
/// without hand-writing a shared `label_width`. The baseline without the group
/// is kept in the same pin so the assertion is discriminating: it must fail
/// (the X values diverge) the moment the group stops sharing its width.
#[test]
fn req450_align_group_pins_value_side_x_across_rows() {
    let baseline = build(false);
    let base_language = value_side_x(&baseline, "Language");
    let base_folder = value_side_x(&baseline, "Default Project Folder");
    assert!(
        (base_language - base_folder).abs() > 1.0,
        "baseline fixture needs divergent value-side X: {base_language} vs {base_folder}"
    );

    let aligned = build(true);
    let language_x = value_side_x(&aligned, "Language");
    let folder_x = value_side_x(&aligned, "Default Project Folder");
    assert!(
        (language_x - folder_x).abs() < 1e-3,
        "AlignGroup must pin both value-side starts to the same X: \
         Language={language_x}, Default Project Folder={folder_x}"
    );

    // The shared column must actually live to the right of the short row's
    // own label width (100), proving the longest label drove the track.
    assert!(
        language_x > base_language + 1.0,
        "AlignGroup should widen the short row's label track to the longest label: \
         aligned={language_x}, baseline={base_language}"
    );
}
