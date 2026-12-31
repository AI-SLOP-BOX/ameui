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
const HERO_FLIGHT_RADIUS: f32 = 8.0;
fn extract_hero_color_and_radius(node: &ViewNode, theme: &crate::Theme) -> (HeroColor, f32) {
    let mut radius = HERO_FLIGHT_RADIUS;
    let fallback = theme.surface.to_rgba8();
    let mut color = HeroColor::new(
        f32::from(fallback.r) / 255.0,
        f32::from(fallback.g) / 255.0,
        f32::from(fallback.b) / 255.0,
        f32::from(fallback.a) / 255.0,
    );
    let mut stack = vec![node];
    while let Some(current) = stack.pop() {
        match &current.kind {
            crate::view::ViewKind::CardStyled {
                background_color: Some(hex),
                radius: card_radius,
                ..
            } => {
                if let Some(stripped) = hex.trim().strip_prefix('#')
                    && stripped.len() == 6
                    && stripped.is_ascii()
                    && let (Ok(r), Ok(g), Ok(b)) = (
                        u8::from_str_radix(&stripped[0..2], 16),
                        u8::from_str_radix(&stripped[2..4], 16),
                        u8::from_str_radix(&stripped[4..6], 16),
                    )
                {
                    color = HeroColor::new(
                        f32::from(r) / 255.0,
                        f32::from(g) / 255.0,
                        f32::from(b) / 255.0,
                        1.0,
                    );
                }
                if let Some(cr) = card_radius {
                    radius = *cr as f32;
                }
                break;
            }
            crate::view::ViewKind::CardStyled {
                radius: Some(cr), ..
            } => {
                radius = *cr as f32;
            }
            _ => {}
        }
        for child in current.children.iter().rev() {
            stack.push(child);
        }
    }
    (color, radius)
}

/// One active flight paired with its monotonic start timestamp so elapsed
/// time never accumulates millisecond truncation across frames.
struct ActiveFlight {
    flight: HeroFlight,
    started: Instant,
    destination_rect: HeroRect,
    last_elapsed_ms: u64,
}

/// Renderer-owned state for the hero auto-driver.
pub(crate) struct HeroDriverState {
    /// Source-tagged snapshot of the last painted frame.
    previous: Option<HeroScene>,
    /// Active flights with per-flight monotonic timestamps, in match order.
    flights: Vec<ActiveFlight>,
    duration_ms: u64,
}

impl Default for HeroDriverState {
    fn default() -> Self {
        Self {
            previous: None,
            flights: Vec::new(),
            duration_ms: HERO_FLIGHT_DURATION_MS,
        }
    }
}

impl HeroDriverState {
    /// Clear active flights (for example when `reduced_motion` turns on) while
    /// updating `previous` to `current` so re-enabling motion later does not
    /// trigger a stale flight across the suppressed interval.
    fn clear_for_reduced_motion(&mut self, current: HeroScene) {
        self.flights.clear();
        self.previous = Some(current);
    }

    /// Diff `current` against the previous frame, advance existing flights by
    /// their monotonic elapsed time, retarget or cancel active flights when
    /// their destination moves or disappears, and start new flights at `now`
    /// with zero elapsed time.
    fn tick(&mut self, current: &HeroScene, now: Instant) -> Vec<hero_transition::HeroFrame> {
        let mut frames = Vec::with_capacity(self.flights.len());

        // 1. Advance existing flights first using each flight's own monotonic
        //    clock, canceling flights whose target disappeared and retargeting
        //    from the sampled visual frame if the destination rect changed.
        self.flights.retain_mut(|active| {
            let elapsed_ms = now.saturating_duration_since(active.started).as_millis() as u64;
            let delta_ms = elapsed_ms.saturating_sub(active.last_elapsed_ms);
            active.last_elapsed_ms = elapsed_ms;

            let id = active.flight.id().clone();
            let Some(dest_snapshot) = current.get(&id) else {
                // Destination removed mid-flight: cancel immediately.
                return false;
            };

            let visual = active.flight.update(delta_ms);
            if active.flight.phase() != FlightPhase::Flying {
                return false;
            }

            if dest_snapshot.rect != active.destination_rect {
                // Destination moved mid-flight (e.g., A -> B -> A): retarget
                // from the current sampled visual state starting at `now`.
                let source = HeroSnapshot::source(
                    visual.rect,
                    visual.radius,
                    visual.color,
                    HeroLayer::Scene(0),
                    0,
                );
                let destination = HeroSnapshot::destination(
                    dest_snapshot.rect,
                    dest_snapshot.radius,
                    dest_snapshot.color,
                    HeroLayer::Scene(0),
                    0,
                );
                if let Ok(retargeted) = HeroFlight::begin(id, source, destination, self.duration_ms)
                {
                    active.flight = retargeted;
                    active.started = now;
                    active.destination_rect = dest_snapshot.rect;
                    active.last_elapsed_ms = 0;
                    frames.push(active.flight.frame());
                    return true;
                }
                return false;
            }

            frames.push(visual);
            true
        });

        // 2. Start newly matched flights at transition time `now` with zero
        //    elapsed time so idle intervals before the transition never jump
        //    or skip the new flight.
        if let Some(previous) = self.previous.as_ref() {
            for mut flight in
                hero_transition::driver_decides_flights(previous, current, self.duration_ms)
            {
                let id = flight.id().clone();
                if self.flights.iter().any(|active| *active.flight.id() == id) {
                    continue;
                }
                let Some(dest_snapshot) = current.get(&id) else {
                    continue;
                };
                // A marker that did not move has nothing to interpolate.
                let unchanged = previous
                    .get(&id)
                    .is_some_and(|from| from.rect == dest_snapshot.rect);
                if unchanged {
                    continue;
                }
                let frame = flight.update(0);
                if flight.phase() == FlightPhase::Flying {
                    frames.push(frame);
                    self.flights.push(ActiveFlight {
                        flight,
                        started: now,
                        destination_rect: dest_snapshot.rect,
                        last_elapsed_ms: 0,
                    });
                }
            }
        }
        self.previous = Some(current.clone());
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
            let (color, radius) = extract_hero_color_and_radius(node, &self.theme);
            Some(HeroSnapshot::source(
                HeroRect::new(x, y, w, h),
                radius,
                color,
                HeroLayer::Scene(0),
                0,
            ))
        });

        if self.reduced_motion {
            self.hero_driver.clear_for_reduced_motion(current);
            return;
        }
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

    #[test]
    fn long_idle_before_transition_still_starts_new_flight_at_zero_elapsed() {
        let tree = compile(Some("idle_key"));
        let (mut renderer, layout) = laid_out(&tree);
        let base = Instant::now();
        renderer.set_animation_time_override(Some(base));
        let mut first = Scene::new();
        renderer.drive_hero_flights(&mut first, &tree.root, &layout, 0.0, 0.0);

        // Wait far longer than HERO_FLIGHT_DURATION_MS before the transition.
        let transition_at = base + std::time::Duration::from_millis(2_000);
        renderer.set_animation_time_override(Some(transition_at));
        let mut second = Scene::new();
        renderer.drive_hero_flights(&mut second, &tree.root, &layout, 120.0, 60.0);
        assert_eq!(renderer.hero_flight_count(), 1);
        assert!(renderer.hero_flights_active());
        assert!(!second.encoding().draw_tags.is_empty());

        // Still active 90ms after the actual transition start.
        renderer.set_animation_time_override(Some(
            transition_at + std::time::Duration::from_millis(90),
        ));
        let mut third = Scene::new();
        renderer.drive_hero_flights(&mut third, &tree.root, &layout, 120.0, 60.0);
        assert_eq!(renderer.hero_flight_count(), 1);
    }

    #[test]
    fn mid_flight_retarget_and_removal_cancel_cleanly() {
        let tree = compile(Some("retarget_key"));
        let (mut renderer, layout) = laid_out(&tree);
        let base = Instant::now();
        renderer.set_animation_time_override(Some(base));
        let mut first = Scene::new();
        renderer.drive_hero_flights(&mut first, &tree.root, &layout, 0.0, 0.0);

        // A -> B
        let t1 = base + std::time::Duration::from_millis(50);
        renderer.set_animation_time_override(Some(t1));
        let mut second = Scene::new();
        renderer.drive_hero_flights(&mut second, &tree.root, &layout, 120.0, 0.0);
        assert_eq!(renderer.hero_flight_count(), 1);

        // B -> A before completion retargets from sampled state and restarts clock.
        let t2 = t1 + std::time::Duration::from_millis(80);
        renderer.set_animation_time_override(Some(t2));
        let mut third = Scene::new();
        renderer.drive_hero_flights(&mut third, &tree.root, &layout, 0.0, 0.0);
        assert_eq!(renderer.hero_flight_count(), 1);
        assert!(!third.encoding().draw_tags.is_empty());

        // Element removed mid-flight cancels immediately.
        let unmarked = compile(None);
        let (mut unmarked_renderer, unmarked_layout) = laid_out(&unmarked);
        unmarked_renderer.hero_driver = std::mem::take(&mut renderer.hero_driver);
        unmarked_renderer
            .set_animation_time_override(Some(t2 + std::time::Duration::from_millis(20)));
        let mut fourth = Scene::new();
        unmarked_renderer.drive_hero_flights(
            &mut fourth,
            &unmarked.root,
            &unmarked_layout,
            0.0,
            0.0,
        );
        assert_eq!(unmarked_renderer.hero_flight_count(), 0);
        assert!(fourth.encoding().draw_tags.is_empty());
    }

    #[test]
    fn reduced_motion_clears_active_flights_and_suppresses_output() {
        let tree = compile(Some("reduced_key"));
        let (mut renderer, layout) = laid_out(&tree);
        let base = Instant::now();
        renderer.set_animation_time_override(Some(base));
        let mut first = Scene::new();
        renderer.drive_hero_flights(&mut first, &tree.root, &layout, 0.0, 0.0);

        let mut second = Scene::new();
        renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(40)));
        renderer.drive_hero_flights(&mut second, &tree.root, &layout, 120.0, 40.0);
        assert_eq!(renderer.hero_flight_count(), 1);

        renderer.reduced_motion = true;
        let mut third = Scene::new();
        renderer.set_animation_time_override(Some(base + std::time::Duration::from_millis(60)));
        renderer.drive_hero_flights(&mut third, &tree.root, &layout, 120.0, 40.0);
        assert_eq!(renderer.hero_flight_count(), 0);
        assert!(!renderer.hero_flights_active());
        assert!(third.encoding().draw_tags.is_empty());
    }

    #[test]
    fn extract_hero_color_and_radius_uses_theme_surface_and_card_background() {
        let theme = crate::Theme::dark();
        let plain = crate::view::View::Text("plain".into())
            .build()
            .expect("builds")
            .tree;
        let (color, radius) = extract_hero_color_and_radius(&plain.root, &theme);
        let surf = theme.surface.to_rgba8();
        assert!((color.r - f32::from(surf.r) / 255.0).abs() < 0.01);
        assert_eq!(radius, HERO_FLIGHT_RADIUS);
    }
}
