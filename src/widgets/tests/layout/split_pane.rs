use super::*;

#[test]
fn split_pane_drag_and_keyboard_respect_child_pixel_minimums() {
    let tree = View::Text("split pane identity".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let identity = tree.root.identity.clone();
    let mut renderer = WidgetRenderer::new();
    renderer.split_pane_bounds.push(SplitPaneBounds {
        id: tree.root.id,
        identity: identity.clone(),
        axis: StackAxis::Horizontal,
        ratio: 0.5,
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 600.0,
        min_first: 220.0,
        min_second: 300.0,
        clips: Vec::new(),
    });
    renderer.active_split_pane = Some(identity.clone());

    assert_eq!(
        renderer.update_split_pane_drag(0.0, 100.0),
        Some((tree.root.id, 0.22))
    );
    assert_eq!(
        renderer.update_split_pane_drag(1000.0, 100.0),
        Some((tree.root.id, 0.7))
    );

    renderer.focused_split_pane = Some(identity);
    assert_eq!(renderer.adjust_focused_split_pane(1.0, true), None);
    let (_, ratio) = renderer
        .adjust_focused_split_pane(-1.0, true)
        .expect("keyboard resizing should move the divider");
    assert!((ratio - 0.6).abs() < 0.0001);

    let mut conflicting_minimums = renderer.split_pane_bounds[0].clone();
    conflicting_minimums.min_first = 0.0;
    conflicting_minimums.min_second = 980.0;
    assert_eq!(conflicting_minimums.clamp_ratio(0.5), 0.5);
}

#[test]
fn split_pane_layout_keeps_child_minimum_widths() {
    use crate::{app::Viewport, testing::UiTestHarness, view::SplitPaneView};
    use std::{cell::Cell, rc::Rc};

    let observed_ratio = Rc::new(Cell::new(0.9_f32));
    let mut harness = UiTestHarness::from_view_factory(
        || {
            let callback_ratio = Rc::clone(&observed_ratio);
            SplitPaneView::new(
                StackAxis::Horizontal,
                callback_ratio.get(),
                View::Text("Navigation".to_owned()).layout_limits(Some(220), None, None, None),
                View::Text("Inspector".to_owned()).layout_limits(Some(300), None, None, None),
            )
            .on_change(move |ratio| callback_ratio.set(ratio))
            .into()
        },
        Viewport {
            width: 1000,
            height: 600,
        },
        1.0,
    )
    .expect("split pane should lay out headlessly");
    let (split_id, first_id, second_id) = {
        let root = &harness.tree().root;
        (root.id, root.children[0].id, root.children[1].id)
    };
    let first = harness.layout_bounds(first_id).unwrap();
    let second = harness.layout_bounds(second_id).unwrap();
    assert!(first[2] >= 220.0, "first pane width: {}", first[2]);
    assert!(second[2] >= 300.0, "second pane width: {}", second[2]);

    assert!(harness.drag_split_pane_to(split_id, 0.0).unwrap());
    assert!(observed_ratio.get() >= 0.22);
    assert!(harness.layout_bounds(first_id).unwrap()[2] >= 220.0);
    assert!(harness.layout_bounds(second_id).unwrap()[2] >= 300.0);
    assert!(harness.drag_split_pane_to(split_id, 1.0).unwrap());
    assert!(observed_ratio.get() <= 0.7);
    assert!(harness.layout_bounds(first_id).unwrap()[2] >= 220.0);
    assert!(harness.layout_bounds(second_id).unwrap()[2] >= 300.0);
}

#[test]
fn nested_split_pane_outer_drag_respects_combined_inner_minimums() {
    use crate::{app::Viewport, testing::UiTestHarness, view::SplitPaneView};
    use std::{cell::Cell, rc::Rc};

    let outer_ratio = Rc::new(Cell::new(0.5_f32));
    let mut harness = UiTestHarness::from_view_factory(
        || {
            let outer_ratio_for_callback = Rc::clone(&outer_ratio);
            SplitPaneView::new(
                StackAxis::Horizontal,
                outer_ratio.get(),
                View::Text("Navigation".to_owned()).layout_limits(Some(180), None, None, None),
                SplitPaneView::new(
                    StackAxis::Horizontal,
                    0.5,
                    View::Text("Preview".to_owned()).layout_limits(Some(220), None, None, None),
                    View::Text("Inspector".to_owned()).layout_limits(Some(260), None, None, None),
                ),
            )
            .on_change(move |ratio| outer_ratio_for_callback.set(ratio))
            .into()
        },
        Viewport {
            width: 1000,
            height: 600,
        },
        1.0,
    )
    .expect("nested split panes should build");

    let (outer_id, inner_id) = {
        let root = &harness.tree().root;
        (root.id, root.children[1].id)
    };
    assert!(harness.drag_split_pane_to(outer_id, 1.0).unwrap());

    assert!(
        outer_ratio.get() <= 0.52,
        "outer pane must reserve 220px + 260px for the nested split, got ratio {}",
        outer_ratio.get()
    );
    assert!(
        harness.layout_bounds(inner_id).unwrap()[2] >= 479.0,
        "nested split was compressed below its combined minimum width"
    );
}

#[test]
fn split_pane_keeps_textarea_and_text_controls_above_intrinsic_minimums() {
    use crate::{app::Viewport, testing::UiTestHarness, view::SplitPaneView};

    let mut harness = UiTestHarness::from_view_factory(
        || {
            SplitPaneView::new(
                StackAxis::Horizontal,
                0.5,
                View::TextArea(crate::view::TextAreaView::new("", "Write notes")),
                View::SelectableText("A selectable label".to_owned()),
            )
            .into()
        },
        Viewport {
            width: 640,
            height: 360,
        },
        1.0,
    )
    .expect("split with text controls lays out");
    let (split_id, textarea_id, label_id) = {
        let root = &harness.tree().root;
        (root.id, root.children[0].id, root.children[1].id)
    };

    harness
        .drag_split_pane_to(split_id, 0.0)
        .expect("split drag is valid");
    assert!(
        harness.layout_bounds(textarea_id).unwrap()[2] >= 120.0,
        "TextArea keeps a useful horizontal minimum"
    );
    assert!(
        harness.layout_bounds(label_id).unwrap()[2] >= 12.0,
        "selectable text keeps at least one readable glyph cell"
    );
}

#[test]
fn nested_split_pane_propagates_intrinsic_control_minimums() {
    use crate::{
        app::Viewport,
        testing::UiTestHarness,
        view::{ButtonView, SplitPaneView, TextFieldView},
    };
    use std::{cell::Cell, rc::Rc};

    let outer_ratio = Rc::new(Cell::new(0.5_f32));
    let mut metrics = WidgetRenderer::new();
    let theme = crate::theme::Theme::dark();
    let button_minimum = metrics
        .measure_text(
            "Export project",
            theme.typography.button_regular_size as f32,
        )
        .0
        + 28.0;
    let placeholder_width = metrics
        .measure_text("Project name", theme.typography.body_size as f32)
        .0;
    let text_field_minimum = 96.0_f32.max((placeholder_width + 24.0).min(240.0));
    let combined_inner_minimum = button_minimum + text_field_minimum;

    let mut harness = UiTestHarness::from_view_factory(
        || {
            let ratio = Rc::clone(&outer_ratio);
            SplitPaneView::new(
                StackAxis::Horizontal,
                outer_ratio.get(),
                View::Text("Navigation".to_owned()).layout_limits(Some(180), None, None, None),
                SplitPaneView::new(
                    StackAxis::Horizontal,
                    0.5,
                    View::Button(ButtonView::new("Export project")),
                    View::TextField(TextFieldView::new("", "Project name")),
                ),
            )
            .on_change(move |next_ratio| ratio.set(next_ratio))
            .into()
        },
        Viewport {
            width: 1000,
            height: 600,
        },
        1.0,
    )
    .expect("nested split pane should include the controls' intrinsic minimums");

    let (outer_id, inner_id) = {
        let root = &harness.tree().root;
        (root.id, root.children[1].id)
    };
    assert!(harness.drag_split_pane_to(outer_id, 1.0).unwrap());

    let inner_width = harness.layout_bounds(inner_id).unwrap()[2];
    assert!(
        inner_width + 0.5 >= combined_inner_minimum,
        "outer split compressed the nested controls: got {inner_width}px, need at least {combined_inner_minimum}px"
    );
    assert!(
        outer_ratio.get() * 1000.0 + 0.5 <= 1000.0 - combined_inner_minimum,
        "outer ratio {} did not reserve the nested controls' combined minimum",
        outer_ratio.get()
    );
}

#[test]
fn split_pane_drag_respects_minimums_through_padding_wrappers() {
    use crate::{app::Viewport, testing::UiTestHarness, view::SplitPaneView};
    use std::{cell::Cell, rc::Rc};

    let observed_ratio = Rc::new(Cell::new(0.5_f32));
    let mut harness = UiTestHarness::from_view_factory(
        || {
            let callback_ratio = Rc::clone(&observed_ratio);
            SplitPaneView::new(
                StackAxis::Horizontal,
                callback_ratio.get(),
                View::Text("Navigation".to_owned())
                    .layout_limits(Some(220), None, None, None)
                    .padding(12),
                View::Text("Inspector".to_owned())
                    .layout_limits(Some(300), None, None, None)
                    .padding(12),
            )
            .on_change(move |ratio| callback_ratio.set(ratio))
            .into()
        },
        Viewport {
            width: 1000,
            height: 600,
        },
        1.0,
    )
    .expect("wrapped split pane should lay out headlessly");

    let root = &harness.tree().root;
    let split_id = root.id;
    let first_id = root.children[0].id;
    let second_id = root.children[1].id;
    let split_width = harness.layout_bounds(split_id).unwrap()[2];
    assert!(harness.layout_bounds(first_id).unwrap()[2] >= 244.0);
    assert!(harness.layout_bounds(second_id).unwrap()[2] >= 324.0);

    assert!(harness.drag_split_pane_to(split_id, 0.0).unwrap());
    assert!(
        observed_ratio.get() * split_width + 0.1 >= 244.0,
        "ratio {} put the first pane below its padded minimum in {split_width}px",
        observed_ratio.get()
    );
    assert!(harness.layout_bounds(first_id).unwrap()[2] >= 244.0);
    assert!(harness.layout_bounds(second_id).unwrap()[2] >= 324.0);
}

#[test]
fn split_pane_drag_respects_button_and_text_field_intrinsic_sizes() {
    use crate::{
        app::Viewport,
        testing::UiTestHarness,
        view::{ButtonView, SplitPaneView, TextFieldView},
    };
    use std::{cell::Cell, rc::Rc};

    let mut text_metrics = WidgetRenderer::new();
    let expected_button_minimum = text_metrics
        .measure_text(
            "Export project",
            crate::theme::Theme::dark().typography.button_regular_size as f32,
        )
        .0
        + 28.0;

    let observed_ratio = Rc::new(Cell::new(0.5_f32));
    let mut harness = UiTestHarness::from_view_factory(
        || {
            let callback_ratio = Rc::clone(&observed_ratio);
            SplitPaneView::new(
                StackAxis::Horizontal,
                observed_ratio.get(),
                View::Button(ButtonView::new("Export project")),
                View::TextField(TextFieldView::new("", "Project name")),
            )
            .on_change(move |ratio| callback_ratio.set(ratio))
            .into()
        },
        Viewport {
            width: 1000,
            height: 600,
        },
        1.0,
    )
    .expect("intrinsic control minimums should be measured");

    let split_id = harness.tree().root.id;
    assert!(harness.drag_split_pane_to(split_id, 0.0).unwrap());
    assert!(
        observed_ratio.get() * 1000.0 + 0.5 >= expected_button_minimum,
        "button pane must honor shaped label width plus horizontal padding: expected={expected_button_minimum}, ratio={}",
        observed_ratio.get()
    );

    assert!(harness.drag_split_pane_to(split_id, 1.0).unwrap());
    assert!(
        observed_ratio.get() <= 0.9,
        "text field's placeholder-based minimum must preserve usable input width: ratio={}",
        observed_ratio.get()
    );
}

#[test]
fn split_pane_drag_respects_select_and_slider_intrinsic_sizes() {
    use crate::{
        app::Viewport,
        testing::UiTestHarness,
        view::{SelectOption, SelectView, SliderView, SplitPaneView},
    };

    for (make_control, expected_minimum, name) in [
        (
            Box::new(|| {
                View::Select(SelectView::new(
                    "quality",
                    [SelectOption::new("quality", "Quality")],
                ))
            }) as Box<dyn Fn() -> View>,
            144.0,
            "select",
        ),
        (
            Box::new(|| View::Slider(SliderView::new(0.5, 0.0, 1.0))) as Box<dyn Fn() -> View>,
            96.0,
            "slider",
        ),
    ] {
        let mut harness = UiTestHarness::from_view_factory(
            move || {
                SplitPaneView::new(StackAxis::Horizontal, 0.5, make_control(), View::Spacer).into()
            },
            Viewport {
                width: 1000,
                height: 600,
            },
            1.0,
        )
        .expect("intrinsic control minimum should be measured");

        let split_id = harness.tree().root.id;
        assert!(harness.drag_split_pane_to(split_id, 0.0).unwrap());
        let first_width = harness
            .layout_bounds(harness.tree().root.children[0].id)
            .unwrap()[2];
        assert!(
            first_width + 0.5 >= expected_minimum,
            "{name} pane was compressed below its {expected_minimum}px intrinsic width: {first_width}px"
        );
    }
}
