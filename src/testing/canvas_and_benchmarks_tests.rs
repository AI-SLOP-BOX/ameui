use super::*;

#[test]
fn percentile_nearest_rank_handles_empty_and_single_samples() {
    assert_eq!(percentile(&[], 0.5), 0.0);
    assert_eq!(percentile(&[7.0], 0.95), 7.0);
    let samples = [1.0, 2.0, 3.0, 4.0];
    assert_eq!(percentile(&samples, 0.5), 2.0);
    assert_eq!(percentile(&samples, 0.95), 4.0);
}

#[test]
fn req674_canvas_pointer_scroll_drag_and_req675_bounds() {
    struct CanvasHarnessApp {
        value: f64,
        scroll_sum: f64,
        last_bounds: Option<crate::app::CanvasBounds>,
        phases: Vec<crate::app::CanvasPointerPhase>,
    }
    impl crate::app::App for CanvasHarnessApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                View::Text(format!("val={:.1}", self.value)),
                View::Canvas("eq".to_owned()).frame(Some(200), Some(120)),
            ])
            .padding(16)
        }
        fn on_canvas_pointer_event_with_bounds(
            &mut self,
            canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
            bounds: crate::app::CanvasBounds,
        ) -> bool {
            if canvas_id != "eq" {
                return false;
            }
            self.last_bounds = Some(bounds);
            self.phases.push(event.phase);
            self.value = event.x;
            true
        }
        fn on_canvas_scroll_with_bounds(
            &mut self,
            canvas_id: &str,
            event: crate::app::CanvasScrollEvent,
            bounds: crate::app::CanvasBounds,
        ) -> bool {
            if canvas_id != "eq" {
                return false;
            }
            self.last_bounds = Some(bounds);
            self.scroll_sum += event.delta_y;
            true
        }
    }
    let app = CanvasHarnessApp {
        value: 0.0,
        scroll_sum: 0.0,
        last_bounds: None,
        phases: Vec::new(),
    };
    let mut harness = UiTestHarness::new(
        app,
        crate::app::Viewport {
            width: 320,
            height: 240,
        },
    )
    .expect("harness builds");
    let dragged = harness
        .canvas_drag("eq", (10.0, 20.0), (90.0, 50.0), 4)
        .expect("canvas_drag succeeds");
    assert!(dragged);
    assert_eq!(harness.app().phases.len(), 6); // Down + 4 Moved + Up
    assert_eq!(harness.app().value, 90.0);
    let bounds = harness
        .app()
        .last_bounds
        .expect("bounds delivered via with_bounds");
    assert!(bounds.width >= 199.0 && bounds.height >= 119.0);
    let scrolled = harness
        .canvas_scroll(
            "eq",
            30.0,
            40.0,
            0.0,
            -12.0,
            crate::event::KeyModifiers::default(),
        )
        .expect("canvas_scroll succeeds");
    assert!(scrolled);
    assert_eq!(harness.app().scroll_sum, -12.0);
}

#[test]
fn req673_canvas_a11y_button_dispatches_action_invoked() {
    struct DeclarativeCanvasApp {
        invoked: Vec<String>,
    }
    impl crate::app::App for DeclarativeCanvasApp {
        fn view(&mut self) -> View {
            View::Canvas("mixer".to_owned()).frame(Some(200), Some(100))
        }
        fn canvas_accessibility_items(
            &self,
            canvas_id: &str,
        ) -> Vec<crate::app::CanvasAccessibilityItem> {
            if canvas_id != "mixer" {
                return Vec::new();
            }
            vec![crate::app::CanvasAccessibilityItem::button(
                "Mute",
                "mixer.mute.7",
                10.0,
                12.0,
                48.0,
                24.0,
            )]
        }
        fn on_event(&mut self, event: &crate::event::AmeEvent) {
            if let crate::event::AmeEvent::ActionInvoked { action_id, .. } = event {
                self.invoked.push(action_id.clone());
            }
        }
    }
    let mut harness = UiTestHarness::new(
        DeclarativeCanvasApp {
            invoked: Vec::new(),
        },
        crate::app::Viewport {
            width: 240,
            height: 140,
        },
    )
    .expect("harness builds");
    let mods = crate::event::KeyModifiers::default();
    // Click outside the declared button: no action dispatched.
    harness
        .canvas_pointer(
            "mixer",
            crate::app::CanvasPointerPhase::Down,
            120.0,
            20.0,
            mods,
        )
        .unwrap();
    harness
        .canvas_pointer(
            "mixer",
            crate::app::CanvasPointerPhase::Up,
            120.0,
            20.0,
            mods,
        )
        .unwrap();
    assert!(harness.app().invoked.is_empty());

    // Click inside the declared button: ActionInvoked("mixer.mute.7") dispatched.
    harness
        .canvas_pointer(
            "mixer",
            crate::app::CanvasPointerPhase::Down,
            25.0,
            20.0,
            mods,
        )
        .unwrap();
    let fired = harness
        .canvas_pointer(
            "mixer",
            crate::app::CanvasPointerPhase::Up,
            25.0,
            20.0,
            mods,
        )
        .unwrap();
    assert!(fired);
    assert_eq!(harness.app().invoked, vec!["mixer.mute.7"]);
}

#[test]
fn canvas_dynamic_tooltip_uses_standard_delay_and_tracks_pointer() {
    struct TipApp;
    impl crate::app::App for TipApp {
        fn view(&mut self) -> View {
            View::Canvas("timeline".to_owned()).frame(Some(300), Some(150))
        }
        fn canvas_tooltip(&self, canvas_id: &str, x: f64, y: f64) -> Option<String> {
            if canvas_id == "timeline" && (10.0..=80.0).contains(&x) && (10.0..=80.0).contains(&y) {
                Some(format!("Keyframe @ {x:.0},{y:.0}"))
            } else {
                None
            }
        }
    }

    let mut harness = UiTestHarness::new(
        TipApp,
        Viewport {
            width: 400,
            height: 300,
        },
    )
    .unwrap();
    assert!(harness.move_pointer(40.0, 40.0).unwrap());
    assert!(
        harness.tooltip_deadline().is_some(),
        "dynamic canvas tooltip should schedule standard delay"
    );
    harness
        .advance_time_by(std::time::Duration::from_millis(600))
        .unwrap();
    assert!(
        harness.renderer().painted_tooltip_rect().is_some(),
        "dynamic canvas tooltip bubble should paint after delay"
    );

    // Move outside active region -> tooltip clears
    harness.move_pointer(200.0, 40.0).unwrap();
    harness.draw_current().unwrap();
    assert!(harness.renderer().painted_tooltip_rect().is_none());
}
