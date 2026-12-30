//! Renderer-side bridge from caller-clocked animation values to paint output.
//!
//! `frame_animation_bridge` samples `NumberRoll` / `PressScale` /
//! `ScrollProgress` at a caller-supplied [`FrameClock`], and `fluid_reflow`
//! computes paint-only text deltas from a stable cluster plan. Both yield
//! plain numbers; this module turns those numbers into a [`PaintOverride`]
//! that the renderer host API (see `widgets::draw_pipeline`) can apply to a
//! painted subtree as a relative Y shift and/or an alpha multiplier.
//!
//! The override is *presentation only*: layout boxes, wrapping decisions and
//! hit bounds are never changed. That is what lets a host glide a settled
//! layout into place (or fade it in) while the tree itself already reflects
//! the final state.
//!
//! Everything here is pure and clock-free in the sense that no wall clock is
//! read: the caller owns the [`FrameClock`] and the [`AnimationSpec`]s, so the
//! same inputs always produce the same override on native, wasm and in tests.
//! Arithmetic is finite-safe so a hostile sample cannot poison a paint value
//! with `NaN`/`inf`.
//!
//! Residual: this module only computes the override; the host must call the
//! renderer API each frame and drive the clock from its event loop. Automatic
//! clock/event-loop hookup and per-node (subtree) targeting remain host work.
#![forbid(unsafe_code)]

use crate::fluid_reflow::{ClusterKey, ReflowPlan};
use crate::frame_animation_bridge::{
    AnimationSpec, FrameClock, SampledValue, SampledValues, sample_animations,
};

use super::reflow_paint;
use super::{Scene, Theme, ViewStateStore, ViewTree, Viewport, WidgetRenderer};

/// Alpha used at a scroll-driven sample's rest progress (`0.0`). It rises
/// linearly to `1.0` at the target progress, so a settled frame is identical
/// to an unmodified draw.
pub const REST_ALPHA: f32 = 0.5;

/// A paint-only presentation override for a drawn subtree.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintOverride {
    /// Relative vertical shift in logical pixels, applied after layout.
    pub dy: f32,
    /// Multiplicative alpha, clamped to `0.0..=1.0`.
    pub alpha: f32,
}

impl PaintOverride {
    /// An explicit override. Call [`Self::sanitized`] before painting if the
    /// values come from an untrusted source.
    pub const fn new(dy: f32, alpha: f32) -> Self {
        Self { dy, alpha }
    }

    /// No visual change at all.
    pub const fn identity() -> Self {
        Self {
            dy: 0.0,
            alpha: 1.0,
        }
    }

    /// Replace non-finite values with their neutral equivalents and clamp
    /// alpha. A paint value is always usable by the renderer after this.
    pub fn sanitized(self) -> Self {
        let dy = if self.dy.is_finite() { self.dy } else { 0.0 };
        let alpha = if self.alpha.is_finite() {
            self.alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        Self { dy, alpha }
    }

    /// Whether this override can be skipped (no layer, no transform needed).
    pub fn is_identity(self) -> bool {
        self.dy.abs() <= 1.0e-6 && (self.alpha - 1.0).abs() <= 1.0e-6
    }
}

/// Map one sampled frame to a paint override.
///
/// The first scroll-driven spec drives both channels: its painted value
/// becomes a negated Y delta (a value settling at `0` lands the subtree back
/// on its layout slot), and its normalized progress eases alpha from
/// [`REST_ALPHA`] up to `1.0`. Frames with no scroll spec are the identity, so
/// a host that samples only text/transform utilities still draws normally.
pub fn override_from_samples(samples: &SampledValues) -> PaintOverride {
    let (dy, progress) = samples
        .samples
        .iter()
        .find_map(|sample| match sample {
            SampledValue::Scroll {
                value, progress, ..
            } => Some((-*value, *progress)),
            _ => None,
        })
        .unwrap_or((0.0, 1.0));
    PaintOverride::new(dy, REST_ALPHA + (1.0 - REST_ALPHA) * progress).sanitized()
}

/// Convenience: sample `specs` at `clock`, then map the frame to an override.
/// Identical `(clock, specs)` inputs give identical overrides.
pub fn override_from_clock(clock: FrameClock, specs: &[AnimationSpec]) -> PaintOverride {
    override_from_samples(&sample_animations(clock, specs))
}

/// Map a `fluid_reflow` cluster's paint delta at normalized time `t` to an
/// override. Alpha stays at identity: reflow moves glyphs, it does not fade
/// them. An unmatched key contributes no movement.
pub fn override_from_reflow(plan: &ReflowPlan, key: &ClusterKey, t: f32) -> PaintOverride {
    let dy = reflow_paint::paint_y_offset(plan, key, t).unwrap_or(0.0);
    PaintOverride::new(dy, 1.0).sanitized()
}

/// Renderer host API: paint the view tree with a presentation-only override
/// — a relative Y shift and/or an alpha multiplier — applied around the
/// whole painted subtree without touching layout or hit bounds.
///
/// This is the renderer-side hook that lets caller-clocked animation values
/// actually change Vello output. The override wraps the scene produced by the
/// normal draw pass, so every primitive (text, shapes, canvases) moves and
/// fades together. An identity override takes the ordinary draw path, making
/// its output pixel-identical to `WidgetRenderer::draw`.
impl WidgetRenderer {
    /// Install (or replace) the presentation override used by the *live* draw
    /// path ([`WidgetRenderer::draw_with_assets_and_canvas`] and every wrapper
    /// that funnels into it, including the window's central frame draw).
    ///
    /// A host that owns an animation clock calls this once per frame with the
    /// result of [`override_from_clock`] or [`override_from_reflow`]. `None`
    /// (and an identity override) keeps the ordinary, unchanged rendering.
    pub fn set_paint_override(&mut self, paint_override: Option<PaintOverride>) {
        self.active_paint_override = paint_override.map(PaintOverride::sanitized);
    }

    /// Drop the renderer-held override, restoring the default draw path.
    pub fn clear_paint_override(&mut self) {
        self.active_paint_override = None;
    }

    /// The override currently held by the renderer, if any.
    pub fn active_paint_override(&self) -> Option<PaintOverride> {
        self.active_paint_override
    }

    /// Install a `fluid_reflow` plan applied automatically during the normal
    /// paint walk: each text leaf whose final text matches a matched cluster
    /// receives a paint-only Y shift. Layout boxes stay untouched.
    pub fn set_text_reflow(&mut self, plan: ReflowPlan, t: f32) {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        self.text_reflow = Some((plan, t));
    }

    /// Drop the active per-text reflow plan.
    pub fn clear_text_reflow(&mut self) {
        self.text_reflow = None;
    }

    pub(super) fn text_reflow_shift(&self, node: &crate::view::ViewNode) -> f32 {
        let Some((plan, t)) = self.text_reflow.as_ref() else {
            return 0.0;
        };
        let text = match &node.kind {
            crate::view::ViewKind::Text(text)
            | crate::view::ViewKind::SelectableText(text)
            | crate::view::ViewKind::Title(text)
            | crate::view::ViewKind::Caption(text)
            | crate::view::ViewKind::TextSized { text, .. }
            | crate::view::ViewKind::TextWeighted { text, .. } => text.as_str(),
            _ => return 0.0,
        };
        reflow_paint::text_paint_y_offset(plan, text, *t)
    }

    /// Host entry point driven by a caller-supplied [`FrameClock`]: sample
    /// `specs` at `clock`, map the frame to a paint override, then draw. No
    /// wall clock is read, so a host can reproduce a frame by passing the
    /// same clock again (what the offscreen measurement pin relies on).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_frame_clock(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        clock: FrameClock,
        specs: &[AnimationSpec],
    ) -> Result<SampledValues, String> {
        let sampled = sample_animations(clock, specs);
        let paint_override = override_from_samples(&sampled);
        self.draw_with_paint_override(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            paint_override,
        )?;
        Ok(sampled)
    }

    /// Same host hook, driven by a `fluid_reflow` plan at normalized time
    /// `t`: the matched cluster's interpolated Y delta becomes a paint-only
    /// subtree shift around the already-final layout.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_with_reflow_paint(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
        theme: &Theme,
        scale_factor: f32,
        plan: &ReflowPlan,
        key: &ClusterKey,
        t: f32,
    ) -> Result<(), String> {
        let paint_override = override_from_reflow(plan, key, t);
        self.draw_with_paint_override(
            scene,
            tree,
            viewport,
            states,
            theme,
            scale_factor,
            paint_override,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scroll_driven::{DrivenEasing, DrivenValue, ScrollProgress};
    use crate::state::StateContext;
    use crate::view::View;

    fn specs() -> [AnimationSpec; 1] {
        [AnimationSpec::ScrollProgress {
            progress: ScrollProgress::new(0.0, 24.0),
            value: DrivenValue::with_easing(24.0, 0.0, DrivenEasing::Linear),
            start_ms: 0,
            duration_ms: 120,
        }]
    }

    #[test]
    fn override_tracks_the_clock_and_settles_to_identity() {
        let early = override_from_clock(FrameClock::at(0), &specs());
        let mid = override_from_clock(FrameClock::at(60), &specs());
        let settled = override_from_clock(FrameClock::at(120), &specs());
        assert_eq!(early, PaintOverride::new(-24.0, REST_ALPHA));
        assert_eq!(mid, PaintOverride::new(-12.0, 0.75));
        assert_eq!(settled, PaintOverride::identity());
        assert!(settled.is_identity());
        assert!(!early.is_identity());
        // Deterministic: re-sampling the same clock cannot drift.
        assert_eq!(mid, override_from_clock(FrameClock::at(60), &specs()));
    }

    #[test]
    fn override_sanitizes_hostile_values() {
        assert_eq!(
            PaintOverride::new(f32::NAN, f32::INFINITY).sanitized(),
            PaintOverride::identity()
        );
        assert_eq!(
            PaintOverride::new(4.0, -3.0).sanitized(),
            PaintOverride::new(4.0, 0.0)
        );
        assert_eq!(
            PaintOverride::new(4.0, 9.0).sanitized(),
            PaintOverride::new(4.0, 1.0)
        );
        assert_eq!(
            override_from_samples(&SampledValues::default()),
            PaintOverride::identity()
        );
    }

    #[test]
    fn reflow_override_is_zero_at_the_settled_endpoint() {
        use crate::fluid_reflow::{Cluster, Point, RunId, match_clusters};
        let key = ClusterKey::new(RunId::inline(0), 0, "probe");
        let plan = match_clusters(
            &[Cluster::new(key.clone(), Point::new(0.0, 96.0))],
            &[Cluster::new(key.clone(), Point::new(0.0, 48.0))],
        );
        assert_eq!(
            override_from_reflow(&plan, &key, 0.0),
            PaintOverride::new(48.0, 1.0)
        );
        assert_eq!(
            override_from_reflow(&plan, &key, 0.5),
            PaintOverride::new(24.0, 1.0)
        );
        assert!(override_from_reflow(&plan, &key, 1.0).is_identity());
    }

    fn sample_tree() -> ViewTree {
        View::Card(vec![View::Text("animated".to_owned())])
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

    fn plain_ops() -> (Vec<u32>, u32, u32) {
        let mut renderer = WidgetRenderer::new();
        let mut scene = Scene::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        renderer
            .draw(
                &mut scene,
                &sample_tree(),
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("plain frame draws");
        let e = scene.encoding();
        (e.path_data.clone(), e.n_clips, e.n_paths)
    }

    fn clock_ops() -> (Vec<u32>, u32, u32) {
        let mut renderer = WidgetRenderer::new();
        let mut scene = Scene::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        renderer
            .draw_with_frame_clock(
                &mut scene,
                &sample_tree(),
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
                FrameClock::at(60),
                &specs(),
            )
            .expect("clocked frame draws");
        let e = scene.encoding();
        (e.path_data.clone(), e.n_clips, e.n_paths)
    }

    /// PIN: the clocked host API reaches real Vello ops — this was the dead
    /// entry point before the live draw path consulted a renderer-held
    /// override.
    #[test]
    fn frame_clock_entry_point_changes_a_real_frame() {
        assert!(!plain_ops().0.is_empty());
        assert_ne!(plain_ops(), clock_ops());
    }

    fn scene_with_optional_reflow(plan: Option<ReflowPlan>) -> Scene {
        let mut renderer = WidgetRenderer::new();
        if let Some(plan) = plan {
            renderer.set_text_reflow(plan, 0.5);
        }
        let mut scene = Scene::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        renderer
            .draw(
                &mut scene,
                &sample_tree(),
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("frame draws");
        scene
    }

    fn full_ops(scene: &Scene) -> impl PartialEq + std::fmt::Debug {
        let e = scene.encoding();
        (
            e.path_data.clone(),
            e.transforms.clone(),
            e.n_clips,
            e.n_paths,
        )
    }

    /// PIN: a host-installed reflow plan reaches the ordinary paint walk and
    /// shifts matching text without touching the one-shot override path.
    #[test]
    fn automatic_text_reflow_changes_a_real_frame() {
        use crate::fluid_reflow::{Cluster, Point, RunId, match_clusters};
        let key = ClusterKey::new(RunId::inline(0), 0, "animated");
        let plan = match_clusters(
            &[Cluster::new(key.clone(), Point::new(0.0, 96.0))],
            &[Cluster::new(key, Point::new(0.0, 48.0))],
        );
        let plain = scene_with_optional_reflow(None);
        let automatic = scene_with_optional_reflow(Some(plan));
        assert_ne!(full_ops(&plain), full_ops(&automatic));
        let mut renderer = WidgetRenderer::new();
        renderer.set_text_reflow(Default::default(), 0.5);
        assert!(renderer.text_reflow.is_some());
        renderer.clear_text_reflow();
        assert!(renderer.text_reflow.is_none());
    }

    /// A one-shot explicit draw suspends the renderer-held override, so an
    /// in-flight animation can never be baked into the scene twice.
    #[test]
    fn explicit_override_does_not_double_apply_a_held_override() {
        let mut renderer = WidgetRenderer::new();
        renderer.set_paint_override(Some(PaintOverride::new(-12.0, 0.5)));
        let mut scene = Scene::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        renderer
            .draw_with_paint_override(
                &mut scene,
                &sample_tree(),
                viewport(),
                &mut states,
                &Theme::light(),
                1.0,
                PaintOverride::identity(),
            )
            .expect("explicit frame draws");
        let e = scene.encoding();
        assert_eq!((e.path_data.clone(), e.n_clips, e.n_paths), plain_ops());
        assert_eq!(
            renderer.active_paint_override(),
            Some(PaintOverride::new(-12.0, 0.5))
        );
    }
}

#[cfg(test)]
mod text_reflow_time_tests {
    use super::*;
    use crate::fluid_reflow::{Cluster, Point, RunId, match_clusters};

    #[test]
    fn non_finite_reflow_time_uses_fluid_reflow_endpoint_rules() {
        let key = ClusterKey::new(RunId::inline(0), 0, "animated");
        let plan = match_clusters(
            &[Cluster::new(key.clone(), Point::new(0.0, 96.0))],
            &[Cluster::new(key, Point::new(0.0, 48.0))],
        );
        let tree = crate::view::View::Card(vec![crate::view::View::Text(
            "animated".to_owned(),
        )])
        .build()
        .expect("tree builds")
        .tree;
        let text_node = &tree.root.children[0];
        let mut renderer = WidgetRenderer::new();
        renderer.set_text_reflow(plan, f32::NAN);
        assert_eq!(renderer.text_reflow_shift(text_node), 48.0);
        renderer.set_text_reflow(
            match_clusters(
                &[Cluster::new(
                    ClusterKey::new(RunId::inline(0), 0, "animated"),
                    Point::new(0.0, 96.0),
                )],
                &[Cluster::new(
                    ClusterKey::new(RunId::inline(0), 0, "animated"),
                    Point::new(0.0, 48.0),
                )],
            ),
            f32::NEG_INFINITY,
        );
        assert_eq!(renderer.text_reflow_shift(text_node), 48.0);
    }
}
