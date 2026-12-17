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

#[test]
fn issue331_canvas_scroll_card_glass_and_resize_preserve_bounds_and_redraw() {
    struct ScrollCardCanvasApp {
        drawn_bounds: Vec<(String, crate::app::CanvasBounds)>,
        last_drag_bounds: Option<crate::app::CanvasBounds>,
    }
    impl crate::app::App for ScrollCardCanvasApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                View::backdrop_blur(12, View::VStack(vec![View::Text("Toolbar".into())])),
                View::ScrollView {
                    height: 240,
                    follow_bottom: false,
                    scroll_to: None,
                    children: vec![View::Card(vec![
                        View::Canvas("kagari.color_wheels".into()).frame(None, Some(156)),
                    ])],
                },
                View::Card(vec![
                    View::Canvas("kagari.viewport".into()).frame(None, Some(180)),
                ]),
            ])
        }
        fn draw_canvas(
            &mut self,
            canvas_id: &str,
            _scene: &mut vello::Scene,
            bounds: crate::app::CanvasBounds,
            _context: &mut crate::app::CanvasContext<'_>,
            _viewport: crate::app::Viewport,
            _tree: &crate::view::ViewTree,
        ) {
            self.drawn_bounds.push((canvas_id.to_owned(), bounds));
        }
        fn on_canvas_pointer_event_with_bounds(
            &mut self,
            canvas_id: &str,
            _event: crate::app::CanvasPointerEvent,
            bounds: crate::app::CanvasBounds,
        ) -> bool {
            if canvas_id == "kagari.color_wheels" || canvas_id == "kagari.viewport" {
                self.last_drag_bounds = Some(bounds);
                return true;
            }
            false
        }
    }

    let mut harness = UiTestHarness::new(
        ScrollCardCanvasApp {
            drawn_bounds: Vec::new(),
            last_drag_bounds: None,
        },
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .unwrap();

    // Case 1: backdrop_blur + ScrollView + Card + Canvas: capture_snapshot() then canvas_drag
    let _ = harness.capture_snapshot().unwrap();
    let dragged = harness
        .canvas_drag("kagari.color_wheels", (10.0, 10.0), (40.0, 20.0), 2)
        .expect("canvas_drag inside ScrollView+Card must succeed after capture_snapshot");
    assert!(dragged);

    // Case 2: resize -> capture_snapshot -> draw_canvas & canvas_drag use post-resize bounds
    harness
        .resize(crate::app::Viewport {
            width: 1024,
            height: 768,
        })
        .unwrap();
    harness.app_mut().drawn_bounds.clear();
    let _ = harness.capture_snapshot().unwrap();
    let post_resize_drawn = harness
        .app()
        .drawn_bounds
        .iter()
        .rfind(|(id, _)| id == "kagari.viewport")
        .map(|(_, b)| *b)
        .expect("capture_snapshot after resize must invoke draw_canvas with new bounds");
    assert!(
        post_resize_drawn.width > 900.0,
        "expected post-resize width > 900, got {}",
        post_resize_drawn.width
    );
    let dragged_vp = harness
        .canvas_drag("kagari.viewport", (20.0, 20.0), (800.0, 100.0), 2)
        .expect("canvas_drag after resize + capture_snapshot must succeed");
    assert!(dragged_vp);
    assert_eq!(
        harness.app().last_drag_bounds.unwrap().width,
        post_resize_drawn.width
    );
}

#[test]
fn canvas_batch_double_click_and_lock_delta_deliver_bounds() {
    struct BoundsProbeApp {
        last_bounds: Option<crate::app::CanvasBounds>,
        events: usize,
    }
    impl crate::app::App for BoundsProbeApp {
        fn view(&mut self) -> View {
            View::Canvas("probe".to_owned()).frame(Some(180), Some(90))
        }
        fn on_canvas_pointer_event_with_bounds(
            &mut self,
            canvas_id: &str,
            _event: crate::app::CanvasPointerEvent,
            bounds: crate::app::CanvasBounds,
        ) -> bool {
            if canvas_id != "probe" {
                return false;
            }
            self.last_bounds = Some(bounds);
            self.events += 1;
            true
        }
    }

    let mut harness = UiTestHarness::new(
        BoundsProbeApp {
            last_bounds: None,
            events: 0,
        },
        crate::app::Viewport {
            width: 320,
            height: 240,
        },
    )
    .unwrap();

    assert!(
        harness
            .canvas_moved_batch("probe", &[(10.0, 10.0), (20.0, 20.0)])
            .unwrap()
    );
    assert!(harness.app().last_bounds.is_some());

    harness.app_mut().last_bounds = None;
    let dbl = harness
        .double_click_canvas("probe", 15.0, 15.0, 0.0, 0.0)
        .unwrap();
    assert_eq!(dbl, [true, true]);
    assert!(harness.app().last_bounds.is_some());

    harness.app_mut().last_bounds = None;
    assert!(harness.canvas_pointer_lock_delta("probe", 5.0, -3.0));
    assert!(harness.app().last_bounds.is_some());
}

#[test]
fn repaint_boundary_card_preserves_nested_drag_and_drop_bounds_across_frames() {
    struct CardDndApp {
        dropped: Vec<String>,
    }
    impl crate::app::App for CardDndApp {
        fn view(&mut self) -> View {
            View::Card(vec![View::HStack(vec![
                View::drag_source("drag_clip", "clip-1", View::Text("Drag Me".to_owned())),
                View::drop_target("drop_clip", View::Text("Drop Here".to_owned())),
            ])])
        }
        fn on_event(&mut self, event: &crate::event::AmeEvent) {
            if let crate::event::AmeEvent::ActionInvoked {
                action_id,
                value: Some(crate::event::ActionValue::Drop { payload, .. }),
                ..
            } = event
            {
                self.dropped.push(format!("{action_id}:{payload}"));
            }
        }
    }

    let mut harness = UiTestHarness::new(
        CardDndApp {
            dropped: Vec::new(),
        },
        crate::app::Viewport {
            width: 480,
            height: 240,
        },
    )
    .unwrap();

    // Paint a second frame so Card's repaint boundary would replay a cached scene
    // if drag_source_bounds / drop_target_bounds were missing from interaction metadata.
    let _ = harness.capture_snapshot().unwrap();
    let _ = harness.capture_snapshot().unwrap();

    fn find_nodes(
        node: &crate::view::ViewNode,
        source_id: &mut Option<ViewId>,
        target_id: &mut Option<ViewId>,
    ) {
        if matches!(node.kind, crate::view::ViewKind::DragSource { .. }) {
            *source_id = Some(node.id);
        }
        if matches!(node.kind, crate::view::ViewKind::DropTarget { .. }) {
            *target_id = Some(node.id);
        }
        for child in &node.children {
            find_nodes(child, source_id, target_id);
        }
    }

    let mut source_id = None;
    let mut target_id = None;
    find_nodes(&harness.tree().root, &mut source_id, &mut target_id);
    let source_id = source_id.expect("drag source node");
    let target_id = target_id.expect("drop target node");
    let tb = harness
        .layout_metrics(target_id)
        .expect("drop target bounds")
        .bounds;
    let accepted = harness
        .drag_and_drop(
            source_id,
            f64::from(tb[0] + tb[2] * 0.5),
            f64::from(tb[1] + tb[3] * 0.5),
        )
        .unwrap();
    assert!(
        accepted,
        "nested DragSource/DropTarget inside Card must still work after cached frames"
    );
    assert_eq!(harness.app().dropped, vec!["drop_clip:clip-1"]);
}

#[test]
fn resize_capture_snapshot_canvas_drag_keeps_bounds_consistent_and_moves_layer() {
    struct DraggableViewportApp {
        drawn_mapping: Option<crate::app::CanvasBounds>,
        drag_bounds: Vec<crate::app::CanvasBounds>,
        layer_pos: [f64; 2],
        dragging: bool,
        drag_origin: [f64; 2],
        layer_origin: [f64; 2],
    }

    impl crate::app::App for DraggableViewportApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                View::Text("Kagari".into()),
                View::Canvas("kagari.viewport".to_owned()).frame(None, Some(400)),
            ])
        }
        fn draw_canvas(
            &mut self,
            canvas_id: &str,
            _scene: &mut vello::Scene,
            bounds: crate::app::CanvasBounds,
            _context: &mut crate::app::CanvasContext<'_>,
            _viewport: crate::app::Viewport,
            _tree: &crate::view::ViewTree,
        ) {
            if canvas_id == "kagari.viewport" {
                self.drawn_mapping = Some(bounds);
            }
        }
        fn on_canvas_pointer_event_with_bounds(
            &mut self,
            canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
            bounds: crate::app::CanvasBounds,
        ) -> bool {
            if canvas_id != "kagari.viewport" {
                return false;
            }
            self.drag_bounds.push(bounds);
            let inside = event.x >= 0.0
                && event.y >= 0.0
                && event.x <= f64::from(bounds.width)
                && event.y <= f64::from(bounds.height);
            match event.phase {
                crate::app::CanvasPointerPhase::Down => {
                    if inside {
                        self.dragging = true;
                        self.drag_origin = [event.x, event.y];
                        self.layer_origin = self.layer_pos;
                        return true;
                    }
                    false
                }
                crate::app::CanvasPointerPhase::Moved => {
                    if self.dragging && inside {
                        self.layer_pos = [
                            self.layer_origin[0] + (event.x - self.drag_origin[0]),
                            self.layer_origin[1] + (event.y - self.drag_origin[1]),
                        ];
                        return true;
                    }
                    false
                }
                crate::app::CanvasPointerPhase::Up => {
                    let was = self.dragging;
                    self.dragging = false;
                    was
                }
                _ => false,
            }
        }
    }

    let mut harness = UiTestHarness::new(
        DraggableViewportApp {
            drawn_mapping: None,
            drag_bounds: Vec::new(),
            layer_pos: [960.0, 540.0],
            dragging: false,
            drag_origin: [0.0, 0.0],
            layer_origin: [960.0, 540.0],
        },
        crate::app::Viewport {
            width: 1440,
            height: 900,
        },
    )
    .unwrap();
    let _ = harness.capture_snapshot().unwrap();
    let before_mapping = harness.app().drawn_mapping.expect("initial draw_canvas");

    harness
        .resize_and_scale(1024, 768, 1.5)
        .expect("resize_and_scale succeeds");
    let _ = harness.capture_snapshot().unwrap();
    let after_mapping = harness
        .app()
        .drawn_mapping
        .expect("post-resize draw_canvas");
    assert_ne!(after_mapping, before_mapping);

    let start_x = f64::from(after_mapping.width) * 0.5;
    let start_y = f64::from(after_mapping.height) * 0.5;
    let dragged = harness
        .canvas_drag(
            "kagari.viewport",
            (start_x, start_y),
            (start_x + 90.0, start_y + 45.0),
            10,
        )
        .expect("post-resize canvas_drag succeeds");
    assert!(dragged);
    assert_eq!(harness.app().layer_pos, [1050.0, 585.0]);
    assert_eq!(harness.app().drag_bounds.len(), 12);
    for b in &harness.app().drag_bounds {
        assert_eq!(*b, after_mapping);
    }
}

#[test]
fn canvas_drag_populates_per_step_deltas() {
    struct DeltaCanvasApp {
        deltas: Vec<(f64, f64)>,
    }

    impl crate::app::App for DeltaCanvasApp {
        fn view(&mut self) -> crate::view::View {
            crate::view::View::canvas("delta.canvas").frame(Some(400), Some(300))
        }

        fn on_canvas_pointer_event_with_bounds(
            &mut self,
            canvas_id: &str,
            event: crate::app::CanvasPointerEvent,
            _bounds: crate::app::CanvasBounds,
        ) -> bool {
            if canvas_id != "delta.canvas" {
                return false;
            }
            if event.phase == crate::app::CanvasPointerPhase::Moved {
                self.deltas.push((event.delta_x, event.delta_y));
            }
            true
        }
    }

    let mut harness = UiTestHarness::new(
        DeltaCanvasApp { deltas: Vec::new() },
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .unwrap();
    let dragged = harness
        .canvas_drag("delta.canvas", (100.0, 80.0), (190.0, 125.0), 10)
        .unwrap();
    assert!(dragged);
    assert_eq!(harness.app().deltas.len(), 10);
    let sum_dx: f64 = harness.app().deltas.iter().map(|d| d.0).sum();
    let sum_dy: f64 = harness.app().deltas.iter().map(|d| d.1).sum();
    assert!((sum_dx - 90.0).abs() < 1e-9);
    assert!((sum_dy - 45.0).abs() < 1e-9);
}
