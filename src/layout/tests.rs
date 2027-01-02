use super::*;

#[test]
fn multi_grow_row_preserves_proportional_weights_in_definite_width() {
    let mut tree = LayoutTree::new();
    let grow2_child = tree
        .upsert(
            None,
            FlexStyle {
                size: LayoutSize {
                    width: length(10.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            &[],
        )
        .unwrap();
    let grow1_child = tree
        .upsert(
            None,
            FlexStyle {
                size: LayoutSize {
                    width: length(100.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            &[],
        )
        .unwrap();
    let grow2 = tree
        .upsert(
            None,
            FlexStyle {
                flex_grow: 2.0,
                flex_basis: length(0.0),
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::auto(),
                },
                flex_direction: taffy::FlexDirection::Row,
                ..Default::default()
            },
            &[grow2_child],
        )
        .unwrap();
    let grow1 = tree
        .upsert(
            None,
            FlexStyle {
                flex_grow: 1.0,
                flex_basis: length(0.0),
                min_size: LayoutSize {
                    width: length(0.0),
                    height: taffy::style::LengthPercentageAuto::auto(),
                },
                flex_direction: taffy::FlexDirection::Row,
                ..Default::default()
            },
            &[grow1_child],
        )
        .unwrap();
    let row = tree
        .upsert(
            None,
            FlexStyle {
                flex_direction: taffy::FlexDirection::Row,
                size: LayoutSize {
                    width: length(300.0),
                    height: length(20.0),
                },
                ..Default::default()
            },
            &[grow2, grow1],
        )
        .unwrap();
    tree.compute(row, 300.0, 20.0).unwrap();
    let w2 = tree.layout(grow2).unwrap().size.width;
    let w1 = tree.layout(grow1).unwrap().size.width;
    assert!((w2 - 200.0).abs() < 0.5, "expected 200.0, got {w2}");
    assert!((w1 - 100.0).abs() < 0.5, "expected 100.0, got {w1}");
}

#[test]
fn grid_min_track_width_survives_without_max_item_width() {
    let mut tree = LayoutTree::new();
    let child = tree
        .new_leaf(FlexStyle {
            size: LayoutSize {
                width: taffy::style::Dimension::auto(),
                height: length(20.0),
            },
            ..FlexStyle::default()
        })
        .unwrap();
    let grid = tree
        .new_with_children(
            FlexStyle {
                display: taffy::Display::Grid,
                size: LayoutSize {
                    width: length(100.0),
                    height: length(100.0),
                },
                ..FlexStyle::default()
            },
            &[child],
        )
        .unwrap();
    assert!(tree.set_grid_columns(grid, 1, 120.0, None).unwrap());
    tree.compute(grid, 100.0, 100.0).unwrap();
    let width = tree.layout(child).unwrap().size.width;
    assert!(
        (width - 120.0).abs() < 0.5,
        "min_item_width is a hard floor, got {width}"
    );
}

#[test]
fn absolute_rect_clears_stale_max_size_constraints() {
    let mut tree = LayoutTree::new();
    let child = tree
        .new_leaf(FlexStyle {
            max_size: LayoutSize {
                width: taffy::style::LengthPercentageAuto::length(40.0),
                height: taffy::style::LengthPercentageAuto::length(40.0),
            },
            ..FlexStyle::default()
        })
        .unwrap();
    let root = tree
        .new_with_children(
            FlexStyle {
                size: LayoutSize {
                    width: length(300.0),
                    height: length(300.0),
                },
                ..FlexStyle::default()
            },
            &[child],
        )
        .unwrap();
    tree.set_absolute_rect(child, 10.0, 20.0, 150.0, 90.0)
        .unwrap();
    tree.compute(root, 300.0, 300.0).unwrap();
    let bounds = tree.layout(child).unwrap();
    assert_eq!(bounds.location.x, 10.0);
    assert_eq!(bounds.location.y, 20.0);
    assert_eq!(bounds.size.width, 150.0);
    assert_eq!(bounds.size.height, 90.0);
}

#[test]
fn fixed_size_helpers_sanitize_and_clear_flex_shrink() {
    let mut tree = LayoutTree::new();
    let node = tree
        .new_leaf(FlexStyle {
            size: LayoutSize {
                width: length(80.0),
                height: length(50.0),
            },
            min_size: LayoutSize {
                width: length(80.0),
                height: length(50.0),
            },
            max_size: LayoutSize {
                width: taffy::style::LengthPercentageAuto::length(80.0),
                height: taffy::style::LengthPercentageAuto::length(50.0),
            },
            flex_shrink: 1.0,
            ..FlexStyle::default()
        })
        .unwrap();
    assert!(tree.set_fixed_width(node, f32::NAN).unwrap());
    let style = tree.style_of(node).unwrap();
    assert_eq!(style.size.width, length(0.0));
    assert_eq!(style.min_size.width, length(0.0));
    assert_eq!(style.max_size.width, length(0.0));
    assert_eq!(style.flex_shrink, 0.0);
    assert_eq!(tree.style_of(node).unwrap().size.height, length(50.0));
    let height_only = tree
        .new_leaf(FlexStyle {
            size: LayoutSize {
                width: length(80.0),
                height: length(50.0),
            },
            min_size: LayoutSize {
                width: length(80.0),
                height: length(50.0),
            },
            max_size: LayoutSize {
                width: taffy::style::LengthPercentageAuto::length(80.0),
                height: taffy::style::LengthPercentageAuto::length(50.0),
            },
            flex_shrink: 1.0,
            ..FlexStyle::default()
        })
        .unwrap();
    assert!(tree.set_fixed_height(height_only, 50.0).unwrap());
    assert_eq!(tree.style_of(height_only).unwrap().flex_shrink, 0.0);
    assert!(tree.set_fixed_height(height_only, f32::INFINITY).unwrap());
    assert_eq!(tree.style_of(height_only).unwrap().size.height, length(0.0));
    assert!(!tree.set_fixed_width(node, 0.0).unwrap());
    assert!(!tree.set_fixed_height(node, 50.0).unwrap());
}
