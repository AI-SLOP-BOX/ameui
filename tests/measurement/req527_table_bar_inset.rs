use super::*;

/// REQ-527: the selected-row accent bar is painted in the first 3 px of the
/// row. The first column's text must start to the right of it (with a gap), so
/// a selected row's "Kagari" label is shifted right compared to an unselected
/// row. Comparing the two captures pins the inset without hard-coding layout.
fn source(selected: bool) -> String {
    let flag = selected.to_string();
    format!(
        r#"
app TableSelectedBarProbe {{
  window {{ title: "T" size: 480, 260 min_size: 400, 200 }}
  theme dark;
  record Row {{ id: Int; name: String; selected: Bool; }}
  bind rows: List<Row> = [{{ id: 1, name: "Kagari", selected: {flag} }}];
  action select_row;
  view {{
    Table(rows, key: id, height: 200, row_height: 40, selected: selected, select_action: select_row) {{
      Column(name, "Name")
    }}
  }}
}}
"#
    )
}

fn first_cell_x(selected: bool) -> f32 {
    let runtime = compile(
        &format!("req527_{selected}.ame"),
        &source(selected),
    )
    .expect("source compiles");
    let mut harness = UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 480,
            height: 260,
        },
    )
    .expect("harness builds");
    harness
        .painted_nodes()
        .expect("paint succeeds")
        .into_iter()
        .find(|node| node.label == "Kagari")
        .map(|node| node.bounds[0])
        .expect("first cell text is painted")
}

#[test]
fn req527_selected_row_text_is_inset_past_the_accent_bar() {
    let plain_x = first_cell_x(false);
    let selected_x = first_cell_x(true);

    assert!(
        selected_x - plain_x >= 4.0,
        "selected row text (x={selected_x}) must clear the 3 px accent bar at \
         x={plain_x} with a gap (got inset {})",
        selected_x - plain_x
    );
}
