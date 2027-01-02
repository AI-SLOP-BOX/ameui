use super::*;

#[test]
fn harness_snapshot_reuses_cached_frame_when_nothing_changed() {
    struct StaticApp;

    impl App for StaticApp {
        fn view(&mut self) -> ame_ui::view::View {
            View::VStack(vec![View::Text("hello static frame".to_owned())])
        }
    }

    let mut harness = UiTestHarness::new(
        StaticApp,
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .unwrap();
    let first = harness.capture_snapshot().expect("first snapshot renders");
    assert_eq!(harness.snapshot_cache_stats(), (0, 1));
    let second = harness
        .capture_snapshot()
        .expect("second snapshot reuses cache");
    assert_eq!(harness.snapshot_cache_stats(), (1, 1));
    assert_eq!(
        first.as_raw(),
        second.as_raw(),
        "cached pixel source agrees byte-for-byte"
    );
}

#[test]
fn prewarm_text_shaping_warms_measurement_cache_for_current_tree() {
    struct WarmApp;

    impl App for WarmApp {
        fn view(&mut self) -> ame_ui::view::View {
            View::VStack(vec![
                View::Text("prewarm text one".to_owned()),
                View::Title("prewarm title".to_owned()),
                View::Caption("prewarm caption".to_owned()),
                View::Text("prewarm text two".to_owned()),
            ])
        }
    }

    let mut harness = UiTestHarness::new(
        WarmApp,
        Viewport {
            width: 320,
            height: 240,
        },
    )
    .unwrap();
    let before = harness.renderer_snapshot_text_measurement_count();
    let warmed = harness.prewarm_text_shaping();
    let after = harness.renderer_snapshot_text_measurement_count();
    // A rebuild itself measures spans as part of layout, so some entries are
    // already cached before prewarm runs; only the missing deltas are reported.
    assert_eq!(
        warmed,
        after - before,
        "prewarm returns the number of freshly inserted cache entries"
    );
    assert!(
        after >= 4,
        "every Text/Title/Caption span lands in the measurement cache: {after}"
    );
    assert!(
        warmed <= 4,
        "prewarm never inserts more entries than the tree's text spans"
    );
}

#[test]
fn layout_metrics_report_absolute_center_offset_from_direct_parent() {
    let harness = UiTestHarness::new(
        AlignmentApp,
        Viewport {
            width: 240,
            height: 140,
        },
    )
    .unwrap();
    let id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Text(_))
    })
    .unwrap();
    let metrics = harness.layout_metrics(id).unwrap();
    let parent = metrics.parent_bounds.unwrap();

    assert_eq!(
        metrics.center,
        [
            metrics.bounds[0] + metrics.bounds[2] * 0.5,
            metrics.bounds[1] + metrics.bounds[3] * 0.5
        ]
    );
    assert_eq!(
        metrics.parent_center_delta,
        Some([
            metrics.center[0] - (parent[0] + parent[2] * 0.5),
            metrics.center[1] - (parent[1] + parent[3] * 0.5),
        ])
    );
    assert_eq!(
        metrics.is_centered(0.0),
        metrics.parent_center_delta == Some([0.0, 0.0])
    );
    assert!(
        harness
            .layout_metrics(harness.tree().root.id)
            .unwrap()
            .parent_bounds
            .is_none()
    );
}

#[test]
fn resize_relayouts_and_the_report_tracks_the_new_geometry() {
    let mut harness = UiTestHarness::new(
        FluidApp,
        Viewport {
            width: 240,
            height: 140,
        },
    )
    .unwrap();
    let id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Text(_))
    })
    .unwrap();
    let before = harness.layout_metrics(id).unwrap();
    assert_eq!(before.parent_bounds.unwrap()[2], 192.0);

    // The shell fills the viewport, so the text's parent grows with the
    // resize while the intrinsic text keeps its own width.
    harness
        .resize(Viewport {
            width: 480,
            height: 280,
        })
        .unwrap();
    let id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Text(_))
    })
    .unwrap();
    let after = harness.layout_metrics(id).unwrap();
    assert_eq!(after.parent_bounds.unwrap()[2], 432.0, "{after:?}");
    assert_eq!(after.bounds[2], before.bounds[2]);
}

#[test]
fn layout_overflows_report_children_that_escape_their_parent() {
    let harness = UiTestHarness::new(
        OverflowApp,
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    let overflows = harness.layout_overflows();
    assert_eq!(overflows.len(), 1, "{overflows:?}");
    let overflow = &overflows[0];
    assert!(overflow.horizontal);
    assert!(!overflow.vertical);
    assert!(
        overflow.overflow_x > 100.0,
        "a 240px child inside a 100px stack overflows by at least 140px"
    );
}

#[test]
fn layout_overflows_include_nearest_action_id_label_and_kind() {
    struct ActionOverflowApp;

    impl App for ActionOverflowApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                View::Button(Button("Overflowing action".to_owned()).action_id("overflow.action"))
                    .frame(Some(240), None),
            ])
            .frame(Some(100), Some(100))
        }
    }

    let harness = UiTestHarness::new(
        ActionOverflowApp,
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    let overflows = harness.layout_overflows();
    assert_eq!(overflows.len(), 1, "{overflows:?}");
    let overflow = &overflows[0];
    assert_eq!(overflow.action_id.as_deref(), Some("overflow.action"));
    assert!(
        overflow
            .label
            .as_deref()
            .is_some_and(|label| label.contains("Overflowing action")),
        "{overflow:?}"
    );
    assert_eq!(overflow.kind.as_deref(), Some("Button"));
}

#[test]
fn explicit_short_frame_clamps_text_field_instead_of_overflowing() {
    struct FramedFieldApp;

    impl App for FramedFieldApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                View::from(TextFieldView::new("", "Name")).frame(Some(170), Some(32)),
            ])
        }
    }

    let harness = UiTestHarness::new(
        FramedFieldApp,
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    let overflows = harness.layout_overflows();
    assert!(
        overflows.is_empty(),
        "a 32px frame must clamp the text field instead of overflowing: {overflows:?}"
    );
}

#[test]
fn paint_clips_report_nodes_hidden_behind_a_scroll_viewport() {
    let mut harness = UiTestHarness::new(
        ClippedApp,
        Viewport {
            width: 240,
            height: 200,
        },
    )
    .unwrap();
    let clips = harness.paint_clips().unwrap();
    assert!(
        clips
            .iter()
            .any(|clip| clip.visible_bounds[2] < clip.bounds[2]
                || clip.visible_bounds[3] < clip.bounds[3]),
        "rows beyond the 60px scroll viewport must be clipped: {clips:?}"
    );
}

#[test]
fn offset_moves_paint_and_hit_bounds_without_reflowing_following_siblings() {
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let baseline = UiTestHarness::new(
        OffsetApp(std::rc::Rc::clone(&clicked), 0, 0),
        Viewport {
            width: 280,
            height: 180,
        },
    )
    .unwrap();
    let mut harness = UiTestHarness::new(
        OffsetApp(std::rc::Rc::clone(&clicked), 20, 12),
        Viewport {
            width: 280,
            height: 180,
        },
    )
    .unwrap();
    let moved = harness.find_button("Moved").unwrap();
    let after = harness.find_button("After").unwrap();
    let moved_bounds = harness.button_bounds(moved).unwrap();
    let after_bounds = harness.button_bounds(after).unwrap();
    let baseline_moved = baseline
        .button_bounds(baseline.find_button("Moved").unwrap())
        .unwrap();
    let baseline_after = baseline
        .button_bounds(baseline.find_button("After").unwrap())
        .unwrap();
    assert!(
        (moved_bounds[0] - baseline_moved[0] - 20.0).abs() < 0.1,
        "{baseline_moved:?} -> {moved_bounds:?}"
    );
    assert!(
        (moved_bounds[1] - baseline_moved[1] - 12.0).abs() < 0.1,
        "{baseline_moved:?} -> {moved_bounds:?}"
    );
    assert!(
        (after_bounds[1] - baseline_after[1]).abs() < 0.1,
        "{baseline_after:?} -> {after_bounds:?}"
    );
    assert!(harness.click_button(moved).unwrap());
    assert!(clicked.get());
}

#[test]
fn measurement_report_distinguishes_layout_bounds_from_transformed_visual_bounds() {
    let mut harness = UiTestHarness::new(
        ScaledVisualApp,
        Viewport {
            width: 360,
            height: 220,
        },
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let text = report
        .nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("Scale probe"))
        .expect("text node should appear in the measurement report");
    let layout = text
        .geometry
        .expect("text should have layout bounds")
        .bounds;
    let visual = text
        .visual_bounds
        .expect("text should have transformed paint bounds");
    assert!(
        visual[2] > layout[2] * 1.2,
        "layout={layout:?} visual={visual:?}"
    );
    assert!(
        visual[3] > layout[3] * 1.2,
        "layout={layout:?} visual={visual:?}"
    );
    // The scale keeps the subtree centered on the wrapper's box.
    let scale = harness
        .layout_metrics(
            find_kind(&harness.tree().root, |kind| {
                matches!(kind, ViewKind::Scale { .. })
            })
            .unwrap(),
        )
        .unwrap()
        .bounds;
    let scale_center_x = scale[0] + scale[2] * 0.5;
    let scale_center_y = scale[1] + scale[3] * 0.5;
    let expected_visual = [
        scale_center_x + (layout[0] - scale_center_x) * 1.25,
        scale_center_y + (layout[1] - scale_center_y) * 1.25,
        layout[2] * 1.25,
        layout[3] * 1.25,
    ];
    assert!(
        (visual[0] - expected_visual[0]).abs() < 0.5,
        "expected={expected_visual:?} actual={visual:?}"
    );
    assert!(
        (visual[1] - expected_visual[1]).abs() < 0.5,
        "expected={expected_visual:?} actual={visual:?}"
    );
    assert!(report.overflows.is_empty(), "{report:?}");
}

#[test]
fn theme_density_scales_control_geometry_but_keeps_typography_size() {
    fn measure(density: ame_ui::theme::UiDensity) -> [f32; 4] {
        let harness = UiTestHarness::new(
            DensityApp(density),
            Viewport {
                width: 320,
                height: 120,
            },
        )
        .unwrap();
        let button = harness.find_button("Apply").unwrap();
        harness.button_bounds(button).unwrap()
    }

    let compact = measure(ame_ui::theme::UiDensity::Compact);
    let standard = measure(ame_ui::theme::UiDensity::Standard);
    let comfortable = measure(ame_ui::theme::UiDensity::Comfortable);
    assert!(
        compact[3] < standard[3],
        "compact={compact:?} standard={standard:?}"
    );
    assert!(
        comfortable[3] > standard[3],
        "comfortable={comfortable:?} standard={standard:?}"
    );
    // Buttons stay centered in the fixed viewport across densities.
    assert_eq!(compact[0], standard[0]);
}

#[test]
fn visual_mass_metrics_measure_rendered_pixel_centers() {
    let mut harness = UiTestHarness::new(
        TwoButtonsApp,
        Viewport {
            width: 300,
            height: 200,
        },
    )
    .unwrap();
    let left = harness.find_button("Left").unwrap();
    let right = harness.find_button("Right").unwrap();
    let Ok(report) = harness.visual_mass_metrics_many(&[left, right]) else {
        // No wgpu adapter in this environment (headless CI); the geometry
        // suite above already covers layout assertions.
        return;
    };
    assert_eq!(report.len(), 2);
    let [left_metrics, right_metrics] = [&report[0], &report[1]];
    assert!(
        right_metrics.bounds_px[1] > left_metrics.bounds_px[1],
        "the Right button paints below the Left button"
    );
    // Accent-filled buttons contrast with the background, so each contributes
    // visible pixels.
    assert!(left_metrics.contributing_pixels > 0, "{left_metrics:?}");
    assert!(
        (left_metrics.center_delta_px.unwrap()[0]).abs() <= 1.0,
        "horizontally centered buttons keep their pixel center on axis: {left_metrics:?}"
    );
}

#[test]
fn snapshot_capture_matches_background_for_an_empty_view() {
    struct EmptyApp;
    impl App for EmptyApp {
        fn view(&mut self) -> View {
            View::Spacer
        }
    }
    let mut harness = UiTestHarness::new(
        EmptyApp,
        Viewport {
            width: 64,
            height: 64,
        },
    )
    .unwrap();
    let Ok(snapshot) = harness.capture_snapshot() else {
        return; // no GPU adapter in this environment
    };
    assert_eq!(snapshot.width(), 64);
    assert_eq!(snapshot.height(), 64);
    let background = Theme::light().background.to_rgba8().to_u8_array();
    let corner = snapshot.get_pixel(0, 0).0;
    assert!(
        (0..3).all(|channel| corner[channel].abs_diff(background[channel]) <= 2),
        "an empty view paints the theme background, got {corner:?}"
    );
}

#[test]
fn snapshot_renders_gpu_canvas_texture() {
    use vello::wgpu;

    struct CanvasApp {
        image: Option<ame_ui::CanvasTexture>,
    }

    impl App for CanvasApp {
        fn view(&mut self) -> View {
            View::canvas("gpu-preview")
        }

        fn draw_canvas(
            &mut self,
            canvas_id: &str,
            scene: &mut vello::Scene,
            bounds: ame_ui::app::CanvasBounds,
            context: &mut ame_ui::app::CanvasContext<'_>,
            _viewport: Viewport,
            _tree: &ame_ui::view::ViewTree,
        ) {
            if canvas_id != "gpu-preview" {
                return;
            }
            if self.image.is_none() {
                let device = context.device();
                let size = wgpu::Extent3d {
                    width: 8,
                    height: 8,
                    depth_or_array_layers: 1,
                };
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("canvas snapshot probe"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let pixels = vec![255u8; (size.width * size.height * 4) as usize];
                context.queue().write_texture(
                    texture.as_image_copy(),
                    &pixels,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(size.width * 4),
                        rows_per_image: Some(size.height),
                    },
                    size,
                );
                match context.register_texture(texture) {
                    Ok(image) => self.image = Some(image),
                    Err(error) => panic!("register_texture failed: {error}"),
                }
            }
            if let Some(image) = &self.image {
                context.draw_texture(scene, image, bounds);
            }
        }
    }

    let mut harness = UiTestHarness::new(
        CanvasApp { image: None },
        Viewport {
            width: 64,
            height: 64,
        },
    )
    .unwrap();
    let Ok(snapshot) = harness.capture_snapshot() else {
        return; // no GPU adapter available (headless fallback)
    };
    let background = Theme::light().background.to_rgba8().to_u8_array();
    let corner = snapshot.get_pixel(2, 2).0;
    assert!(
        (0..3).all(|channel| corner[channel].abs_diff(background[channel]) <= 2),
        "outside the canvas texture the background paints, got {corner:?}"
    );
    let center = snapshot.get_pixel(32, 32).0;
    assert!(
        center[0] >= 200 && center[1] >= 200 && center[2] >= 200,
        "canvas texture must draw into the offscreen snapshot: {center:?}"
    );
}

#[test]
fn animated_frame_keeps_measurement_and_hit_bounds_in_sync() {
    use ame_ui::{
        app::App,
        view::{Button, Easing, View},
    };
    use std::{cell::Cell, rc::Rc};

    struct AnimatedFrameApp(Rc<Cell<bool>>);
    impl App for AnimatedFrameApp {
        fn view(&mut self) -> View {
            let expanded = self.0.get();
            let state = Rc::clone(&self.0);
            View::VStack(vec![
                View::Button(Button("Toggle").on_press(move |_| {
                    state.set(!state.get());
                })),
                View::animated_frame(
                    View::Button(Button("Inner").on_press(|_| {})),
                    Some(if expanded { 200 } else { 100 }),
                    Some(if expanded { 80 } else { 40 }),
                    200,
                    Easing::Linear,
                ),
            ])
        }
    }

    fn frame_and_button<A: App>(harness: &UiTestHarness<A>) -> (f32, f32) {
        let mut pending = vec![&harness.tree().root];
        let frame = loop {
            let node = pending.pop().expect("animated frame should exist");
            if matches!(
                node.kind,
                ame_ui::view::ViewKind::Frame {
                    animation: Some(_),
                    ..
                }
            ) {
                break node.id;
            }
            pending.extend(node.children.iter());
        };
        let button = harness
            .find_button("Inner")
            .expect("inner button should exist");
        let frame_bounds = harness.layout_metrics(frame).unwrap().bounds;
        let button_bounds = harness.button_bounds(button).unwrap();
        assert_eq!(
            harness.layout_metrics(button).unwrap().bounds,
            button_bounds
        );
        (frame_bounds[2], frame_bounds[3])
    }

    let state = Rc::new(Cell::new(false));
    let mut harness = UiTestHarness::new(
        AnimatedFrameApp(Rc::clone(&state)),
        Viewport {
            width: 400,
            height: 240,
        },
    )
    .unwrap();
    assert_eq!(frame_and_button(&harness), (100.0, 40.0));

    let toggle = harness.find_button("Toggle").unwrap();
    harness.reset_animation_clock();
    assert!(harness.click_button(toggle).unwrap());
    harness
        .advance_animation_time(std::time::Duration::from_millis(100))
        .unwrap();
    assert_eq!(frame_and_button(&harness), (150.0, 60.0));

    harness
        .advance_animation_time(std::time::Duration::from_millis(200))
        .unwrap();
    assert_eq!(frame_and_button(&harness), (200.0, 80.0));
}

#[test]
fn backdrop_blur_panel_softens_the_scene_behind_it() {
    use ame_ui::{
        app::{App, Viewport},
        view::{Text, View},
    };

    struct BlurPinApp;

    impl App for BlurPinApp {
        fn theme(&self) -> ame_ui::theme::Theme {
            ame_ui::theme::Theme::dark()
        }

        fn view(&mut self) -> View {
            let stripe_width = 12;
            let bars: Vec<View> = (0..40)
                .map(|index| {
                    View::surface_styled(
                        vec![View::Text(" ".to_owned()).frame(Some(12), Some(200))],
                        Some(if index % 2 == 0 { "#f5f5f5" } else { "#111111" }.to_owned()),
                        None,
                        None,
                        None,
                    )
                    .frame(Some(stripe_width), Some(240))
                })
                .collect();
            let panel = View::Positioned {
                top: Some(16),
                right: None,
                bottom: None,
                left: Some(16),
                child: Box::new(View::backdrop_blur(
                    12,
                    View::VStack(vec![Text(" ").frame(Some(160), Some(96))]),
                )),
            };
            View::ZStack(vec![View::HStack(bars), panel])
        }
    }

    let mut harness = UiTestHarness::new(
        BlurPinApp,
        Viewport {
            width: 480,
            height: 240,
        },
    )
    .unwrap();
    let card_id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::BackdropBlur { .. })
    })
    .expect("backdrop blur panel exists");
    let bounds = harness
        .layout_metrics(card_id)
        .expect("panel reports layout bounds")
        .bounds;
    let snapshot = harness.capture_snapshot();
    let Ok(image) = snapshot else {
        return; // no GPU adapter available
    };
    let panel_top = bounds[1] as u32;
    let panel_bottom = (bounds[1] + bounds[3]) as u32;
    let right_edge = (bounds[0] + bounds[2]) as u32;
    let gradient_rows = |image: &image::RgbaImage,
                         y_range: std::ops::Range<u32>,
                         x_range: std::ops::Range<u32>|
     -> u64 {
        let mut total = 0u64;
        for y in y_range {
            for x in x_range.clone() {
                let here = image.get_pixel(x, y).0[0] as i64;
                let there = image.get_pixel(x + 1, y).0[0] as i64;
                total += (here - there).unsigned_abs();
            }
        }
        total
    };
    let probe_y0 = panel_top + (panel_bottom - panel_top) / 2 - 4;
    let x_probe = bounds[0] as u32 + (bounds[2] as u32) / 2;
    let inside = gradient_rows(&image, probe_y0..probe_y0 + 8, x_probe - 30..x_probe + 30);
    // The identical stripe columns to the right of the panel stay sharp,
    // providing the baseline.
    let unblurred = gradient_rows(&image, probe_y0..probe_y0 + 8, right_edge + 24..465);
    eprintln!("inside={inside} unblurred={unblurred}");
    assert!(
        inside < unblurred,
        "backdrop blur must soften the stripes behind the panel: inside={inside} unblurred={unblurred}"
    );
}
