//! Live-paint dispatch for the declarative Lottie / level-meter views.
//!
//! `crate::lottie` and `crate::level_meter` are pure slices: they evaluate
//! animation frames and meter geometry but never touch a scene. The two new
//! `ViewKind`s carry wire-safe declarations; this module is the renderer-side
//! bridge that turns a built `ViewTree` into real Vello scene operations:
//!
//! - [`ViewMedia`] is the renderer-facing payload, reusing the pure modules'
//!   own types rather than inventing a parallel model.
//! - [`ViewMedia::adapter`] is a *pure* routing decision, pinnable without a
//!   scene or a GPU.
//! - [`collect_declarative_media`] walks a built tree, so the normal draw path
//!   paints declarative media with no host code (see
//!   [`WidgetRenderer::paint_declarative_media`]).
//! - [`paint_media`] is the only place the two evaluators are called from the
//!   live paint path. Fail-closed on invalid or zero-size bounds.

use vello::{
    Scene,
    kurbo::{Affine, Circle, Rect},
    peniko::{Color, Fill},
};

use crate::level_meter::{LevelMeter, MeterBounds, MeterConfig};
use crate::lottie::LottieView;
use crate::view::{LevelMeterSpec, LottieSpec, NodePath, ViewKind, ViewNode, ViewTree};
use crate::widgets::WidgetRenderer;

/// Which pure module a declarative media view paints through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAdapter {
    /// `crate::lottie::LottieView::frame_at` -> animated shape fills.
    Lottie,
    /// `crate::level_meter::LevelMeter::geometry` / `fill_rect` / `peak_rect`.
    LevelMeter,
}

/// A parsed Lottie composition and the absolute frame to sample.
#[derive(Debug, Clone)]
pub struct LottiePaint {
    /// Parsed composition (the evaluator's own type).
    pub view: LottieView,
    /// Absolute composition frame after clamping.
    pub frame: f32,
}

/// A meter configuration plus the caller-supplied levels to paint.
#[derive(Debug, Clone)]
pub struct LevelMeterPaint {
    /// Evaluator configuration copied from the declaration.
    pub config: MeterConfig,
    /// Raw levels, padded to the channel count.
    pub levels: Vec<f32>,
    /// Monotonic clock used for peak-hold decisions.
    pub now: u64,
}

/// Renderer-facing payload attached to a node identity by the host.
#[derive(Debug, Clone)]
pub enum ViewMedia {
    /// A sampled Lottie frame.
    Lottie(LottiePaint),
    /// A level meter's painted geometry.
    LevelMeter(LevelMeterPaint),
}

impl ViewMedia {
    /// Pure "which evaluator would run" decision. Pinnable without a renderer.
    pub fn adapter(&self) -> MediaAdapter {
        match self {
            Self::Lottie(_) => MediaAdapter::Lottie,
            Self::LevelMeter(_) => MediaAdapter::LevelMeter,
        }
    }

    /// Short stable label for diagnostics and headless pins.
    pub fn kind_name(&self) -> &'static str {
        match self.adapter() {
            MediaAdapter::Lottie => "lottie",
            MediaAdapter::LevelMeter => "level_meter",
        }
    }
}

/// A single media request: the node identity that carries it and the payload.
#[derive(Debug, Clone)]
pub struct NodeMedia {
    /// Structural identity of the declaring node.
    pub target: NodePath,
    /// Payload to paint into that node's bounds.
    pub media: ViewMedia,
}

impl NodeMedia {
    /// Attach `media` to `target`.
    pub fn new(target: NodePath, media: ViewMedia) -> Self {
        Self { target, media }
    }
}

/// Parse a declaration into the evaluator's own frame model. Fail-closed: the
/// builder validates specs, but a tree deserialized from older wire data must
/// still degrade to a no-op rather than panic.
pub(crate) fn lottie_paint(spec: &LottieSpec) -> Option<LottiePaint> {
    let view = LottieView::from_json(&spec.document).ok()?;
    let frame = if let Some(frame) = spec.frame {
        view.clamp_frame(frame)
    } else {
        // `frame_at(NaN)` clamps to the in-point; `duration_frames()` is the
        // evaluator's own public window length, so progress resolves without
        // adding accessors to the pure module.
        let start = view.frame_at(f32::NAN).time;
        view.clamp_frame(start + view.duration_frames() * spec.progress.clamp(0.0, 1.0))
    };
    Some(LottiePaint { view, frame })
}

/// Build the meter payload (the evaluator constructs the real geometry once it
/// knows the node's scene-space bounds).
pub(crate) fn level_meter_paint(spec: &LevelMeterSpec) -> LevelMeterPaint {
    let live = if spec.source == crate::view::MeterSource::Live {
        crate::audio::meter_pipeline::live_audio_snapshot()
    } else {
        None
    };
    let mut levels = live
        .as_ref()
        .map(|snapshot| snapshot.levels.clone())
        .unwrap_or_else(|| spec.levels.clone());
    levels.resize(spec.channels.max(1), 0.0);
    if spec.scale == crate::view::MeterScale::Decibel {
        levels = levels
            .into_iter()
            .map(|amplitude| {
                let db = crate::widgets::audio_meter::linear_to_db(amplitude);
                crate::widgets::audio_meter::db_to_normalized(db, spec.min_db, spec.max_db)
            })
            .collect();
    }
    LevelMeterPaint {
        config: MeterConfig::new(
            spec.orientation.to_core(),
            spec.ticks,
            spec.hold_ms,
            spec.ceiling,
        ),
        levels,
        now: spec
            .now
            .or_else(|| live.as_ref().map(|snapshot| snapshot.now_ms))
            .unwrap_or(0),
    }
}

/// Collect the declarative media requests of a built view tree, in document
/// order. Pure: no scene, renderer or GPU is involved.
pub fn collect_declarative_media(tree: &ViewTree) -> Vec<NodeMedia> {
    fn walk(node: &ViewNode, requests: &mut Vec<NodeMedia>) {
        match &node.kind {
            ViewKind::Lottie { spec } => {
                if let Some(paint) = lottie_paint(spec) {
                    requests.push(NodeMedia::new(
                        node.identity.clone(),
                        ViewMedia::Lottie(paint),
                    ));
                }
            }
            ViewKind::LevelMeter { spec } => requests.push(NodeMedia::new(
                node.identity.clone(),
                ViewMedia::LevelMeter(level_meter_paint(spec)),
            )),
            _ => {}
        }
        for child in &node.children {
            walk(child, requests);
        }
    }
    let mut requests = Vec::new();
    walk(&tree.root, &mut requests);
    requests
}

/// Pure adapter decisions for the declarative media of a built tree. This is
/// a headless pin surface: it needs no scene, renderer or GUI.
pub fn declarative_media_adapters(tree: &ViewTree) -> Vec<MediaAdapter> {
    collect_declarative_media(tree)
        .iter()
        .map(|request| request.media.adapter())
        .collect()
}

fn rgba_byte(channel: f32) -> u8 {
    (channel.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn meter_rect(bounds: MeterBounds) -> Rect {
    Rect::new(
        f64::from(bounds.x),
        f64::from(bounds.y),
        f64::from(bounds.x + bounds.width),
        f64::from(bounds.y + bounds.height),
    )
}

/// Paint one sampled Lottie frame. Each active layer with a non-transparent
/// fill contributes one shape fill, positioned and tinted by the evaluator's
/// real `Transform` / `Rgba` / shape-kind values.
fn paint_lottie(scene: &mut Scene, bounds: Rect, paint: &LottiePaint) {
    let frame = paint.view.frame_at(paint.frame);
    let (composition_width, composition_height) = paint.view.size();
    let scale_x = if composition_width > 0.0 {
        bounds.width() / f64::from(composition_width)
    } else {
        1.0
    };
    let scale_y = if composition_height > 0.0 {
        bounds.height() / f64::from(composition_height)
    } else {
        1.0
    };
    for layer in &frame.layers {
        let Some(color) = layer.color else {
            continue;
        };
        let alpha = (layer.transform.opacity / 100.0).clamp(0.0, 1.0) * color.a.clamp(0.0, 1.0);
        if alpha <= 0.0 {
            continue;
        }
        let fill = Color::from_rgba8(
            rgba_byte(color.r),
            rgba_byte(color.g),
            rgba_byte(color.b),
            rgba_byte(alpha),
        );
        let x = bounds.x0 + f64::from(layer.transform.position.x) * scale_x;
        let y = bounds.y0 + f64::from(layer.transform.position.y) * scale_y;
        let width =
            (bounds.width() * 0.3 * f64::from((layer.transform.scale.x / 100.0).clamp(0.0, 8.0)))
                .max(1.0);
        let height =
            (bounds.height() * 0.3 * f64::from((layer.transform.scale.y / 100.0).clamp(0.0, 8.0)))
                .max(1.0);
        let rect = Rect::new(x, y, x + width, y + height);
        if layer.shape.as_deref() == Some("el") {
            let circle = Circle::new((x + width * 0.5, y + height * 0.5), width.min(height) * 0.5);
            scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &circle);
        } else {
            scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &rect);
        }
    }
}

/// Paint one level meter from the evaluator's real geometry: invariant channel
/// rects, scale ticks, moving fill rects and held-peak markers.
fn paint_level_meter(scene: &mut Scene, bounds: Rect, paint: &LevelMeterPaint) {
    let outer = MeterBounds::new(
        bounds.x0 as f32,
        bounds.y0 as f32,
        bounds.width() as f32,
        bounds.height() as f32,
    );
    if !outer.is_finite() {
        return;
    }
    let mut meter = LevelMeter::new(paint.config, paint.levels.len().max(1), outer);
    for (channel, &level) in paint.levels.iter().take(meter.channel_count()).enumerate() {
        meter.sample(channel, level, paint.now);
    }
    let geometry = meter.geometry();
    let track = Color::from_rgba8(42, 50, 62, 220);
    let tick = Color::from_rgba8(150, 162, 178, 180);
    let fill = Color::from_rgba8(64, 200, 140, 255);
    let peak = Color::from_rgba8(250, 222, 92, 255);

    for rect in &geometry.channel_rects {
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            track,
            None,
            &meter_rect(*rect),
        );
    }
    for line in &geometry.tick_rects {
        let rect = meter_rect(*line);
        // Tick rects are zero-thickness lines from the evaluator; give them a
        // minimum one-pixel footprint so they are actually painted.
        let visible = Rect::new(
            rect.x0,
            rect.y0,
            rect.x1.max(rect.x0 + 1.0),
            rect.y1.max(rect.y0 + 1.0),
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, tick, None, &visible);
    }
    for channel in 0..geometry.channel_rects.len() {
        let rect = meter_rect(meter.fill_rect(channel));
        if rect.width() > 0.0 && rect.height() > 0.0 {
            scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &rect);
        }
    }
    for channel in 0..geometry.channel_rects.len() {
        let rect = meter_rect(meter.peak_rect(channel));
        if rect.width() > 0.0 && rect.height() > 0.0 {
            scene.fill(Fill::NonZero, Affine::IDENTITY, peak, None, &rect);
        }
    }
}

/// Paint `media` into `scene`, confined to `bounds`. This is the only place
/// the two pure evaluators are called from the live paint path.
pub fn paint_media(scene: &mut Scene, bounds: Rect, media: &ViewMedia) {
    if !bounds.x0.is_finite()
        || !bounds.y0.is_finite()
        || !bounds.width().is_finite()
        || !bounds.height().is_finite()
        || bounds.width() <= 0.0
        || bounds.height() <= 0.0
    {
        return;
    }
    match media {
        ViewMedia::Lottie(paint) => paint_lottie(scene, bounds, paint),
        ViewMedia::LevelMeter(paint) => paint_level_meter(scene, bounds, paint),
    }
}

// --- Renderer entry points -------------------------------------------------

impl WidgetRenderer {
    /// Paint the requested media over an already-painted view tree. Requests
    /// whose target is not mounted (or has no layout this frame) are skipped.
    pub fn paint_media_overlays(&self, scene: &mut Scene, tree: &ViewTree, media: &[NodeMedia]) {
        for request in media {
            if let Some((bounds, clips, transform)) =
                self.painted_effect_media_bounds.get(&request.target)
            {
                for clip in clips {
                    let clip_rect = Rect::new(
                        f64::from(clip.x),
                        f64::from(clip.y),
                        f64::from(clip.x + clip.width),
                        f64::from(clip.y + clip.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, clip.paint_transform, &clip_rect);
                }
                if *transform == Affine::IDENTITY {
                    paint_media(scene, *bounds, &request.media);
                } else {
                    let mut sub = Scene::new();
                    paint_media(&mut sub, *bounds, &request.media);
                    scene.append(&sub, Some(*transform));
                }
                for _ in clips {
                    scene.pop_layer();
                }
                continue;
            }
            // A media node culled from this frame's paint walk has no current
            // origin/clip/transform; do not draw a stale fallback ghost.
            let _ = (tree, request);
        }
    }

    /// Paint every declarative media node of `tree` on top of an already-painted
    /// view tree. The normal draw path calls this automatically.
    pub fn paint_declarative_media(&self, scene: &mut Scene, tree: &ViewTree) {
        let media = collect_declarative_media(tree);
        self.paint_declarative_media_slice(scene, tree, &media);
    }

    pub(crate) fn paint_declarative_media_slice(
        &self,
        scene: &mut Scene,
        tree: &ViewTree,
        media: &[NodeMedia],
    ) {
        if !media.is_empty() {
            self.paint_media_overlays(scene, tree, media);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::View;
    use crate::widgets::effect_dispatch::declarative_effect_adapters;

    const LOTTIE_JSON: &str = r#"{
        "fr": 30, "ip": 0, "op": 10, "w": 100, "h": 100,
        "layers": [{
            "ty": 4, "nm": "dot", "ip": 0, "op": 10,
            "ks": {
                "p": {"a": 1, "k": [
                    {"t": 0, "s": [0, 0, 0]}, {"t": 10, "s": [100, 100, 0]}
                ]},
                "o": {"a": 1, "k": [
                    {"t": 0, "s": [0]}, {"t": 10, "s": [100]}
                ]},
                "s": {"a": 1, "k": [
                    {"t": 0, "s": [100, 100, 100]}, {"t": 10, "s": [200, 200, 100]}
                ]}
            },
            "shapes": [{"ty": "el"}, {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}}]
        }]
    }"#;

    fn bounds() -> Rect {
        Rect::new(10.0, 12.0, 110.0, 112.0)
    }

    fn lottie_media(progress: f32) -> ViewMedia {
        ViewMedia::Lottie(
            lottie_paint(&LottieSpec::new(LOTTIE_JSON).with_progress(progress))
                .expect("lottie declaration parses"),
        )
    }

    fn meter_media(levels: &[f32]) -> ViewMedia {
        ViewMedia::LevelMeter(level_meter_paint(
            &LevelMeterSpec::new(2).with_levels(levels.to_vec()),
        ))
    }

    #[test]
    fn live_meter_source_reads_the_published_audio_snapshot() {
        let mut live_spec = LevelMeterSpec::new(2);
        live_spec.source = crate::view::MeterSource::Live;
        // Static spec stays on its declared levels regardless of the snapshot.
        let block = [0.9_f32; 256];
        crate::audio::meter_pipeline::publish_audio_block(&block, 2, 48_000.0, 77);
        let live = level_meter_paint(&live_spec);
        assert_ne!(live.levels, vec![0.0, 0.0]);
        assert_eq!(live.now, 77);
        let static_paint = meter_media(&[0.25, 0.5]);
        let ViewMedia::LevelMeter(static_paint) = static_paint else {
            panic!("expected level meter media");
        };
        assert_eq!(static_paint.levels, vec![0.25, 0.5]);
        crate::audio::meter_pipeline::clear_live_audio_snapshot();
        assert_eq!(level_meter_paint(&live_spec).levels, vec![0.0, 0.0]);
    }

    #[test]
    fn adapter_decision_is_pure_and_discriminating() {
        assert_eq!(lottie_media(0.5).adapter(), MediaAdapter::Lottie);
        assert_eq!(meter_media(&[]).adapter(), MediaAdapter::LevelMeter);
        assert_eq!(lottie_media(0.5).kind_name(), "lottie");
        assert_eq!(meter_media(&[]).kind_name(), "level_meter");
    }

    /// PIN: `paint_media` emits real scene ops for both evaluators, and never
    /// emits any for a zero-size target.
    #[test]
    fn paint_media_reaches_both_evaluators() {
        for media in [lottie_media(1.0), meter_media(&[0.5, 0.9])] {
            let name = media.kind_name();
            let mut scene = Scene::new();
            assert_eq!(scene.encoding().draw_tags.len(), 0, "fresh {name} scene");
            paint_media(&mut scene, bounds(), &media);
            assert!(
                !scene.encoding().draw_tags.is_empty(),
                "{name} emitted no scene operations"
            );
        }

        let mut scene = Scene::new();
        paint_media(&mut scene, Rect::ZERO, &lottie_media(1.0));
        paint_media(&mut scene, Rect::ZERO, &meter_media(&[0.5, 0.9]));
        assert_eq!(scene.encoding().draw_tags.len(), 0);
    }

    /// PIN: malformed declarations must degrade, not panic. A channel count
    /// above the evaluator's 1024 clamp must not index past its channels, and
    /// non-finite paint bounds must emit no scene operations.
    #[test]
    fn malformed_meter_channels_and_non_finite_bounds_are_safe() {
        let spec = LevelMeterSpec::new(2000).with_levels(vec![0.5; 2000]);
        let media = ViewMedia::LevelMeter(level_meter_paint(&spec));
        let mut scene = Scene::new();
        paint_media(&mut scene, bounds(), &media);
        assert!(
            !scene.encoding().draw_tags.is_empty(),
            "a clamped oversized meter still paints"
        );

        let mut nan_scene = Scene::new();
        let nan_bounds = Rect::new(f64::NAN, 0.0, 10.0, 10.0);
        paint_media(&mut nan_scene, nan_bounds, &lottie_media(1.0));
        paint_media(&mut nan_scene, nan_bounds, &meter_media(&[0.5, 0.9]));
        assert_eq!(nan_scene.encoding().draw_tags.len(), 0);
    }

    /// PIN: the Lottie frame is genuinely sampled. The declaration's opacity
    /// track is 0 at the in-point and 100 at the out-point, so progress 0 paints
    /// nothing while progress 1 paints the evaluated layer.
    #[test]
    fn lottie_paint_depends_on_the_sampled_frame() {
        let mut start = Scene::new();
        paint_media(&mut start, bounds(), &lottie_media(0.0));
        let mut end = Scene::new();
        paint_media(&mut end, bounds(), &lottie_media(1.0));
        assert_eq!(start.encoding().draw_tags.len(), 0);
        assert_eq!(end.encoding().draw_tags.len(), 1);
    }

    /// PIN: the meter's painted value comes from the evaluator's real geometry,
    /// not a fake rectangle: zero levels add no fill ops, non-zero levels do.
    #[test]
    fn meter_paint_uses_evaluator_geometry() {
        let mut silent = Scene::new();
        paint_media(&mut silent, bounds(), &meter_media(&[0.0, 0.0]));
        let mut loud = Scene::new();
        paint_media(&mut loud, bounds(), &meter_media(&[0.8, 0.6]));
        assert!(
            loud.encoding().draw_tags.len() > silent.encoding().draw_tags.len(),
            "fills/peaks must add ops: silent={} loud={}",
            silent.encoding().draw_tags.len(),
            loud.encoding().draw_tags.len()
        );
    }

    fn declarative_tree() -> ViewTree {
        View::HStack(vec![
            View::lottie(
                LottieSpec::new(LOTTIE_JSON).with_progress(0.5),
                View::Text("animation".to_owned()),
            ),
            View::level_meter(
                LevelMeterSpec::new(2).with_levels(vec![0.4, 0.8]),
                View::Text("meter".to_owned()),
            ),
        ])
        .build()
        .expect("tree builds")
        .tree
    }

    /// PIN: real view kinds yield targeted requests in document order.
    #[test]
    fn declarative_kinds_produce_targeted_requests() {
        let tree = declarative_tree();
        let media = collect_declarative_media(&tree);
        assert_eq!(media.len(), 2);
        assert_eq!(media[0].media.adapter(), MediaAdapter::Lottie);
        assert_eq!(media[1].media.adapter(), MediaAdapter::LevelMeter);
        assert_eq!(
            declarative_media_adapters(&tree),
            vec![MediaAdapter::Lottie, MediaAdapter::LevelMeter]
        );
        // Painting an unrelated effect in the same tree must not be confused
        // with the media declarations.
        assert!(declarative_effect_adapters(&tree).is_empty());
    }

    /// PIN: the automatic draw hook paints both kinds without any host media
    /// requests, adding scene ops over a plain tree.
    #[test]
    fn declarative_media_paint_without_host_requests() {
        use crate::state::StateContext;
        use crate::theme::Theme;

        let tree = declarative_tree();
        let mut renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut scene = Scene::new();
        renderer
            .draw(
                &mut scene,
                &tree,
                crate::app::Viewport {
                    width: 480,
                    height: 320,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("frame draws");
        let mut plain = Scene::new();
        let mut plain_states = context.view_state_store();
        renderer
            .draw(
                &mut plain,
                &View::HStack(vec![
                    View::Text("animation".to_owned()),
                    View::Text("meter".to_owned()),
                ])
                .build()
                .expect("builds")
                .tree,
                crate::app::Viewport {
                    width: 480,
                    height: 320,
                },
                &mut plain_states,
                &Theme::light(),
                1.0,
            )
            .expect("plain frame draws");
        assert!(
            scene.encoding().draw_tags.len() > plain.encoding().draw_tags.len(),
            "declarative media must add scene ops: plain={} media={}",
            plain.encoding().draw_tags.len(),
            scene.encoding().draw_tags.len()
        );
    }

    #[test]
    fn decibel_meter_scale_maps_amplitude_through_audio_meter() {
        let spec = LevelMeterSpec::new(1)
            .with_levels(vec![0.1, 0.0])
            .with_decibel_scale(-60.0, 0.0);
        let paint = level_meter_paint(&spec);
        assert_eq!(paint.levels.len(), 1);
        let expected = 1.0 + 20.0 * 0.1_f32.log10() / 60.0;
        assert!(
            (paint.levels[0] - expected).abs() < 1e-4,
            "0.1 amplitude maps to {expected}, got {}",
            paint.levels[0]
        );
        assert!((paint.levels[0] - 2.0 / 3.0).abs() < 1e-4);
    }
}
