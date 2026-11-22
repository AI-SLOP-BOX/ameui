//! REQ-463 discriminating pins for declarative zoom LOD.
//!
//! The detail branch contains a Canvas slot (so painting it is observable via
//! the host canvas dispatch) and a Button (so hit-testing it is observable via
//! `button_at`). Both pins must hold at `scale < min_scale` and fail as soon as
//! the `lod_allows` check is bypassed.

use super::*;

#[derive(Default)]
struct CountingCanvas {
    draws: usize,
}

impl crate::app::CanvasSlotDispatch for CountingCanvas {
    fn draw(
        &mut self,
        _canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: crate::app::CanvasBounds,
    ) {
        let _ = (scene, bounds);
        self.draws += 1;
    }
}

/// Builds a ZoomLOD whose detail branch paints one canvas slot and one button.
fn zoom_lod_tree() -> crate::view::ViewTree {
    View::ZoomLod {
        min_scale: 0.5,
        max_scale: 2.0,
        detail: Box::new(View::VStack(vec![
            View::Canvas("lod-detail".to_owned()).frame(Some(120), Some(40)),
            View::Button(crate::view::ButtonView::new("Detail").action_id("detail")),
        ])),
        simplified: Box::new(View::Skeleton {
            width: 120,
            height: 40,
            radius: 6,
        }),
    }
    .build()
    .expect("ZoomLOD tree builds")
    .tree
}

fn paint(
    renderer: &mut WidgetRenderer,
    states: &mut ViewStateStore,
    tree: &crate::view::ViewTree,
    dispatch: &mut CountingCanvas,
) {
    let context = StateContext::default();
    renderer
        .draw_with_assets_and_canvas(
            &mut vello::Scene::new(),
            tree,
            crate::app::Viewport {
                width: 400,
                height: 320,
            },
            states,
            &Theme::light(),
            1.0,
            false,
            &crate::asset::AssetStore::default(),
            &context,
            dispatch,
        )
        .expect("ZoomLOD paints");
}

fn detail_button_center(renderer: &WidgetRenderer) -> (f64, f64, ViewId) {
    let bounds = renderer
        .button_bounds
        .iter()
        .find(|bounds| bounds.action_id.as_deref() == Some("detail"))
        .expect("detail button was painted at an in-range scale");
    (
        f64::from(bounds.x + bounds.width * 0.5),
        f64::from(bounds.y + bounds.height * 0.5),
        bounds.id,
    )
}

/// PIN (REQ-463, PAINT): at `scale < min_scale` the detailed child branch is
/// skipped in the paint walk — its Canvas slot never reaches the host dispatch
/// — while at an in-range scale the same slot is painted exactly once.
#[test]
fn req463_detail_branch_is_not_painted_below_min_scale() {
    let tree = zoom_lod_tree();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvas::default();

    renderer.set_zoom_lod_scale(0.25); // strictly below min_scale = 0.5
    paint(&mut renderer, &mut states, &tree, &mut dispatch);
    assert_eq!(
        dispatch.draws, 0,
        "detail Canvas must NOT be painted when scale < min_scale"
    );

    renderer.set_zoom_lod_scale(1.0); // inside [0.5, 2.0]
    paint(&mut renderer, &mut states, &tree, &mut dispatch);
    assert_eq!(
        dispatch.draws, 1,
        "detail Canvas must be painted once when the scale is in range"
    );
}

/// PIN (REQ-463, HIT-TEST): at `scale < min_scale` the detailed child branch is
/// skipped in hit testing — the Detail button that was hittable in range is no
/// longer returned by `button_at`.
#[test]
fn req463_detail_branch_is_not_hit_tested_below_min_scale() {
    let tree = zoom_lod_tree();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvas::default();

    // In range first: establish the painted button's hit rectangle.
    renderer.set_zoom_lod_scale(1.0);
    paint(&mut renderer, &mut states, &tree, &mut dispatch);
    let (x, y, detail_id) = detail_button_center(&renderer);
    assert_eq!(
        renderer.button_at(x, y),
        Some(detail_id),
        "sanity: the Detail button must be hittable inside the band"
    );

    // Zoom out below min_scale: the same point must no longer hit detail.
    renderer.set_zoom_lod_scale(0.25);
    paint(&mut renderer, &mut states, &tree, &mut dispatch);
    assert_ne!(
        renderer.button_at(x, y),
        Some(detail_id),
        "scale < min_scale must remove the detail branch from hit testing"
    );
}

/// PIN (REQ-463, HIT-TEST CONSULTATION): even if stale detail bounds survive a
/// repaint, the hit-test path consults the LOD decision recorded by paint and
/// still refuses the hit while the branch is hidden.
#[test]
fn req463_hidden_detail_bounds_are_not_hit_even_if_stale() {
    let tree = zoom_lod_tree();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvas::default();

    renderer.set_zoom_lod_scale(1.0);
    paint(&mut renderer, &mut states, &tree, &mut dispatch);
    let (x, y, detail_id) = detail_button_center(&renderer);
    let stale = renderer
        .button_bounds
        .iter()
        .find(|bounds| bounds.id == detail_id)
        .cloned()
        .expect("detail bounds captured");

    renderer.set_zoom_lod_scale(0.25);
    paint(&mut renderer, &mut states, &tree, &mut dispatch);
    // Simulate a stale bounds entry that a cache replay could leave behind.
    renderer.button_bounds.push(stale);
    assert_ne!(
        renderer.button_at(x, y),
        Some(detail_id),
        "hidden ZoomLOD detail must be filtered from hit testing even with stale bounds"
    );
}
