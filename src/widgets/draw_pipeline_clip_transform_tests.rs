use super::*;

#[test]
fn active_clips_are_mapped_into_the_current_node_transform_space() {
    let mut renderer = WidgetRenderer::new();
    let transform = vello::kurbo::Affine::translate((50.0, 0.0));
    renderer.paint_transform = transform;
    renderer.active_clips.push(ClipBounds {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
        paint_transform: transform,
    });
    let clipped = renderer.intersect_with_active_clips(vello::kurbo::Rect::new(
        0.0, 0.0, 100.0, 100.0,
    ));
    assert_eq!(clipped, vello::kurbo::Rect::new(0.0, 0.0, 10.0, 10.0));
}

#[test]
fn singular_node_transform_yields_empty_clip() {
    let clip = ClipBounds {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
        paint_transform: vello::kurbo::Affine::IDENTITY,
    };
    assert!(active_clip_rect_in_node_space(&clip, vello::kurbo::Affine::scale(0.0)).is_none());
}
