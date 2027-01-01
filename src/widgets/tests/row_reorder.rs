//! REQ-503: dragging a table row reports (from, to) and exposes an insertion
//! indicator while the gesture is active.

use super::*;

const SOURCE: &str = r#"
app RowReorderProbe {
  window { title: "R" size: 480, 300 min_size: 400, 200 }
  theme dark;
  record Row { id: Int; name: String; selected: Bool; }
  bind rows: List<Row> = [
    { id: 1, name: "One", selected: false },
    { id: 2, name: "Two", selected: false },
    { id: 3, name: "Three", selected: false }
  ];
  action select_row;
  view {
    Table(rows, key: id, height: 200, row_height: 40, selected: selected, select_action: select_row) {
      Column(name, "Name")
    }
  }
}
"#;

fn renderer_with_rows() -> WidgetRenderer {
    let runtime = crate::lang::compile("rows.ame", SOURCE).expect("compiles");
    let tree = runtime.view_tree().expect("view tree builds");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut vello::Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 300,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("table paints");
    assert_eq!(renderer.selection_bounds.len(), 3, "three painted rows");
    renderer
}

#[test]
fn row_drag_reports_from_and_to_indices() {
    let mut renderer = renderer_with_rows();
    let first_y = renderer.selection_bounds[0].y + 1.0;
    let row_x = renderer.selection_bounds[0].x + 10.0;
    assert!(renderer.begin_row_reorder(row_x, first_y));

    let last = renderer.selection_bounds.last().expect("row exists");
    let drop_y = last.y + last.height - 2.0;
    assert_eq!(renderer.update_row_reorder(row_x, drop_y), Some(3));
    assert_eq!(renderer.end_row_reorder(), Some((0, 3)));

    assert!(renderer.row_reorder_indicator().is_none());
    assert_eq!(
        crate::table_reorder::moved_order(0, 3, 3),
        Some(vec![1, 2, 0])
    );
}

#[test]
fn drop_indicator_follows_the_drag() {
    let mut renderer = renderer_with_rows();
    let first_y = renderer.selection_bounds[0].y + 1.0;
    let row_x = renderer.selection_bounds[0].x + 10.0;
    renderer.begin_row_reorder(row_x, first_y);
    renderer.update_row_reorder(row_x, renderer.selection_bounds[1].y + 2.0);

    let indicator = renderer
        .row_reorder_indicator()
        .expect("indicator while dragging");
    let expected_y = renderer.selection_bounds[0].y + renderer.selection_bounds[0].height;
    assert!(
        (indicator.1 - expected_y).abs() < 0.001,
        "indicator must sit at the insertion boundary: {indicator:?}"
    );
}

#[test]
fn indicator_spans_only_the_active_selection_group() {
    let mut renderer = WidgetRenderer::new();
    let row = |slot: u32, group: &str, key: &str, x: f32| SelectionBounds {
        id: ViewId(slot as u64),
        identity: crate::view::NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(slot)],
        },
        group: group.to_owned(),
        key: key.to_owned(),
        x,
        y: 0.0,
        width: 100.0,
        height: 20.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    };
    renderer.selection_bounds.push(row(1, "left", "a", 10.0));
    renderer.selection_bounds.push(row(2, "left", "b", 10.0));
    renderer.selection_bounds.push(row(3, "right", "c", 300.0));

    assert!(renderer.begin_row_reorder(20.0, 5.0));
    let (left, _, right) = renderer
        .row_reorder_indicator()
        .expect("indicator while dragging");
    assert_eq!((left, right), (10.0, 110.0));
}

#[test]
fn row_reorder_requires_the_pointer_to_start_inside_a_row() {
    let mut renderer = WidgetRenderer::new();
    let row = |slot: u32, group: &str, key: &str, x: f32| SelectionBounds {
        id: ViewId(slot as u64),
        identity: crate::view::NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(slot)],
        },
        group: group.to_owned(),
        key: key.to_owned(),
        x,
        y: 0.0,
        width: 100.0,
        height: 20.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    };
    renderer.selection_bounds.push(row(1, "left", "a", 10.0));
    renderer.selection_bounds.push(row(2, "right", "b", 300.0));

    // Clicking the gap between the two row groups must not start a drag.
    assert!(!renderer.begin_row_reorder(200.0, 5.0));
    assert!(renderer.row_reorder_indicator().is_none());
    // Starting on the right group must bind the drag to that group.
    assert!(renderer.begin_row_reorder(320.0, 5.0));
    let (left, _, right) = renderer
        .row_reorder_indicator()
        .expect("indicator while dragging");
    assert_eq!((left, right), (300.0, 400.0));
}

#[test]
fn row_reorder_rejects_non_finite_x() {
    let mut renderer = WidgetRenderer::new();
    renderer.selection_bounds.push(SelectionBounds {
        id: ViewId(1),
        identity: crate::view::NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(1)],
        },
        group: "left".to_owned(),
        key: "a".to_owned(),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 20.0,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    assert!(!renderer.begin_row_reorder(f32::NAN, 5.0));
}

#[test]
fn row_reorder_uses_paint_transform_for_hit_testing_and_indicator() {
    use vello::kurbo::{Affine, Point};

    let mut renderer = WidgetRenderer::new();
    // Two 100x20 rows painted inside a parent scaled 2x and shifted by (10, 5).
    let transform = Affine::translate((10.0, 5.0)) * Affine::scale(2.0);
    for (slot, y) in [(1_u32, 0.0_f32), (2, 20.0)] {
        renderer.selection_bounds.push(SelectionBounds {
            id: ViewId(slot as u64),
            identity: crate::view::NodePath {
                segments: vec![crate::view::NodePathSegment::Slot(slot)],
            },
            group: "rows".to_owned(),
            key: slot.to_string(),
            x: 0.0,
            y,
            width: 100.0,
            height: 20.0,
            clips: Vec::new(),
            paint_transform: transform,
        });
    }
    let press = transform * Point::new(60.0, 5.0);
    assert!(
        renderer.begin_row_reorder(press.x as f32, press.y as f32),
        "a row inside a scaled parent must start the drag"
    );
    let drop = transform * Point::new(60.0, 39.0);
    assert_eq!(
        renderer.update_row_reorder(drop.x as f32, drop.y as f32),
        Some(2)
    );
    let (left, y, right) = renderer
        .row_reorder_indicator()
        .expect("indicator while dragging");
    assert_eq!((left, y, right), (10.0, 85.0, 210.0));
}
