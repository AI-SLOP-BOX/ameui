use super::*;

/// The bridge stores the value read by `lod_allows`, so the host's zoom
/// actually selects the `ZoomLod` branch instead of the `1.0` default.
#[test]
fn host_zoom_bridge_stores_scale_used_by_lod() {
    let mut renderer = WidgetRenderer::new();
    assert_eq!(renderer.zoom_lod_scale(), 1.0);

    renderer.set_host_zoom_scale(0.25);
    assert_eq!(renderer.zoom_lod_scale(), 0.25);
    renderer.set_host_zoom_scale(3.5);
    assert_eq!(renderer.zoom_lod_scale(), 3.5);

    // The stored scale is the exact one the LOD predicate consults.
    assert!(!crate::widgets::zoom_lod::lod_allows(
        0.5,
        2.0,
        renderer.zoom_lod_scale()
    ));
    renderer.set_host_zoom_scale(1.0);
    assert!(crate::widgets::zoom_lod::lod_allows(
        0.5,
        2.0,
        renderer.zoom_lod_scale()
    ));
}

/// A non-finite host scale must fail closed to `1.0`, never reach paint.
#[test]
fn host_zoom_bridge_falls_back_to_one_for_non_finite() {
    let mut renderer = WidgetRenderer::new();
    renderer.set_host_zoom_scale(f32::NAN);
    assert_eq!(renderer.zoom_lod_scale(), 1.0);
    renderer.set_host_zoom_scale(f32::INFINITY);
    assert_eq!(renderer.zoom_lod_scale(), 1.0);
    renderer.set_host_zoom_scale(f32::NEG_INFINITY);
    assert_eq!(renderer.zoom_lod_scale(), 1.0);
}
