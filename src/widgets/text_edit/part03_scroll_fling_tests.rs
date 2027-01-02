#[cfg(test)]
mod scroll_fling_regression_tests {
    use crate::state::State;
    use crate::widgets::{ScrollBounds, ScrollMotion, WidgetRenderer};
    use crate::view::{NodePath, ScrollbarVisibility};
    use std::time::{Duration, Instant};

    fn setup(offset: f32, velocity: f32) -> (WidgetRenderer, State<ScrollMotion>) {
        let mut renderer = WidgetRenderer::default();
        let state_ctx = crate::state::StateContext::default();
        let motion = state_ctx.state(ScrollMotion::default());
        renderer.scroll_bounds.push(ScrollBounds {
            identity: NodePath::default(),
            motion: motion.clone(),
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 200.0,
            max_offset: 800.0,
            horizontal: false,
            scrollbar: ScrollbarVisibility::Auto,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });
        motion.set(ScrollMotion {
            offset,
            velocity,
            ..ScrollMotion::default()
        });
        (renderer, motion)
    }

    #[test]
    fn fling_into_the_edge_is_bounded_and_rubber_bands_back_to_the_limit() {
        let base = Instant::now();
        let (mut renderer, motion) = setup(780.0, 5000.0);
        renderer.set_animation_time_override(Some(base));
        renderer.last_animation_tick = Some(base);
        let mut t = base;
        let mut advanced = false;
        for _ in 0..180 {
            t += Duration::from_millis(16);
            renderer.set_animation_time_override(Some(t));
            if renderer.advance_scroll_animations(t) {
                advanced = true;
            }
            let m = motion.get();
            assert!(m.offset <= 800.0 + 1e-3, "offset escaped range: {}", m.offset);
            assert!(
                m.overscroll.abs() <= 200.0 * 0.55 + 1e-2,
                "overscroll must stay bounded: {}",
                m.overscroll
            );
        }
        assert!(advanced, "fling should advance");
        let settled = motion.get();
        assert!((settled.offset - 800.0).abs() < 0.01, "offset {}", settled.offset);
        assert_eq!(settled.overscroll, 0.0);
        assert_eq!(settled.velocity, 0.0);
    }

    #[test]
    fn reverse_touch_stops_and_reverses_active_fling() {
        let base = Instant::now();
        let (mut renderer, motion) = setup(400.0, 3000.0);
        renderer.set_animation_time_override(Some(base));
        renderer.last_animation_tick = Some(base);
        let t1 = base + Duration::from_millis(16);
        renderer.set_animation_time_override(Some(t1));
        assert!(renderer.advance_scroll_animations(t1));
        let after_fling = motion.get().offset;
        assert!(after_fling > 400.0, "fling should move forward: {after_fling}");

        // A new touch stop cancels inertia before the drag moves the content.
        assert!(renderer.stop_scroll_animation_at(100.0, 100.0));
        assert_eq!(motion.get().velocity, 0.0);
        let t2 = t1 + Duration::from_millis(16);
        renderer.set_animation_time_override(Some(t2));
        assert!(renderer.touch_scroll_at_with_axes(100.0, 100.0, 0.0, 20.0));
        let reversed = motion.get();
        assert!(reversed.offset < after_fling, "offset should reverse");
        assert!(reversed.velocity < 0.0, "velocity should point backward");

        renderer.end_touch_scroll();
        let t3 = t2 + Duration::from_millis(16);
        renderer.set_animation_time_override(Some(t3));
        assert!(renderer.advance_scroll_animations(t3));
        assert!(motion.get().offset < reversed.offset);
    }

    #[test]
    fn scroll_fling_spec_tunes_decay_per_scroll_view() {
        let base = Instant::now();
        let (mut fast, fast_motion) = setup(100.0, 1000.0);
        let (mut slow, slow_motion) = setup(100.0, 1000.0);
        fast.scroll_fling_specs.insert(
            NodePath::default(),
            crate::widgets::feel::ScrollFlingSpec {
                decay_seconds: 0.1,
                max_velocity: 5000.0,
            },
        );
        slow.scroll_fling_specs.insert(
            NodePath::default(),
            crate::widgets::feel::ScrollFlingSpec {
                decay_seconds: 0.8,
                max_velocity: 5000.0,
            },
        );
        for renderer in [&mut fast, &mut slow] {
            renderer.set_animation_time_override(Some(base));
            renderer.last_animation_tick = Some(base);
        }
        let t = base + Duration::from_millis(16);
        fast.set_animation_time_override(Some(t));
        slow.set_animation_time_override(Some(t));
        assert!(fast.advance_scroll_animations(t));
        assert!(slow.advance_scroll_animations(t));
        assert!(
            fast_motion.get().offset < slow_motion.get().offset,
            "shorter decay should travel less: fast={} slow={}",
            fast_motion.get().offset,
            slow_motion.get().offset
        );
    }

    #[test]
    fn active_scroll_fling_schedules_followup_animation_ticks() {
        let (renderer, motion) = setup(100.0, 1000.0);
        assert!(
            renderer.has_active_animations(),
            "an in-flight scroll fling must keep the animation loop ticking"
        );
        let current = motion.get();
        motion.set(ScrollMotion {
            velocity: 0.0,
            ..current
        });
        assert!(
            !renderer.has_active_animations(),
            "a stopped scroll must stop requesting animation ticks"
        );
    }
}

