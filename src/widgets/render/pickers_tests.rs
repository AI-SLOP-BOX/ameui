use super::*;
use crate::view::View;

#[test]
fn slider_custom_colors_paint_and_serialize_cleanly() {
    let tree = View::Slider(
        crate::view::SliderView::new(0.4, 0.0, 1.0)
            .thumb_color("#ffffff")
            .active_color("#38bdf8")
            .track_color("#334155"),
    )
    .build()
    .expect("slider builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 280,
                height: 60,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("custom-colored slider paints");
    assert!(!scene.encoding().draw_tags.is_empty());
    assert_eq!(
        parse_slider_hex_color("#38bdf8"),
        Some(vello::peniko::Color::from_rgb8(0x38, 0xbd, 0xf8))
    );
}
