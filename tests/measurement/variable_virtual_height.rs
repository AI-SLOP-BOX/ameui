use super::*;

#[test]
fn variable_height_virtual_list_layout_extent_and_paint_follow_measured_rows() {
    let source = r#"
app VariableGeometry {
  window { title: "Variable Geometry" size: 480, 400 min_size: 320, 240 }
  record Item { id: Int; name: String; tall: Bool; }
  bind items: List<Item> = [
    { id: 0, name: "alpha", tall: false },
    { id: 1, name: "bravo", tall: false },
    { id: 2, name: "charlie with a long detail", tall: true },
    { id: 3, name: "delta", tall: false },
    { id: 4, name: "echo", tall: false },
    { id: 5, name: "foxtrot long detail", tall: true },
    { id: 6, name: "golf", tall: false },
    { id: 7, name: "hotel", tall: false },
    { id: 8, name: "india long detail", tall: true },
    { id: 9, name: "juliet", tall: false },
    { id: 10, name: "kilo", tall: false },
    { id: 11, name: "lima", tall: false },
  ];
  view {
    VirtualList(items, item, key: id, height: 200, row_height: 40, overscan: 0,
      variable_height: true) {
      VStack(spacing: 4) {
        Text("{item.name}")
        If(item.tall) { Text("extra detail line for this row") }
      }
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("variable_geometry.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 400,
        },
    )
    .unwrap();

    fn row_boxes(
        harness: &UiTestHarness<Preview>,
        node: &ViewNode,
        boxes: &mut std::collections::HashMap<i64, [f32; 4]>,
    ) {
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            for child in &node.children {
                if let ame_ui::view::NodePathSegment::Key(ame_ui::view::StableKey::Integer(value)) =
                    child.identity.segments.last().expect("keyed child")
                {
                    if let Some(metrics) = harness.layout_metrics(child.id) {
                        boxes.insert(*value, metrics.bounds);
                    }
                }
            }
            return;
        }
        for child in &node.children {
            row_boxes(harness, child, boxes);
        }
    }

    let mut boxes = std::collections::HashMap::new();
    row_boxes(&harness, &harness.tree().root, &mut boxes);
    let tall = boxes.get(&2).copied().expect("tall row mounted");
    let short = boxes.get(&0).copied().expect("short row mounted");
    assert!(
        tall[3] > short[3] + 12.0,
        "tall row must measure taller: {tall:?} vs {short:?}"
    );

    // Mounted rows tile contiguously from the top of the viewport using their
    // measured heights rather than the fixed row_height estimate.
    let mut rows: Vec<(i64, [f32; 4])> = boxes.iter().map(|(id, bounds)| (*id, *bounds)).collect();
    rows.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    for pair in rows.windows(2) {
        let bottom = pair[0].1[1] + pair[0].1[3];
        assert!(
            (pair[1].1[1] - bottom).abs() < 0.5,
            "row {} bottom {bottom} must meet row {} top {}",
            pair[0].0,
            pair[1].0,
            pair[1].1[1]
        );
    }

    let list_id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::VirtualList { .. })
    })
    .expect("virtual list should exist");
    let list_bounds = harness.layout_metrics(list_id).unwrap().bounds;
    let first_row = boxes.get(&0).unwrap();
    assert!(
        (first_row[1] - list_bounds[1]).abs() < 0.5,
        "first row top {} must align with viewport top {}",
        first_row[1],
        list_bounds[1]
    );

    // The painted scroll extent must use measured rows and the estimate for
    // rows that have never been mounted.
    fn find_identity(node: &ViewNode, id: ame_ui::view::ViewId) -> Option<ame_ui::view::NodePath> {
        if node.id == id {
            return Some(node.identity.clone());
        }
        node.children
            .iter()
            .find_map(|child| find_identity(child, id))
    }
    let identity = find_identity(&harness.tree().root, list_id).expect("list identity");
    let snapshot = harness
        .scroll_containers()
        .into_iter()
        .find(|entry| entry.identity == identity)
        .expect("virtual list scroll bounds");
    let mut content_height = 0.0_f32;
    for index in 0..12_i64 {
        content_height += boxes.get(&index).map_or(40.0, |bounds| bounds[3]);
    }
    let expected_max_offset = (content_height - list_bounds[3]).max(0.0);
    assert!(
        (snapshot.max_offset - expected_max_offset).abs() < 0.5,
        "extent {} must match measured rows {expected_max_offset}",
        snapshot.max_offset
    );

    // Reaching the bottom must expose the last row inside the viewport.
    let (sx, sy) = (
        f64::from(list_bounds[0] + list_bounds[2] / 2.0),
        f64::from(list_bounds[1] + list_bounds[3] / 2.0),
    );
    harness.move_pointer(sx, sy).unwrap();
    for _ in 0..40 {
        harness.scroll_at(sx, sy, 0.0, -120.0, true).unwrap();
    }
    let snapshot = harness
        .scroll_containers()
        .into_iter()
        .find(|entry| entry.identity == identity)
        .expect("virtual list scroll bounds after scroll");
    assert!(
        snapshot.at_end(),
        "scroll must reach the measured end: {snapshot:?}"
    );
    boxes.clear();
    row_boxes(&harness, &harness.tree().root, &mut boxes);
    let last = boxes
        .get(&11)
        .copied()
        .expect("last row mounted at the bottom");
    let painted_top = last[1] - snapshot.offset;
    let painted_bottom = painted_top + last[3];
    assert!(
        painted_top >= list_bounds[1] - 1.0
            && painted_bottom <= list_bounds[1] + list_bounds[3] + 1.0,
        "painted last row [{painted_top}, {painted_bottom}] must sit inside viewport {list_bounds:?}"
    );
}
