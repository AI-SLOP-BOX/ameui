use super::*;

#[test]
fn pressed_button_uses_the_configured_scale_about_its_centre() {
    let bounds = crate::layout::LayoutBox {
        location: taffy::Point { x: 0.0, y: 0.0 },
        size: taffy::Size {
            width: 100.0,
            height: 40.0,
        },
    };
    let pressed = press_transform(Some(0.97), true, 0.0, 0.0, &bounds);
    let rest = press_transform(Some(0.97), false, 0.0, 0.0, &bounds);
    assert_eq!(rest, vello::kurbo::Affine::IDENTITY);
    assert!(
        (pressed * vello::kurbo::Point::new(50.0, 20.0) - vello::kurbo::Point::new(50.0, 20.0))
            .length()
            < 1e-6
    );
    let scaled = pressed * vello::kurbo::Point::new(100.0, 20.0);
    assert!((scaled.y - 20.0).abs() < 1e-6);
    assert!(scaled.x < 100.0, "pressed body shrinks: {scaled:?}");
}

#[test]
fn no_config_or_non_finite_scale_is_a_noop() {
    let bounds = crate::layout::LayoutBox {
        location: taffy::Point { x: 0.0, y: 0.0 },
        size: taffy::Size {
            width: 100.0,
            height: 40.0,
        },
    };
    assert_eq!(
        press_transform(None, true, 0.0, 0.0, &bounds),
        vello::kurbo::Affine::IDENTITY
    );
    assert_eq!(
        press_transform(Some(f32::NAN), true, 0.0, 0.0, &bounds),
        vello::kurbo::Affine::IDENTITY
    );
}

#[test]
fn squished_icon_button_clips_content_to_layout_bounds() {
    use crate::view::View;
    let tree = View::HStack(vec![
        View::Button(crate::view::ButtonView::new("").icon("link")),
        View::Button(crate::view::ButtonView::new("Browse")),
    ])
    .frame(Some(56), None)
    .build()
    .expect("squished row builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 200,
                height: 48,
            },
            &mut states,
            &Theme::dark(),
            2.0,
        )
        .expect("squished icon button paints without error");
    assert_eq!(renderer.button_bounds.len(), 2);
    assert!(renderer.button_bounds[0].width < 42.0);
}
