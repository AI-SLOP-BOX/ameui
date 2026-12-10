//! Auto-driver for the REQ-363 hero flight layer.
//!
//! The pure model in `crate::hero_transition` can match shared-element ids and
//! paint interpolated frames, but until now nothing fed it from a live frame.
//! This module closes that gap without a host call: the renderer's paint walk
//! publishes the current tree's marker geometry into a [`HeroScene`], diffs it
//! against the previous frame's snapshot, and paints the resulting flight
//! frames into the scene *after* the widget children (so the flight is above
//! every scene layer). Trees without markers are a strict no-op.
//!
//! Only std + the renderer's existing layout/clock are used; the decision
//! itself is the pinnable [`crate::hero_transition::driver_decides_flights`].

use crate::{
    hero_transition::{
        self, FlightPhase, HeroColor, HeroFlight, HeroLayer, HeroRect, HeroScene, HeroSnapshot,
    },
    layout::LayoutTree,
    view::ViewNode,
    wasm_time::Instant,
};
use vello::Scene;

use super::WidgetRenderer;

/// Default flight length. Short enough to read as a handoff, long enough that
/// a 60fps host paints several interpolated frames.
pub(crate) const HERO_FLIGHT_DURATION_MS: u64 = 180;

/// Flight colour of the lifted layer. The marker records geometry only, so the
/// overlay uses the theme-neutral white fill; geometry and radius are real.
const HERO_FLIGHT_COLOR: HeroColor = HeroColor::WHITE;
const HERO_FLIGHT_RADIUS: f32 = 8.0;

/// Renderer-owned state for the hero auto-driver.
pub(crate) struct HeroDriverState {
    /// Source-tagged snapshot of the last painted frame.
    previous: Option<HeroScene>,
    /// Flights created by the last tree diff, in match order.
    flights: Vec<HeroFlight>,
    last_tick: Option<Instant>,
    duration_ms: u64,
}

impl Default for HeroDriverState {
    fn default() -> Self {
        Self {
            previous: None,
            flights: Vec::new(),
            last_tick: None,
            duration_ms: HERO_FLIGHT_DURATION_MS,
        }
    }
}

impl HeroDriverState {
    /// Diff `current` against the previous frame, advance every active flight
    /// by the elapsed frame delta and return the frames that must be painted.
    /// Settled flights are dropped after their last painted frame.
    fn tick(&mut self, current: &HeroScene, now: Instant) -> Vec<hero_transition::HeroFrame> {
        let dt_ms = self.last_tick.map_or(0, |previous| {
            now.saturating_duration_since(previous).as_millis() as u64
        });
        self.last_tick = Some(now);

        if let Some(previous) = self.previous.as_ref() {
            for flight in
                hero_transition::driver_decides_flights(previous, current, self.duration_ms)
            {
                let id = flight.id().clone();
                // Keep one flight per id: a still-moving element must not be
                // re-lifted on every frame of the same transition.
                if self.flights.iter().any(|active| *active.id() == id) {
                    continue;
                }
                // A marker that did not move has nothing to interpolate.
                let unchanged = previous
                    .get(&id)
                    .zip(current.get(&id))
                    .is_some_and(|(from, to)| from.rect == to.rect);
                if unchanged {
                    continue;
                }
                self.flights.push(flight);
            }
        }
        self.previous = Some(current.clone());

        let mut frames = Vec::with_capacity(self.flights.len());
        self.flights.retain_mut(|flight| {
            let frame = flight.update(dt_ms);
            let flying = flight.phase() == FlightPhase::Flying;
            if flying {
                frames.push(frame);
            }
            flying
        });
        frames
    }

    fn has_active(&self) -> bool {
        !self.flights.is_empty()
    }
}

impl WidgetRenderer {
    /// Auto-drive and paint the hero flight layer for one painted frame.
    ///
    /// The caller (the renderer's paint walk) invokes this *after* its children
    /// have been recorded into `scene`, so a flight frame composites above the
    /// normal scene and above every clip/branch. `root` is the tree root being
    /// painted and `layout` is the freshly computed layout for this frame;
    /// `(origin_x, origin_y)` is the paint origin of that root.
    ///
    /// No shared-element markers and no active flights means this does not
    /// touch `scene` at all — output is byte-for-byte identical to a frame
    /// without the driver.
    pub(crate) fn drive_hero_flights(
        &mut self,
        scene: &mut Scene,
        root: &ViewNode,
        layout: &LayoutTree,
        origin_x: f32,
        origin_y: f32,
    ) {
        // Source tags let one snapshot serve as the previous frame's source;
        // `driver_decides_flights` retags the current frame as destination.
        let current = hero_transition::hero_scene_from_node(root, |node, _key| {
            let layout_node = *self.layout_nodes.get(&node.id)?;
            let bounds = layout.layout(layout_node).ok()?;
            let x = origin_x + bounds.location.x;
            let y = origin_y + bounds.location.y;
            let w = bounds.size.width;
            let h = bounds.size.height;
            if !x.is_finite()
                || !y.is_finite()
                || !w.is_finite()
                || !h.is_finite()
                || w <= 0.0
                || h <= 0.0
            {
                return None;
            }
            Some(HeroSnapshot::source(
                HeroRect::new(x, y, w, h),
                HERO_FLIGHT_RADIUS,
                HERO_FLIGHT_COLOR,
                HeroLayer::Scene(0),
                0,
            ))
        });

        let frames = {
            let now = self.animation_now();
            self.hero_driver.tick(&current, now)
        };
        if self.hero_flights_active() {
            // Keep the host's redraw loop alive until the handoff settles.
            self.followup_redraw_requested = true;
            // `active_animated_images` is the renderer's generic "keep
            // repainting" flag (see `has_active_animations`). Lighting it here
            // prevents the scene-cache fast path from replaying a frozen
            // mid-flight frame while no image happens to be animating.
            self.active_animated_images = true;
        }
        if !frames.is_empty() {
            hero_transition::paint_flight_frames(scene, &frames);
        }
    }

    /// Whether a hero flight is currently in progress. `drive_hero_flights`
    /// uses this to keep the generic animation flag lit, so the scene-cache
    /// fast path cannot freeze a mid-flight frame; hosts can also use it to
    /// decide about redraw scheduling.
    pub(crate) fn hero_flights_active(&self) -> bool {
        self.hero_driver.has_active()
    }

    /// Number of currently active flights (headless pin / diagnostics).
    #[cfg(test)]
    pub(crate) fn hero_flight_count(&self) -> usize {
        self.hero_driver.flights.len()
    }

    /// Expose the last captured scene for headless assertions.
    #[cfg(test)]
    pub(crate) fn hero_previous_scene(&self) -> Option<&HeroScene> {
        self.hero_driver.previous.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Viewport, hero_transition::HeroId, state::StateContext, theme::Theme, view::ViewTree,
        widgets::WidgetRenderer,
    };

    fn compile(key: Option<&str>) -> ViewTree {
        let shared = key.map_or_else(String::new, |key| format!(".shared_element(\"{key}\")"));
        let source = format!(
            r#"
app HeroDriverTest {{
  window {{ title: "hero" size: 400, 300 min_size: 240, 160 }}
  view {{
    Card {{ Text("hero") }}{shared}
  }}
}}
"#
        );
        let runtime = crate::lang::compile("hero_driver_test.ame", &source).expect("compiles");
        runtime.view_tree().expect("lowers")
    }

    fn laid_out(tree: &ViewTree) -> (WidgetRenderer, crate::layout::LayoutTree) {
        let mut renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut scene = Scene::new();
        renderer
            .draw_with_assets(
                &mut scene,
                tree,
                Viewport {
                    width: 400,
                    height: 300,
                },
                &mut states,
                &Theme::default(),
                1.0,
                false,
                &crate::asset::AssetStore::default(),
                &context,
            )
            .expect("draws");
        let layout = std::mem::take(&mut renderer.layout_tree);
        // The real paint walk already drove the layer once; reset it so each
        // pin below controls the frame-to-frame diff explicitly.
        renderer.hero_driver = HeroDriverState::default();
        (renderer, layout)
    }

    #[test]
    fn unmarked_tree_is_a_strict_no_op() {
        let tree = compile(None);
        let (mut renderer, layout) = laid_out(&tree);
        let mut first = Scene::new();
        renderer.drive_hero_flights(&mut first, &tree.root, &layout, 0.0, 0.0);
        assert_eq!(renderer.hero_flight_count(), 0);
        let mut second = Scene::new();
        renderer.drive_hero_flights(&mut second, &tree.root, &layout, 90.0, 70.0);
        assert_eq!(renderer.hero_flight_count(), 0);
        assert!(second.encoding().draw_tags.is_empty());
        assert!(
            renderer
                .hero_previous_scene()
                .is_some_and(HeroScene::is_empty)
        );
    }

    #[test]
    fn matched_shared_element_creates_a_real_flight() {
        let tree = compile(Some("driver_key"));
        let (mut renderer, layout) = laid_out(&tree);
        let mut first = Scene::new();
        renderer.drive_hero_flights(&mut first, &tree.root, &layout, 0.0, 0.0);
        assert_eq!(renderer.hero_flight_count(), 0);
        assert!(
            renderer
                .hero_previous_scene()
                .is_some_and(|scene| scene.get(&HeroId::new("driver_key")).is_some())
        );

        // The same shared id at a new paint origin is a matched transition:
        // previous geometry -> current geometry, with no host call.
        let mut second = Scene::new();
        renderer.drive_hero_flights(&mut second, &tree.root, &layout, 120.0, 80.0);
        assert_eq!(renderer.hero_flight_count(), 1);
        assert!(renderer.hero_flights_active());
        assert!(!second.encoding().draw_tags.is_empty());
    }

    #[test]
    fn frames_paint_real_scene_ops_and_advance_with_the_clock() {
        let tree = compile(Some("clock_key"));
        let (mut renderer, layout) = laid_out(&tree);
        let base = Instant::now();
        renderer.set_animation_time_override(Some(base));
        let mut first = Scene::new();
        renderer.drive_hero_flights(&mut first, &tree.root, &layout, 0.0, 0.0);

        let mut second = Scene::new();
        renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(40)));
        renderer.drive_hero_flights(&mut second, &tree.root, &layout, 100.0, 40.0);
        assert_eq!(renderer.hero_flight_count(), 1);
        let before = second.encoding().draw_tags.len();
        assert!(before > 0, "flight produced Vello draw ops");

        let mut third = Scene::new();
        renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(120)));
        renderer.drive_hero_flights(&mut third, &tree.root, &layout, 100.0, 40.0);
        assert!(!third.encoding().draw_tags.is_empty());
        assert!(renderer.hero_flight_count() > 0, "still flying at 120ms");

        let mut fourth = Scene::new();
        renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(240)));
        renderer.drive_hero_flights(&mut fourth, &tree.root, &layout, 100.0, 40.0);
        assert_eq!(renderer.hero_flight_count(), 0, "settled after duration");
        assert!(
            fourth.encoding().draw_tags.is_empty(),
            "no settled frames painted"
        );
        assert!(!renderer.hero_flights_active());
    }
}
