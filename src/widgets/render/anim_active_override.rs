//! Live-draw integration for renderer-held paint overrides.
//!
//! `anim_paint::PaintOverride` used to be reachable only through the one-shot
//! `WidgetRenderer::draw_with_paint_override` entry point, which no production
//! call site used. The window draws through
//! `WidgetRenderer::draw_with_assets_and_canvas` instead (see
//! `src/core/window/event_dispatch.rs`). This module bridges the two without
//! touching the window: the live entry point consults the override the
//! renderer holds, and delegates here when one is active.
//!
//! The override is presentation-only. The plain frame is recorded into a
//! scratch scene by the *same* live draw entry point (so assets, canvas slots,
//! hit bounds and state are identical), then appended into the caller's scene
//! inside a layer with the requested alpha and a relative Y translation.
//! No layout, wrapping or hit-test geometry is changed.
//!
//! `None` (the default) never enters this module: the live draw keeps its
//! existing code path and output byte-for-byte.

use vello::{
    Scene,
    kurbo::{Affine, Rect},
    peniko::Fill,
};

use crate::app::{CanvasSlotDispatch, Viewport};
use crate::asset::AssetStore;
use crate::state::{StateContext, ViewStateStore};
use crate::theme::Theme;
use crate::view::ViewTree;
use crate::widgets::WidgetRenderer;
use crate::widgets::anim_paint::PaintOverride;

/// Draw one frame, wrapping it in a paint-only layer when an override applies.
///
/// The renderer-held override is suspended for the nested draw so this pass
/// cannot re-enter itself; it is always restored before returning, including
/// on a paint error. An identity override takes the ordinary draw path with no
/// extra layer or transform, which keeps `draw_with_paint_override(identity)`
/// pixel-identical to `WidgetRenderer::draw`.
pub(crate) struct OverridePassArgs<'a> {
    pub(crate) renderer: &'a mut WidgetRenderer,
    pub(crate) scene: &'a mut Scene,
    pub(crate) tree: &'a ViewTree,
    pub(crate) viewport: Viewport,
    pub(crate) states: &'a mut ViewStateStore,
    pub(crate) theme: &'a Theme,
    pub(crate) scale_factor: f32,
    pub(crate) reuse_layout: bool,
    pub(crate) assets: &'a AssetStore,
    pub(crate) state_context: &'a StateContext,
    pub(crate) canvas: &'a mut dyn CanvasSlotDispatch,
    pub(crate) paint_override: PaintOverride,
}

pub(crate) fn paint_override_pass(args: OverridePassArgs<'_>) -> Result<(), String> {
    let OverridePassArgs {
        renderer,
        scene,
        tree,
        viewport,
        states,
        theme,
        scale_factor,
        reuse_layout,
        assets,
        state_context,
        canvas,
        paint_override,
    } = args;
    let paint_override = paint_override.sanitized();
    // Take the held override first: the nested live draw must see `None`,
    // otherwise it would delegate straight back into this function.
    let held = renderer.active_paint_override.take();

    if paint_override.is_identity() {
        let result = renderer.draw_with_assets_and_canvas(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            reuse_layout,
            assets,
            state_context,
            canvas,
        );
        renderer.active_paint_override = held;
        return result;
    }

    let mut subtree = Scene::new();
    let result = renderer.draw_with_assets_and_canvas(
        &mut subtree,
        tree,
        viewport,
        states,
        theme,
        scale_factor,
        reuse_layout,
        assets,
        state_context,
        canvas,
    );
    renderer.active_paint_override = held;
    result?;

    // A generous clip keeps the translated subtree fully visible; the
    // caller's own surface bounds decide what ends up on screen.
    let clip = Rect::new(
        -4096.0,
        -4096.0,
        f64::from(viewport.width) + 4096.0,
        f64::from(viewport.height) + 4096.0,
    );
    scene.push_layer(
        Fill::NonZero,
        vello::peniko::BlendMode::default(),
        paint_override.alpha,
        Affine::IDENTITY,
        &clip,
    );
    scene.append(
        &subtree,
        Some(Affine::translate((0.0, f64::from(paint_override.dy)))),
    );
    scene.pop_layer();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_animation_bridge::{AnimationSpec, FrameClock};
    use crate::scroll_driven::{DrivenEasing, DrivenValue, ScrollProgress};
    use crate::view::View;
    use crate::widgets::NoCanvasDispatch;
    use crate::widgets::anim_paint::override_from_clock;

    fn tree() -> ViewTree {
        View::Card(vec![View::Text("live override".to_owned())])
            .build()
            .expect("tree builds")
            .tree
    }

    fn viewport() -> Viewport {
        Viewport {
            width: 480,
            height: 320,
        }
    }

    /// A comparable slice of the Vello encoding. It covers path geometry,
    /// draw commands, transforms, styles and clip/layer counts, so two frames
    /// with equal snapshots are visually identical for these tests.
    fn ops(scene: &Scene) -> impl PartialEq + std::fmt::Debug {
        let e = scene.encoding();
        (
            e.path_tags.iter().map(|tag| tag.0).collect::<Vec<u8>>(),
            e.path_data.clone(),
            e.draw_tags.iter().map(|tag| tag.0).collect::<Vec<u32>>(),
            e.draw_data.clone(),
            e.transforms.clone(),
            e.styles.clone(),
            e.n_paths,
            e.n_clips,
            e.n_open_clips,
        )
    }

    /// Draw through the *live* window entry point with a given renderer-held
    /// override, using the same no-canvas/asset/state payload as `draw()`.
    fn live_frame(held: Option<PaintOverride>) -> (Scene, WidgetRenderer) {
        let mut renderer = WidgetRenderer::new();
        renderer.set_paint_override(held);
        let mut scene = Scene::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut no_canvas = NoCanvasDispatch;
        renderer
            .draw_with_assets_and_canvas(
                &mut scene,
                &tree(),
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
                false,
                &AssetStore::default(),
                &context,
                &mut no_canvas,
            )
            .expect("live frame draws");
        (scene, renderer)
    }

    fn plain_frame() -> Scene {
        let mut renderer = WidgetRenderer::new();
        let mut scene = Scene::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        renderer
            .draw(
                &mut scene,
                &tree(),
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("plain frame draws");
        scene
    }

    fn clock_specs() -> [AnimationSpec; 1] {
        [AnimationSpec::ScrollProgress {
            progress: ScrollProgress::new(0.0, 24.0),
            value: DrivenValue::with_easing(24.0, 0.0, DrivenEasing::Linear),
            start_ms: 0,
            duration_ms: 120,
        }]
    }

    #[test]
    fn no_override_live_draw_matches_plain_draw() {
        let plain = plain_frame();
        assert!(!plain.encoding().draw_tags.is_empty(), "real draw ops");
        let (live, renderer) = live_frame(None);
        assert_eq!(renderer.active_paint_override(), None);
        assert_eq!(ops(&plain), ops(&live));
    }

    #[test]
    fn identity_override_is_also_the_plain_frame() {
        let plain = plain_frame();
        let (live, renderer) = live_frame(Some(PaintOverride::identity()));
        assert_eq!(
            renderer.active_paint_override(),
            Some(PaintOverride::identity())
        );
        assert_eq!(ops(&plain), ops(&live));
    }

    #[test]
    fn non_identity_override_changes_the_live_frame() {
        let plain = plain_frame();
        let (animated, _) = live_frame(Some(PaintOverride::new(-12.0, 0.5)));
        assert_ne!(ops(&plain), ops(&animated), "override must reach real ops");
        assert!(
            animated.encoding().n_clips > plain.encoding().n_clips,
            "the alpha layer must be recorded"
        );
        assert!(
            animated.encoding().path_data.len() >= plain.encoding().path_data.len(),
            "the translated subtree must retain its geometry"
        );
    }

    #[test]
    fn clock_driven_override_reaches_the_live_draw() {
        let plain = plain_frame();
        let mid = override_from_clock(FrameClock::at(60), &clock_specs());
        assert!(!mid.is_identity());
        let (animated, renderer) = live_frame(Some(mid));
        assert_eq!(renderer.active_paint_override(), Some(mid));
        assert_ne!(ops(&plain), ops(&animated));
    }

    #[test]
    fn clear_restores_the_default_frame() {
        let plain = plain_frame();
        let (_, mut renderer) = live_frame(Some(PaintOverride::new(-12.0, 0.5)));
        renderer.clear_paint_override();
        assert_eq!(renderer.active_paint_override(), None);

        let mut scene = Scene::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut no_canvas = NoCanvasDispatch;
        renderer
            .draw_with_assets_and_canvas(
                &mut scene,
                &tree(),
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
                false,
                &AssetStore::default(),
                &context,
                &mut no_canvas,
            )
            .expect("restored frame draws");
        assert_eq!(ops(&plain), ops(&scene));
    }
}
