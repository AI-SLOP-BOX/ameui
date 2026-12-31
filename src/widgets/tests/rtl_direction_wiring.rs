use super::*;
use crate::rtl_layout::TextDirection;

fn draw_tree(renderer: &mut WidgetRenderer, tree: &ViewTree) {
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            tree,
            crate::app::Viewport {
                width: 480,
                height: 320,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("tree draws");
}

fn find_id(node: &ViewNode, predicate: impl Fn(&ViewNode) -> bool + Copy) -> Option<ViewId> {
    if predicate(node) {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_id(child, predicate))
}

#[test]
fn rtl_taffy_layout_reverses_row_and_survives_text_remeasure() {
    let tree = View::HStack(vec![
        View::Button(crate::view::ButtonView::new("First")),
        View::Text("A wrapped label inside an RTL row".repeat(4)),
        View::Button(crate::view::ButtonView::new("Second")),
    ])
    .frame(Some(320), Some(140))
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    renderer.set_text_direction(TextDirection::Rtl);
    draw_tree(&mut renderer, &tree);

    assert!(
        renderer.button_bounds.len() >= 2,
        "both buttons have bounds"
    );
    assert!(
        renderer.button_bounds[0].x > renderer.button_bounds[1].x,
        "RTL row must place the first button on the right"
    );
    let text_id = find_id(&tree.root, |node| matches!(node.kind, ViewKind::Text(_)))
        .expect("text node exists");
    let layout_node = renderer.layout_nodes[&text_id];
    let style = renderer
        .layout_tree
        .style_of(layout_node)
        .expect("layout style exists");
    assert_eq!(
        style.direction,
        taffy::Direction::Rtl,
        "post-layout text remeasure must keep the Taffy direction"
    );
}

#[test]
fn rtl_vertical_scrollbar_hits_drags_and_paints_on_the_left_edge() {
    let tree = View::Frame {
        width: Some(200),
        height: Some(120),
        animation: None,
        child: Box::new(View::ScrollView {
            height: 120,
            follow_bottom: false,
            scroll_to: None,
            children: vec![View::Frame {
                width: None,
                height: Some(600),
                animation: None,
                child: Box::new(View::Text("scroll content".to_owned())),
            }],
        }),
    }
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    renderer.set_text_direction(TextDirection::Rtl);
    draw_tree(&mut renderer, &tree);
    let bounds = renderer
        .scroll_bounds
        .iter()
        .find(|bounds| !bounds.horizontal && bounds.max_offset > 0.0)
        .cloned()
        .expect("vertical scroll bounds");
    assert_eq!(
        renderer.vertical_scrollbar_edge_x(bounds.x, bounds.width),
        bounds.x + 2.0,
        "RTL vertical scrollbar hugs the left paint edge"
    );
    let (left, top) = (f64::from(bounds.x) + 4.0, f64::from(bounds.y + 8.0));
    let (right, top_right) = (
        f64::from(bounds.x + bounds.width) - 4.0,
        f64::from(bounds.y + 8.0),
    );
    assert!(
        renderer.scrollbar_hovered_at(left, top),
        "RTL scrollbar hit strip must be on the left"
    );
    assert!(!renderer.scrollbar_hovered_at(right, top_right));
    let context = StateContext::default();
    let mut states = context.view_state_store();
    assert!(renderer.begin_scrollbar_drag(&mut states, left, top));
    assert!(renderer.drag_scrollbar(
        &mut states,
        left,
        f64::from(bounds.y + bounds.height) - 12.0
    ));
    assert!(
        bounds.motion.get().offset > 0.0,
        "dragging the mirrored vertical scrollbar must still scroll"
    );
    assert!(renderer.end_scrollbar_drag());
}

#[test]
fn rtl_horizontal_scrollbar_mirrors_thumb_hit_and_drag() {
    let tree = View::Frame {
        width: Some(240),
        height: Some(120),
        animation: None,
        child: Box::new(crate::view::HorizontalScrollView(
            200,
            vec![View::Frame {
                width: Some(600),
                height: Some(80),
                animation: None,
                child: Box::new(View::Text("wide row".to_owned())),
            }],
        )),
    }
    .build()
    .expect("tree builds")
    .tree;
    let mut renderer = WidgetRenderer::new();
    renderer.set_text_direction(TextDirection::Rtl);
    draw_tree(&mut renderer, &tree);
    let bounds = renderer
        .scroll_bounds
        .iter()
        .find(|bounds| bounds.horizontal && bounds.max_offset > 0.0)
        .cloned()
        .expect("horizontal scroll bounds");
    let y = f64::from(bounds.y + bounds.height) - 8.0;
    let right = f64::from(bounds.x + bounds.width - 20.0);
    let left = f64::from(bounds.x + 20.0);
    assert!(
        renderer.scrollbar_hovered_at(right, y),
        "RTL horizontal scrollbar hit strip covers the bottom edge"
    );
    let context = StateContext::default();
    let mut states = context.view_state_store();
    assert!(renderer.begin_scrollbar_drag(&mut states, right, y));
    assert_eq!(
        bounds.motion.get().offset,
        0.0,
        "at offset 0 the RTL horizontal thumb is under the right-edge press"
    );
    assert!(renderer.drag_scrollbar(&mut states, left, y));
    assert!(
        bounds.motion.get().offset > 0.0,
        "dragging an RTL horizontal thumb left must advance the offset"
    );
    assert!(renderer.end_scrollbar_drag());
}

#[test]
fn rtl_split_pane_hit_test_and_drag_resolve_the_logical_edge() {
    let mut renderer = WidgetRenderer::new();
    renderer.set_text_direction(TextDirection::Rtl);
    let identity = crate::view::NodePath::default();
    renderer
        .split_pane_bounds
        .push(crate::widgets::SplitPaneBounds {
            id: ViewId(1),
            identity: identity.clone(),
            axis: crate::view::StackAxis::Horizontal,
            ratio: 0.3,
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 200.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
    assert!(
        renderer.active_split_pane.is_none(),
        "no pane is active before the press"
    );
    let _ = renderer.begin_split_pane_drag(700.0, 20.0);
    assert!(
        renderer.active_split_pane.is_some(),
        "RTL divider sits at 1 - ratio from the left edge"
    );
    assert!(renderer.update_split_pane_drag(300.0, 20.0).is_some());
    let bounds = &renderer.split_pane_bounds[0];
    assert!(
        (bounds.ratio - 0.7).abs() < 0.001,
        "dragging right-to-left raises the RTL logical start ratio, got {}",
        bounds.ratio
    );
}

#[test]
fn rtl_table_column_resize_uses_logical_end_edge() {
    let mut renderer = WidgetRenderer::new();
    renderer.set_text_direction(TextDirection::Rtl);
    renderer
        .table_column_resize_bounds
        .push(crate::widgets::TableColumnResizeBounds {
            id: ViewId(1),
            column: 0,
            x: 10.0,
            y: 10.0,
            width: 80.0,
            height: 28.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
    assert!(
        renderer.begin_table_column_drag(11.0, 12.0),
        "RTL column divider is its logical end (left) edge"
    );
    let (_, _, width) = renderer
        .update_table_column_drag(5.0)
        .expect("drag updates column width");
    assert!(
        width > 80.0,
        "dragging the RTL divider left widens the column, got {width}"
    );
}

#[test]
fn rtl_slider_pointer_scrub_starts_at_the_right_edge() {
    let tree = View::Slider(crate::view::SliderView::new(0.0, 0.0, 100.0))
        .frame(Some(220), Some(32))
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    renderer.set_text_direction(TextDirection::Rtl);
    draw_tree(&mut renderer, &tree);
    let bounds = renderer.slider_bounds[0].clone();
    let center_y = f64::from(bounds.y + bounds.height * 0.5);
    let left = f64::from(bounds.x + 8.0);
    let (_, value) = renderer
        .begin_slider_drag(left, center_y)
        .expect("RTL slider scrubs from the right");
    assert!(
        value > 90.0,
        "in RTL the left edge is the maximum end of the track, got {value}"
    );
    assert!(renderer.end_slider_drag().is_some());
}

struct RtlSliderApp;

impl crate::app::App for RtlSliderApp {
    fn window_config(&self) -> crate::app::WindowConfig {
        crate::app::WindowConfig::default().text_direction(TextDirection::Rtl)
    }

    fn view(&mut self) -> View {
        View::Slider(crate::view::SliderView::new(75.0, 0.0, 100.0)).frame(Some(220), Some(40))
    }
}

struct RtlScrollbarApp;

impl crate::app::App for RtlScrollbarApp {
    fn window_config(&self) -> crate::app::WindowConfig {
        crate::app::WindowConfig::default().text_direction(TextDirection::Rtl)
    }

    fn view(&mut self) -> View {
        View::ScrollView {
            height: 120,
            follow_bottom: false,
            scroll_to: None,
            children: vec![View::Frame {
                width: None,
                height: Some(600),
                animation: None,
                child: Box::new(View::Spacer),
            }],
        }
        .scrollbar(crate::view::ScrollbarVisibility::Always)
    }
}

#[test]
fn rtl_slider_paints_active_fill_from_the_logical_start_right_edge() {
    let mut harness = crate::testing::UiTestHarness::new(
        RtlSliderApp,
        crate::app::Viewport {
            width: 320,
            height: 120,
        },
    )
    .expect("harness builds");
    let bounds = harness.renderer().slider_bounds[0].clone();
    let cy = bounds.y + bounds.height * 0.5;
    let left = harness
        .pixel_at(bounds.x + bounds.width * 0.2, cy)
        .expect("left pixel");
    let right = harness
        .pixel_at(bounds.x + bounds.width * 0.85, cy)
        .expect("right pixel");
    let accent = Theme::light().accent.to_rgba8().to_u8_array();
    assert!(
        right[0..3]
            .iter()
            .zip(accent[0..3].iter())
            .all(|(a, b)| (*a as i32 - *b as i32).abs() <= 24),
        "RTL slider active fill should cover the right side, got {right:?} vs accent {accent:?}"
    );
    assert_ne!(left, right, "the active fill must not cover the left side");
}

#[test]
fn rtl_scrollbar_paints_thumb_on_the_left_edge() {
    let mut harness = crate::testing::UiTestHarness::new(
        RtlScrollbarApp,
        crate::app::Viewport {
            width: 320,
            height: 200,
        },
    )
    .expect("harness builds");
    let bounds = harness.renderer().scroll_bounds[0].clone();
    let y = bounds.y + 8.0;
    let left = harness.pixel_at(bounds.x + 3.0, y).expect("left pixel");
    let right = harness
        .pixel_at(bounds.x + bounds.width - 3.0, y)
        .expect("right pixel");
    let content = harness
        .pixel_at(bounds.x + bounds.width * 0.5, y)
        .expect("content pixel");
    assert_ne!(
        left, content,
        "RTL scrollbar thumb should paint over the left edge"
    );
    assert_eq!(
        right, content,
        "the right edge must stay free of the scrollbar thumb"
    );
}
