use super::*;

#[test]
fn cross_alignment_positions_a_control_at_the_parent_edge() {
    let tree = View::VStack(vec![
        View::Button(crate::view::ButtonView::new("Save")).align(crate::view::CrossAlignment::End),
    ])
    .frame(Some(500), Some(160))
    .build()
    .expect("tree builds")
    .tree;
    let aligned = &tree.root.children[0].children[0];
    let button = &aligned.children[0];
    let mut renderer = WidgetRenderer::new();
    let mut layout = std::mem::take(&mut renderer.layout_tree);
    let root = renderer
        .create_layout_node(&mut layout, &tree.root)
        .expect("layout tree builds");
    layout.compute(root, 500.0, 160.0).expect("layout computes");
    let aligned_layout = renderer.layout_nodes[&aligned.id];
    let aligned_bounds = layout
        .layout(aligned_layout)
        .expect("aligned layout exists");
    let button_layout = renderer.layout_nodes[&button.id];
    let button_bounds = layout.layout(button_layout).expect("button layout exists");
    assert!(aligned_bounds.location.x > 0.0);
    assert!(aligned_bounds.location.x + aligned_bounds.size.width <= 500.0);
    assert_eq!(button_bounds.location.x, 0.0);
}

#[test]
fn constrained_row_reflows_text_height_and_reuses_the_correct_measurement() {
    let text = "界".repeat(150);
    let tree = View::HStack(vec![
        View::Text(text),
        View::Button(crate::view::ButtonView::new("Open settings")),
    ])
    .build()
    .expect("tree builds")
    .tree;
    fn find_text(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::Text(_)) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_text)
    }
    let text_id = find_text(&tree.root).expect("text node is present");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let narrow = crate::app::Viewport {
        width: 720,
        height: 300,
    };
    renderer
        .draw(&mut scene, &tree, narrow, &mut states, &Theme::light(), 1.0)
        .expect("narrow frame draws");
    let text_layout = renderer.layout_nodes[&text_id];
    let narrow_bounds = renderer.layout_tree.layout(text_layout).unwrap();
    let narrow_height = narrow_bounds.size.height;
    assert!(narrow_height > 30.0, "text should wrap: {narrow_bounds:?}");

    renderer
        .draw_with_layout_reuse(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 1800,
                height: 300,
            },
            &mut states,
            &Theme::light(),
            1.0,
            true,
        )
        .expect("wide frame reflows");
    let wide_bounds = renderer.layout_tree.layout(text_layout).unwrap();
    assert!(
        wide_bounds.size.height < narrow_height,
        "wide layout should reduce wrapped text height: {wide_bounds:?}"
    );
}

#[test]
fn measured_caption_height_accounts_for_wrapped_latin_text() {
    let mut renderer = WidgetRenderer::new();
    let text = "Collect small ideas here before they disappear.";
    let (_, one_line_height) = renderer.measure_text(text, 13.0);
    let (_, wrapped_height) = renderer.measure_text_wrapped(text, 13.0, 220.0);

    assert!(
        wrapped_height > one_line_height,
        "wrapped height {wrapped_height} must exceed intrinsic line height {one_line_height}"
    );
}

#[test]
fn icon_button_keeps_its_label_and_uses_a_combined_content_width() {
    let tree = View::Button(crate::view::ButtonView::new("Open").icon("search"))
        .build()
        .expect("icon button tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 240,
                height: 100,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("icon button with a built-in icon draws");

    let button = renderer.button_bounds.first().expect("button is painted");
    assert!(button.width > button.height, "label needs horizontal space");
    assert!(
        !renderer.text_images.is_empty(),
        "the label must still be rasterized when icon lookup fails"
    );
}

#[test]
fn select_and_checkbox_text_use_the_theme_typography_tokens() {
    let tree = View::VStack(vec![
        View::Select(crate::view::SelectView::new(
            "first",
            [crate::view::SelectOption::new("first", "First option")],
        )),
        View::Checkbox(crate::view::CheckboxView::new("Enable feature", false)),
    ])
    .build()
    .expect("control tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut theme = Theme::light();
    theme.body_font_size = 22.0;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 420,
                height: 180,
            },
            &mut states,
            &theme,
            1.0,
        )
        .expect("token-scaled controls draw");

    let font_sizes = renderer
        .text_images
        .keys()
        .map(|key| key.font_size)
        .collect::<std::collections::HashSet<_>>();
    assert!(
        font_sizes.contains(&(22.0_f32.round().max(1.0) as u32)),
        "Checkbox text should use body_font_size, got {font_sizes:?}"
    );
}

#[test]
fn nested_card_caption_uses_its_constrained_wrapped_height() {
    let caption = "Collect small ideas here before they disappear.";
    let tree = View::Frame {
        width: Some(280),
        height: None,
        animation: None,
        child: Box::new(View::Card(vec![View::Stack {
            axis: crate::view::StackAxis::Vertical,
            spacing: 4,
            children: vec![View::ScrollView {
                height: 180,
                follow_bottom: false,
                scroll_to: None,
                children: vec![View::Stack {
                    axis: crate::view::StackAxis::Vertical,
                    spacing: 4,
                    children: vec![
                        View::Button(crate::view::ButtonView::new("Ideas for later")),
                        View::Caption(caption.to_owned()),
                    ],
                }],
            }],
        }])),
    }
    .build()
    .expect("tree builds")
    .tree;
    fn find_caption(node: &ViewNode, caption: &str) -> Option<ViewId> {
        if matches!(&node.kind, ViewKind::Caption(value) if value == caption) {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_caption(child, caption))
    }
    let caption_id = find_caption(&tree.root, caption).expect("caption is present");
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 480,
                height: 300,
            },
            &mut StateContext::default().view_state_store(),
            &Theme::light(),
            1.0,
        )
        .expect("frame draws");
    let bounds = renderer
        .layout_tree
        .layout(renderer.layout_nodes[&caption_id])
        .unwrap();
    // The card's content box is 280 - 2 * panel_padding_x (20) = 240 wide.
    assert!(
        bounds.size.width <= 240.0,
        "scroll content exceeded card width: {bounds:?}"
    );
    assert!(
        bounds.size.height > 17.0,
        "caption did not wrap: {bounds:?}"
    );
}
