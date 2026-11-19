//! Headless geometry measurement: layout metrics, overflow, and clip
//! diagnostics that turn visual QA into repeatable assertions.

use ame_ui::{
    app::{App, Viewport},
    lang::compile,
    testing::UiTestHarness,
    theme::Theme,
    view::{Button, View, ViewKind, ViewNode},
};

struct AlignmentApp;

impl App for AlignmentApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Text("child".into()).frame(Some(40), Some(20))])
            .frame(Some(200), Some(100))
    }
}

fn find_kind(
    node: &ame_ui::view::ViewNode,
    kind: fn(&ViewKind) -> bool,
) -> Option<ame_ui::view::ViewId> {
    if kind(&node.kind) {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_kind(child, kind))
}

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

struct FluidApp;

impl App for FluidApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Text("fluid".into())])
    }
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

struct OverflowApp;

impl App for OverflowApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Frame {
            width: Some(240),
            height: Some(20),
            animation: None,
            child: Box::new(View::Spacer),
        }])
        .frame(Some(100), Some(100))
    }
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

struct ClippedApp;

impl App for ClippedApp {
    fn view(&mut self) -> View {
        View::ScrollView {
            height: 60,
            follow_bottom: false,
            scroll_to: None,
            children: vec![View::VStack(
                (0..6)
                    .map(|index| View::Text(format!("row {index}")))
                    .collect(),
            )],
        }
    }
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

struct OffsetApp(std::rc::Rc<std::cell::Cell<bool>>, i32, i32);

impl App for OffsetApp {
    fn view(&mut self) -> View {
        let clicked = std::rc::Rc::clone(&self.0);
        View::Stack {
            axis: ame_ui::view::StackAxis::Vertical,
            spacing: 8,
            children: vec![
                View::Button(Button("Before".to_owned())).frame(Some(60), Some(28)),
                View::Button(Button("Moved".to_owned()).on_press(move |_| clicked.set(true)))
                    .frame(Some(60), Some(28))
                    .offset(self.1, self.2),
                View::Button(Button("After".to_owned())).frame(Some(60), Some(28)),
            ],
        }
        .frame(Some(240), Some(140))
    }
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

struct ScaledVisualApp;

impl App for ScaledVisualApp {
    fn view(&mut self) -> View {
        View::Text("Scale probe".into())
            .frame(Some(160), Some(48))
            .scale(1.25)
    }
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

struct DensityApp(ame_ui::theme::UiDensity);

impl App for DensityApp {
    fn view(&mut self) -> View {
        View::Button(Button("Apply".to_owned()))
    }

    fn theme(&self) -> ame_ui::Theme {
        ame_ui::Theme::light().with_density(self.0)
    }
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

struct TwoButtonsApp;

impl App for TwoButtonsApp {
    fn view(&mut self) -> View {
        View::VStack(vec![
            View::Button(Button("Left".to_owned())),
            View::Button(Button("Right".to_owned())),
        ])
        .align(ame_ui::view::CrossAlignment::Center)
    }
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

#[test]
fn backdrop_blur_panel_overlap_and_resize_softens_behind_each_panel() {
    use ame_ui::{
        app::{App, Viewport},
        view::{Text, View},
    };

    struct BlurOverlapApp;

    impl App for BlurOverlapApp {
        fn theme(&self) -> ame_ui::theme::Theme {
            ame_ui::theme::Theme::dark()
        }

        fn view(&mut self) -> View {
            let stripe_width = 12;
            let bars: Vec<View> = (0..40)
                .map(|index| {
                    View::surface_styled(
                        vec![View::Text(" ".to_owned()).frame(Some(12), Some(240))],
                        Some(if index % 2 == 0 { "#f5f5f5" } else { "#111111" }.to_owned()),
                        None,
                        None,
                        None,
                    )
                    .frame(Some(stripe_width), Some(240))
                })
                .collect();
            let panel_a = View::Positioned {
                top: Some(16),
                right: None,
                bottom: None,
                left: Some(16),
                child: Box::new(View::backdrop_blur(
                    12,
                    View::VStack(vec![Text(" ").frame(Some(160), Some(96))]),
                )),
            };
            let panel_b = View::Positioned {
                top: Some(48),
                right: None,
                bottom: None,
                left: Some(96),
                child: Box::new(View::backdrop_blur(
                    12,
                    View::VStack(vec![Text(" ").frame(Some(160), Some(96))]),
                )),
            };
            View::ZStack(vec![View::HStack(bars), panel_a, panel_b])
        }
    }

    let mut harness = UiTestHarness::new(
        BlurOverlapApp,
        Viewport {
            width: 480,
            height: 240,
        },
    )
    .unwrap();
    let blur_ids: Vec<_> = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::BackdropBlur { .. })
    })
    .map(|first| vec![first])
    .unwrap_or_default();
    // Collect every BackdropBlur node for the two panels.
    fn collect_blur(node: &ame_ui::view::ViewNode, out: &mut Vec<ame_ui::view::ViewId>) {
        if matches!(node.kind, ViewKind::BackdropBlur { .. }) {
            out.push(node.id);
        }
        for child in &node.children {
            collect_blur(child, out);
        }
    }
    let mut ids = Vec::new();
    collect_blur(&harness.tree().root, &mut ids);
    assert_eq!(ids.len(), 2, "both overlapping panels exist");
    let _ = blur_ids;
    let snapshot = harness.capture_snapshot();
    let Ok(image) = snapshot else {
        return; // no GPU adapter available
    };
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
    // Each panel region must be softened relative to the sharp stripe baseline
    // to its right.
    for panel_id in &ids {
        let bounds = harness
            .layout_metrics(*panel_id)
            .expect("panel reports bounds")
            .bounds;
        let panel_top = bounds[1] as u32;
        let panel_bottom = (bounds[1] + bounds[3]) as u32;
        let right_edge = (bounds[0] + bounds[2]) as u32;
        let x_probe = bounds[0] as u32 + (bounds[2] as u32) / 2;
        let y_mid = panel_top + (panel_bottom - panel_top) / 2;
        let inside = gradient_rows(&image, y_mid - 3..y_mid + 3, x_probe - 30..x_probe + 30);
        let unblurred = gradient_rows(&image, y_mid - 3..y_mid + 3, right_edge + 24..465);
        assert!(
            inside < unblurred,
            "overlap panel must soften: inside={inside} unblurred={unblurred}"
        );
    }
    // Resize and re-capture: blur still applies after a viewport change.
    harness
        .resize(Viewport {
            width: 640,
            height: 320,
        })
        .expect("resize ok");
    let snapshot = harness.capture_snapshot();
    let Ok(image) = snapshot else {
        return; // no GPU adapter available
    };
    let bounds = harness
        .layout_metrics(ids[0])
        .expect("panel reports bounds after resize")
        .bounds;
    let panel_top = bounds[1] as u32;
    let panel_bottom = (bounds[1] + bounds[3]) as u32;
    let right_edge = (bounds[0] + bounds[2]) as u32;
    let x_probe = bounds[0] as u32 + (bounds[2] as u32) / 2;
    let y_mid = panel_top + (panel_bottom - panel_top) / 2;
    let inside = gradient_rows(&image, y_mid - 3..y_mid + 3, x_probe - 30..x_probe + 30);
    let unblurred = gradient_rows(&image, y_mid - 3..y_mid + 3, right_edge + 24..625);
    assert!(
        inside < unblurred,
        "overlap panel must soften after resize: inside={inside} unblurred={unblurred}"
    );
}

#[test]
fn backdrop_blur_panel_softens_the_scene_behind_it_at_2x_scale() {
    use ame_ui::{
        app::{App, Viewport},
        view::{Text, View},
    };

    struct BlurPinHiApp;

    impl App for BlurPinHiApp {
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

    let mut harness = UiTestHarness::new_with_scale_factor(
        BlurPinHiApp,
        Viewport {
            width: 480,
            height: 240,
        },
        2.0,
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
    let panel_top = (bounds[1] as u32) * 2;
    let panel_bottom = ((bounds[1] + bounds[3]) as u32) * 2;
    let right_edge = ((bounds[0] + bounds[2]) as u32) * 2;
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
    let probe_y0 = panel_top + (panel_bottom - panel_top) / 2 - 8;
    let x_probe = (bounds[0] as u32 + (bounds[2] as u32) / 2) * 2;
    let inside = gradient_rows(&image, probe_y0..probe_y0 + 16, x_probe - 60..x_probe + 60);
    let unblurred = gradient_rows(&image, probe_y0..probe_y0 + 16, right_edge + 48..925);
    assert!(
        inside < unblurred,
        "backdrop blur must soften the stripes behind the panel at 2x scale: inside={inside} unblurred={unblurred}"
    );
}

#[test]
fn exit_retention_ghost_stays_at_the_modal_drop_point() {
    use ame_ui::{
        app::{App, Viewport},
        lang::AccessibilityAdaptation,
        view::{Text, View},
    };
    use std::{cell::Cell, rc::Rc};

    struct ModalApp {
        open: Rc<Cell<bool>>,
    }

    impl App for ModalApp {
        fn theme(&self) -> ame_ui::theme::Theme {
            ame_ui::theme::Theme::dark()
        }

        fn view(&mut self) -> View {
            let open = self.open.get();
            View::ZStack(vec![
                View::surface_styled(
                    vec![Text("Background")],
                    Some("#182834".to_owned()),
                    None,
                    None,
                    None,
                ),
                View::If {
                    condition: open,
                    then_view: Box::new(View::Center(vec![View::surface_styled(
                        vec![Text("Modal")],
                        Some("#ff8800".to_owned()),
                        None,
                        Some(8.0),
                        None,
                    )])),
                    else_view: None,
                },
            ])
        }

        fn accessibility_adaptation(&self) -> ame_ui::lang::AccessibilityAdaptation {
            AccessibilityAdaptation {
                exit_retention: true,
                ..Default::default()
            }
        }
    }

    let state = Rc::new(Cell::new(true));
    let mut harness = UiTestHarness::new(
        ModalApp {
            open: Rc::clone(&state),
        },
        Viewport {
            width: 480,
            height: 320,
        },
    )
    .unwrap();
    let card_id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::CardStyled { background_color: Some(color), .. } if color == "#ff8800")
    })
    .expect("modal card node should exist");
    let bounds = harness
        .layout_metrics(card_id)
        .expect("card reports layout bounds")
        .bounds;
    // Sample off the centered text glyphs, inside the card's painted area.
    let cx = (bounds[0] + 6.0) as u32;
    let cy = (bounds[1] + bounds[3] * 0.5) as u32;

    let open_snapshot = harness.capture_snapshot();
    let Ok(open_image) = open_snapshot else {
        return; // no GPU adapter available
    };
    let open_card = open_image.get_pixel(cx, cy).0;
    assert!(
        open_card[0] > 180 && open_card[1] > 60 && open_card[2] < 60,
        "open modal paints an orange card at the center: {open_card:?}"
    );
    let open_corner = open_image.get_pixel(2, 2).0;

    state.set(false);
    harness.refresh().unwrap();
    let ghost_snapshot = harness.capture_snapshot();
    let Ok(ghost_image) = ghost_snapshot else {
        return;
    };
    let ghost_card = ghost_image.get_pixel(cx, cy).0;
    for channel in 0..4 {
        assert!(
            ghost_card[channel].abs_diff(open_card[channel]) <= 4,
            "exit ghost must paint identically to the previous frame at its drop point: channel {channel} {ghost_card:?} vs {open_card:?}"
        );
    }
    let corner = ghost_image.get_pixel(2, 2).0;
    assert!(
        corner
            .iter()
            .zip(open_corner.iter())
            .all(|(a, b)| a.abs_diff(*b) <= 2),
        "exit ghost did not fly to (0, 0): corner {corner:?} vs open {open_corner:?}"
    );
}

#[test]
fn adaptive_grid_resolves_columns_from_the_container_width() {
    use ame_ui::{lang::compile, view::AdaptiveGridSpec};

    let source = r#"
app AdaptiveGallery {
  window { title: "Gallery" size: 900, 420 min_size: 320, 240 }
  view {
    AdaptiveGrid(min_item_width: 120, max_columns: 4, spacing: 12, max_item_width: 160) {
      Card { Text("One") }
      Card { Text("Two") }
      Card { Text("Three") }
      Card { Text("Four") }
      Card { Text("Five") }
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("adaptive.ame", source).unwrap()),
        Viewport {
            width: 900,
            height: 420,
        },
    )
    .unwrap();
    let grid_id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::AdaptiveGrid { .. })
    })
    .expect("adaptive grid should exist");
    // The report itself resolves the grid from the painted width.
    let report = harness.measurement_report().unwrap();
    let measured = report
        .nodes
        .iter()
        .find(|node| node.id == grid_id)
        .and_then(|node| node.adaptive_grid.as_ref())
        .expect("adaptive grid should report resolved metrics");
    assert_eq!(measured.columns, 4, "{measured:?}");
    assert!(measured.item_width <= 160.0, "{measured:?}");

    let width = harness.layout_metrics(grid_id).unwrap().bounds[2];
    let metrics = ame_ui::layout::AdaptiveGridMetrics::resolve(width, 120, Some(160), 4, 12, 5)
        .expect("valid spec");
    // 900px wide shell minus chrome: four 120px-minimum columns fit; the
    // optional 160px cap limits the resolved item width.
    assert_eq!(metrics.columns, 4, "resolved metrics: {metrics:?}");

    // Narrow the viewport: only two columns fit 2x120 + spacing.
    harness
        .resize(Viewport {
            width: 320,
            height: 420,
        })
        .unwrap();
    let grid_id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::AdaptiveGrid { .. })
    })
    .unwrap();
    let width = harness.layout_metrics(grid_id).unwrap().bounds[2];
    let metrics = ame_ui::layout::AdaptiveGridMetrics::resolve(width, 120, Some(160), 4, 12, 5)
        .expect("valid spec");
    assert_eq!(metrics.columns, 2, "narrow metrics: {metrics:?}");
    let _ = AdaptiveGridSpec::default();
}

struct Preview(pub ame_ui::lang::AmeRuntime);

impl App for Preview {
    fn window_config(&self) -> ame_ui::app::WindowConfig {
        self.0.window.clone()
    }

    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        self.0.embedded_view().expect("preview app should compile")
    }

    fn on_event(&mut self, event: &ame_ui::event::AmeEvent) {
        self.0.on_event(event);
    }

    fn set_virtual_list_ranges(
        &mut self,
        ranges: &std::collections::HashMap<String, std::ops::Range<usize>>,
    ) {
        ame_ui::app::App::set_virtual_list_ranges(&mut self.0, ranges);
    }
}

#[test]
fn color_picker_drags_update_the_bound_color() {
    let source = r##"
app Palette {
  window { title: "Palette" size: 420, 360 min_size: 320, 240 }
  bind accent: String = "#3355FF";
  view {
    ColorPicker(accent)
  }
}
"##;
    let mut harness = UiTestHarness::new(
        Preview(compile("palette.ame", source).unwrap()),
        Viewport {
            width: 420,
            height: 360,
        },
    )
    .unwrap();
    let picker = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::ColorPicker { .. })
    })
    .expect("color picker should exist");
    let bounds = harness.layout_metrics(picker).unwrap().bounds;
    let x = f64::from(bounds[0] + bounds[2] * 0.9);
    let y = f64::from(bounds[1] + 10.0);
    // Drag inside the saturation/value field near the top-right: saturated,
    // bright color under the hue base.
    assert!(
        harness.drag_color_picker_to(picker, x, y).unwrap(),
        "the drag should reach the picker"
    );
    let picked = harness
        .app()
        .0
        .state("accent")
        .cloned()
        .unwrap_or(ame_ui::lang::Value::String(String::new()));
    let color = match &picked {
        ame_ui::lang::Value::String(color) => color.clone(),
        other => panic!("accent should stay a String, got {other:?}"),
    };
    assert!(
        ame_ui::view::is_valid_hex_color(&color),
        "picked value {color} must stay #RRGGBB"
    );
    assert_ne!(
        color.to_ascii_uppercase(),
        "#3355FF",
        "the drag must change the color"
    );
    let _ = harness.last_frame_stages();
}

#[test]
fn date_picker_navigation_and_day_selection() {
    let source = r#"
app Planner {
  window { title: "Planner" size: 420, 420 min_size: 320, 240 }
  bind due_date: String = "2026-11-07";
  view {
    DatePicker(due_date)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("planner.ame", source).unwrap()),
        Viewport {
            width: 420,
            height: 420,
        },
    )
    .unwrap();
    let picker = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::DatePicker { .. })
    })
    .expect("date picker should exist");
    let bounds = harness.layout_metrics(picker).unwrap().bounds;
    let origin_x = f64::from(bounds[0] + 4.0);
    let header_y = f64::from(bounds[1] + 4.0);

    // The header shows November 2026 (the bound date's month).
    harness.click_at(origin_x + 8.0, header_y + 13.0).unwrap();
    // Clicking "prev" moves to October; clicking a day in October picks a
    // real calendar date even though the bound date was in November.
    let grid_y = header_y + 28.0;
    harness.click_at(origin_x + 8.0, grid_y + 52.0).unwrap();
    let picked = harness
        .app()
        .0
        .state("due_date")
        .cloned()
        .unwrap_or(ame_ui::lang::Value::String(String::new()));
    let date = match &picked {
        ame_ui::lang::Value::String(date) => date.clone(),
        other => panic!("due_date should stay a String, got {other:?}"),
    };
    assert!(
        date.starts_with("2026-10-"),
        "after navigating to October the picked day must land in October: {date}"
    );
}

#[test]
fn virtual_list_grid_mode_resolves_columns_and_extents() {
    let source = r#"
app GridFeed {
  window { title: "Grid feed" size: 900, 420 min_size: 320, 240 }
  record Item { id: Int; name: String; }
  bind items: List<Item> = [
    { id: 1, name: "One" },
    { id: 2, name: "Two" },
    { id: 3, name: "Three" },
    { id: 4, name: "Four" },
    { id: 5, name: "Five" },
  ];
  view {
    VirtualList(items, item, key: id, height: 240, row_height: 80, overscan: 2,
      min_item_width: 180, max_columns: 3, spacing: 10) {
      Card { Text("{item.name}") }
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("grid_feed.ame", source).unwrap()),
        Viewport {
            width: 900,
            height: 420,
        },
    )
    .unwrap();
    let grid_id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::VirtualList { grid: Some(_), .. })
    })
    .expect("grid virtual list should exist");
    let metrics = harness.layout_metrics(grid_id).unwrap();
    assert!(metrics.bounds[3] <= 240.0, "{metrics:?}");

    // The measurement report resolves the painted column count.
    let report = harness.measurement_report().unwrap();
    let measured = report
        .nodes
        .iter()
        .find(|node| node.id == grid_id)
        .and_then(|node| node.adaptive_grid.as_ref())
        .expect("grid virtual list should report metrics");
    assert_eq!(measured.columns, 3, "{measured:?}");
    // Five items in three columns: the leading spacer plus two windowed items
    // and one trailing spacer must keep the grid rows consistent.
    assert!(measured.item_width > 0.0);
}

#[test]
fn text_raster_diagnostics_report_ink_centering_and_clipping() {
    let source = r#"
app InkProbe {
  window { title: "Ink" size: 420, 360 min_size: 320, 240 }
  view {
    VStack(spacing: 8) {
      Title("Centered heading")
      Text("short")
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("ink.ame", source).unwrap()),
        Viewport {
            width: 420,
            height: 360,
        },
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let heading = report
        .text_rasters
        .iter()
        .find(|raster| raster.ink_pixels > 0)
        .expect("the title should produce glyph ink");
    assert!(
        heading.clipped_pixels == 0,
        "an unconstrained title must not clip: {heading:?}"
    );
    assert!(
        heading
            .ink_center_delta_px
            .is_some_and(|delta| delta[1].abs() < 40.0),
        "the heading's ink should sit near its raster center: {heading:?}"
    );
    assert!(heading.raster_size[0] > 0);
}

#[test]
fn accordion_toggles_bodies_without_touching_siblings() {
    let source = r#"
app Faq {
  window { title: "FAQ" size: 420, 420 min_size: 320, 240 }
  view {
    VStack(spacing: 8) {
      Accordion("Billing", expanded: true) {
        Text("Billed monthly")
      }
      Accordion("Privacy") {
        Text("Data stays on device")
      }
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("faq.ame", source).unwrap()),
        Viewport {
            width: 420,
            height: 420,
        },
    )
    .unwrap();
    fn accordion_ids(node: &ViewNode, output: &mut Vec<ame_ui::view::ViewId>) {
        if matches!(node.kind, ViewKind::Accordion { .. }) {
            output.push(node.id);
        }
        for child in &node.children {
            accordion_ids(child, output);
        }
    }
    let mut ids = Vec::new();
    accordion_ids(&harness.tree().root, &mut ids);
    assert_eq!(ids.len(), 2);
    let first_open = harness.layout_metrics(ids[0]).unwrap().bounds[3];
    let second_closed = harness.layout_metrics(ids[1]).unwrap().bounds[3];
    assert!(
        first_open > second_closed + 10.0,
        "the default-open section must be taller than the collapsed one: {first_open} vs {second_closed}"
    );

    // Click the second (collapsed) header: it opens; the first stays open.
    let second = harness.layout_metrics(ids[1]).unwrap().bounds;
    harness
        .click_at(f64::from(second[0] + 20.0), f64::from(second[1] + 18.0))
        .unwrap();
    let second_open = harness.layout_metrics(ids[1]).unwrap().bounds[3];
    assert!(
        second_open > second_closed + 10.0,
        "clicking the header must expand the section: {second_open} vs {second_closed}"
    );

    // Click the first header: it collapses back.
    let first = harness.layout_metrics(ids[0]).unwrap().bounds;
    harness
        .click_at(f64::from(first[0] + 20.0), f64::from(first[1] + 18.0))
        .unwrap();
    let first_after = harness.layout_metrics(ids[0]).unwrap().bounds[3];
    assert!(
        first_after < first_open - 10.0,
        "clicking the open header must collapse it: {first_after} vs {first_open}"
    );
}

fn amount(harness: &UiTestHarness<Preview>) -> f64 {
    match harness.app().0.state("amount").cloned() {
        Some(ame_ui::lang::Value::Float(value)) => value,
        other => panic!("amount should stay a Float, got {other:?}"),
    }
}

fn page(harness: &UiTestHarness<Preview>) -> i64 {
    match harness.app().0.state("page").cloned() {
        Some(ame_ui::lang::Value::Int(value)) => value,
        other => panic!("page should stay an Int, got {other:?}"),
    }
}

#[test]
fn stepper_clicks_adjust_the_bound_float_and_clamp_at_the_bounds() {
    let source = r#"
app Quantity {
  window { title: "Quantity" size: 420, 300 min_size: 320, 240 }
  bind amount: Float = 1.0;
  view {
    Stepper(amount, step: 0.5, min: 1.0, max: 2.0)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("quantity.ame", source).unwrap()),
        Viewport {
            width: 420,
            height: 300,
        },
    )
    .unwrap();
    let stepper = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Stepper { .. })
    })
    .expect("stepper should exist");
    let bounds = harness.layout_metrics(stepper).unwrap().bounds;
    let center_y = f64::from(bounds[1] + bounds[3] / 2.0);
    // The −/+ buttons occupy the outermost 28px of the 168px row.
    let minus = (f64::from(bounds[0]) + 14.0, center_y);
    let plus = (f64::from(bounds[0] + bounds[2]) - 14.0, center_y);

    assert_eq!(amount(&harness), 1.0);

    harness.click_at(plus.0, plus.1).unwrap();
    assert_eq!(amount(&harness), 1.5, "the + button must apply the step");
    harness.click_at(plus.0, plus.1).unwrap();
    assert_eq!(amount(&harness), 2.0);
    harness.click_at(plus.0, plus.1).unwrap();
    assert_eq!(
        amount(&harness),
        2.0,
        "the + button must clamp at the declared maximum"
    );
    harness.click_at(minus.0, minus.1).unwrap();
    assert_eq!(amount(&harness), 1.5, "the − button must step back down");
}

#[test]
fn pagination_arrows_page_within_one_to_total() {
    let source = r#"
app Pages {
  window { title: "Pages" size: 420, 300 min_size: 320, 240 }
  bind page: Int = 1;
  bind total: Int = 3;
  view {
    Pagination(page, total)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("pages.ame", source).unwrap()),
        Viewport {
            width: 420,
            height: 300,
        },
    )
    .unwrap();
    let pager = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Pagination { .. })
    })
    .expect("pagination should exist");
    let bounds = harness.layout_metrics(pager).unwrap().bounds;
    let center_y = f64::from(bounds[1] + bounds[3] / 2.0);
    // ◀/▶ occupy the outermost 32px of the 168px row.
    let previous = (f64::from(bounds[0]) + 16.0, center_y);
    let next = (f64::from(bounds[0] + bounds[2]) - 16.0, center_y);

    assert_eq!(page(&harness), 1);

    harness.click_at(next.0, next.1).unwrap();
    assert_eq!(page(&harness), 2, "▶ must advance the bound page state");
    harness.click_at(next.0, next.1).unwrap();
    assert_eq!(page(&harness), 3);
    harness.click_at(next.0, next.1).unwrap();
    assert_eq!(
        page(&harness),
        3,
        "▶ must stop at the declared total page count"
    );
    harness.click_at(previous.0, previous.1).unwrap();
    assert_eq!(page(&harness), 2, "◀ must step the page back down");
    harness.click_at(previous.0, previous.1).unwrap();
    harness.click_at(previous.0, previous.1).unwrap();
    assert_eq!(page(&harness), 1, "◀ must clamp at page 1");
}

#[test]
fn badge_pill_lays_out_to_text_width_and_paints_its_tone() {
    let make_view = || {
        View::VStack(vec![
            View::Badge(ame_ui::view::BadgeView::new("New")),
            View::Badge(
                ame_ui::view::BadgeView::new("Alpha Beta Gamma")
                    .tone(ame_ui::view::BadgeTone::Primary),
            ),
        ])
    };
    let mut harness = UiTestHarness::from_view_factory(
        make_view,
        Viewport {
            width: 240,
            height: 160,
        },
        1.0,
    )
    .unwrap();
    let mut badges = Vec::new();
    fn collect_badges(node: &ViewNode, output: &mut Vec<ame_ui::view::ViewId>) {
        if matches!(node.kind, ViewKind::Badge { .. }) {
            output.push(node.id);
        }
        for child in &node.children {
            collect_badges(child, output);
        }
    }
    collect_badges(&harness.tree().root, &mut badges);
    assert_eq!(badges.len(), 2);
    let short = harness.layout_metrics(badges[0]).unwrap().bounds;
    let long = harness.layout_metrics(badges[1]).unwrap().bounds;
    assert!(
        short[3] >= 22.0,
        "the pill must keep at least the 22px compact height: {short:?}"
    );
    assert!(
        long[2] > short[2],
        "a longer label must measure a wider pill: {long:?} vs {short:?}"
    );

    // The tone fill and label both reach the raster.
    let Ok(snapshot) = harness.capture_snapshot() else {
        return; // no GPU adapter in this environment
    };
    let scale = 1.0_f32; // from_view_factory ran at scale factor 1.0
    let px_x = (long[0] + long[2] / 2.0) * scale;
    let px_y = (long[1] + long[3] / 2.0) * scale;
    let inside = snapshot.get_pixel(px_x as u32, px_y as u32).0;
    let background = Theme::dark().background.to_rgba8().to_u8_array();
    assert!(
        (0..3).any(|channel| inside[channel].abs_diff(background[channel]) > 8),
        "the primary badge fill must differ from the theme background: {inside:?} vs {background:?}"
    );
}

#[test]
fn variable_height_virtual_list_measures_rows_and_reaches_the_end() {
    let source = r#"
app Feed {
  window { title: "Feed" size: 480, 400 min_size: 320, 240 }
  record Item { id: Int; name: String; tall: Bool; }
  bind items: List<Item> = [
    { id: 0, name: "alpha", tall: false },
    { id: 1, name: "bravo", tall: false },
    { id: 2, name: "charlie with a long detail", tall: true },
    { id: 3, name: "delta", tall: false },
    { id: 4, name: "echo", tall: false },
    { id: 5, name: "foxtrot long detail", tall: true },
    { id: 6, name: "golf", tall: false },
    { id: 7, name: "hotel", tall: false },
    { id: 8, name: "india long detail", tall: true },
    { id: 9, name: "juliet", tall: false },
    { id: 10, name: "kilo", tall: false },
    { id: 11, name: "lima", tall: false },
  ];
  view {
    VirtualList(items, item, key: id, height: 200, row_height: 40, overscan: 1,
      variable_height: true) {
      VStack(spacing: 4) {
        Text("{item.name}")
        If(item.tall) { Text("extra detail line for this row") }
      }
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("feed.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 400,
        },
    )
    .unwrap();

    fn mounted_row_ids(node: &ViewNode, output: &mut Vec<i64>) {
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            for child in &node.children {
                if let ame_ui::view::NodePathSegment::Key(ame_ui::view::StableKey::Integer(value)) =
                    child.identity.segments.last().expect("keyed child")
                {
                    output.push(*value);
                }
            }
            return;
        }
        for child in &node.children {
            mounted_row_ids(child, output);
        }
    }
    let mut ids = Vec::new();
    mounted_row_ids(&harness.tree().root, &mut ids);
    assert!(
        ids.contains(&0),
        "the first row must be mounted initially: {ids:?}"
    );
    assert!(
        ids.len() < 12,
        "virtualization must keep only a window mounted: {ids:?}"
    );

    // Variable rows measure their natural height instead of the estimate.
    let mut heights = std::collections::HashMap::new();
    fn collect_row_heights(
        harness: &UiTestHarness<Preview>,
        node: &ViewNode,
        heights: &mut std::collections::HashMap<i64, f32>,
    ) {
        if matches!(node.kind, ViewKind::VirtualList { .. }) {
            for child in &node.children {
                if let ame_ui::view::NodePathSegment::Key(ame_ui::view::StableKey::Integer(value)) =
                    child.identity.segments.last().expect("keyed child")
                {
                    let id = *value;
                    if let Some(metrics) = harness.layout_metrics(child.id) {
                        heights.insert(id, metrics.bounds[3]);
                    }
                }
            }
            return;
        }
        for child in &node.children {
            collect_row_heights(harness, child, heights);
        }
    }
    collect_row_heights(&harness, &harness.tree().root, &mut heights);
    let tall = heights.get(&2).copied().expect("row 2 mounted");
    let short = heights.get(&0).copied().expect("row 0 mounted");
    assert!(
        tall > short + 12.0,
        "the tall row must measure taller than the short one: {tall} vs {short}"
    );

    // Scrolling to the bottom must reach the last row: the extent accounts
    // for measured heights instead of assuming every row is 40px.
    let list_id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::VirtualList { .. })
    })
    .expect("virtual list should exist");
    let list_bounds = harness.layout_metrics(list_id).unwrap().bounds;
    let (sx, sy) = (
        f64::from(list_bounds[0] + list_bounds[2] / 2.0),
        f64::from(list_bounds[1] + list_bounds[3] / 2.0),
    );
    harness.move_pointer(sx, sy).unwrap();
    for _ in 0..24 {
        harness.scroll_at(sx, sy, 0.0, -80.0, true).unwrap();
    }
    ids.clear();
    mounted_row_ids(&harness.tree().root, &mut ids);
    assert!(
        ids.contains(&11),
        "scrolling to the bottom must mount the last row: {ids:?}"
    );
}

#[test]
fn slider_release_and_text_focus_callbacks_commit_once_per_gesture() {
    use ame_ui::view::{SliderView, TextFieldView};
    use std::{cell::RefCell, rc::Rc};

    let releases = Rc::new(RefCell::new(0usize));
    let focus_events = Rc::new(RefCell::new(Vec::<bool>::new()));

    let release_counter = releases.clone();
    let focus_counter = focus_events.clone();
    let mut harness = UiTestHarness::from_view_factory(
        move || {
            let releases = release_counter.clone();
            let focus_events = focus_counter.clone();
            View::VStack(vec![
                View::Slider(
                    SliderView::new(0.5, 0.0, 1.0)
                        .on_change(move |_| {
                            // Counting changes is unnecessary for the contract;
                            // the release callback is what commits undo.
                        })
                        .on_release(move |_| {
                            *releases.borrow_mut() += 1;
                        }),
                ),
                View::TextField(TextFieldView::new("draft", "Notes").on_focus_change(
                    move |focused| {
                        focus_events.borrow_mut().push(focused);
                    },
                )),
            ])
        },
        Viewport {
            width: 300,
            height: 160,
        },
        1.0,
    )
    .unwrap();

    let slider = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Slider { .. })
    })
    .expect("slider should exist");
    assert!(harness.drag_slider_to(slider, 0.25).unwrap());
    assert_eq!(
        *releases.borrow(),
        1,
        "one drag must produce exactly one release commit"
    );
    assert!(harness.drag_slider_to(slider, 0.75).unwrap());
    assert_eq!(*releases.borrow(), 2, "each gesture commits exactly once");

    let field = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::TextField { .. })
    })
    .expect("text field should exist");
    let bounds = harness.layout_metrics(field).unwrap().bounds;
    harness
        .click_at(f64::from(bounds[0] + 10.0), f64::from(bounds[1] + 10.0))
        .unwrap();
    assert_eq!(
        *focus_events.borrow(),
        vec![true],
        "focusing the field must report focus gained"
    );

    // Click empty space below the controls: the field blurs.
    harness.click_at(280.0, 150.0).unwrap();
    assert_eq!(
        *focus_events.borrow(),
        vec![true, false],
        "clicking elsewhere must report focus lost"
    );
}

fn collect_canvas_heights<A: App>(
    harness: &UiTestHarness<A>,
    node: &ViewNode,
    output: &mut Vec<(String, f32)>,
) {
    if let ViewKind::Canvas { canvas_id } = &node.kind
        && let Some(metrics) = harness.layout_metrics(node.id)
    {
        output.push((canvas_id.clone(), metrics.bounds[3]));
    }
    for child in &node.children {
        collect_canvas_heights(harness, child, output);
    }
}

#[test]
fn canvas_slots_honor_declared_fixed_heights() {
    let mut harness = UiTestHarness::from_view_factory(
        || {
            View::VStack(vec![
                View::canvas("waveform").frame(Some(300), Some(168)),
                View::canvas("minimap").frame(Some(300), Some(48)),
            ])
        },
        Viewport {
            width: 360,
            height: 400,
        },
        1.0,
    )
    .unwrap();
    harness.refresh().unwrap();

    let mut heights = Vec::new();
    collect_canvas_heights(&harness, &harness.tree().root, &mut heights);
    eprintln!("DEBUG canvas heights: {heights:?}");
    assert_eq!(heights.len(), 2);
    assert_eq!(heights[0], ("waveform".to_owned(), 168.0));
    assert_eq!(heights[1], ("minimap".to_owned(), 48.0));
}

#[test]
fn timeline_scrub_updates_the_bound_playhead() {
    let source = r#"
app Editor {
  window { title: "Editor" size: 520, 300 min_size: 320, 240 }
  bind playhead: Float = 0.0;
  view {
    Timeline(playhead, duration: 90, height: 96)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("editor.ame", source).unwrap()),
        Viewport {
            width: 520,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let ruler_y = f64::from(bounds[1] + 10.0);

    fn playhead(harness: &UiTestHarness<Preview>) -> f64 {
        match harness.app().0.state("playhead").cloned() {
            Some(ame_ui::lang::Value::Float(value)) => value,
            other => panic!("playhead should stay a Float, got {other:?}"),
        }
    }
    assert_eq!(playhead(&harness), 0.0);

    // With the default 60 px/s zoom and no pan offset, a click 60px into the
    // ruler scrubs to 1.0s.
    harness.click_at(slot_x + 60.0, ruler_y).unwrap();
    assert!(
        (playhead(&harness) - 1.0).abs() < 1e-6,
        "the ruler click must scrub the playhead to 1.0s: {}",
        playhead(&harness)
    );
}

#[test]
fn timeline_pan_then_scrub_accounts_for_the_offset() {
    let source = r#"
app Editor {
  window { title: "Editor" size: 520, 300 min_size: 320, 240 }
  bind playhead: Float = 0.0;
  view {
    Timeline(playhead, duration: 90, height: 96)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("editor.ame", source).unwrap()),
        Viewport {
            width: 520,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let (slot_x, center_y) = (f64::from(bounds[0]), f64::from(bounds[1] + 60.0));

    // Plain wheel pans the track: -60px moves the offset forward 1s at the
    // default 60 px/s zoom.
    assert!(
        harness
            .scroll_timeline_at(slot_x + 30.0, center_y, -60.0, 0.0, false)
            .unwrap(),
        "the timeline must consume plain wheel input for panning"
    );

    // A ruler click 60px in now lands at offset 1s + local 1s = 2s.
    harness
        .click_at(slot_x + 60.0, f64::from(bounds[1] + 10.0))
        .unwrap();
    let playhead = match harness.app().0.state("playhead").cloned() {
        Some(ame_ui::lang::Value::Float(value)) => value,
        other => panic!("playhead should stay a Float, got {other:?}"),
    };
    assert!(
        (playhead - 2.0).abs() < 1e-6,
        "the scrub must account for the pan offset: {playhead}"
    );
}

#[test]
fn timeline_modifier_wheel_zooms_around_the_cursor() {
    let source = r#"
app Editor {
  window { title: "Editor" size: 520, 300 min_size: 320, 240 }
  bind playhead: Float = 0.0;
  view {
    Timeline(playhead, duration: 90, height: 96)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("editor.ame", source).unwrap()),
        Viewport {
            width: 520,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;

    // Zoom in around the 60px mark: the time under the cursor must stay put,
    // so the same pixel afterwards maps to the same time.
    assert!(
        harness
            .scroll_timeline_at(
                f64::from(bounds[0]) + 60.0,
                f64::from(bounds[1]) + 60.0,
                0.0,
                -80.0,
                true
            )
            .unwrap(),
        "the timeline must consume modifier wheel input for zooming"
    );

    // After zooming in by ~20%, clicking at the same ruler pixel scrubs the
    // same time as before the zoom (1.0s at the default 60px/s).
    harness
        .click_at(f64::from(bounds[0]) + 60.0, f64::from(bounds[1] + 10.0))
        .unwrap();
    let playhead = match harness.app().0.state("playhead").cloned() {
        Some(ame_ui::lang::Value::Float(value)) => value,
        other => panic!("playhead should stay a Float, got {other:?}"),
    };
    assert!(
        (playhead - 1.0).abs() < 0.05,
        "zoom must keep the anchored time under the cursor: {playhead}"
    );
}

#[test]
fn timeline_dsl_resolves_marker_and_region_bindings() {
    let source = r#"
app Session {
  window { title: "Session" size: 520, 300 min_size: 320, 240 }
  record Marker { time: Float; label: String; }
  bind playhead: Float = 0.0;
  bind markers: List<Marker> = [
    { time: 30.0, label: "Drop" },
    { time: 60.5, label: "Break" },
  ];
  bind loop_start: Float? = 10.0;
  bind loop_end: Float? = 20.0;
  bind selection_start: Float? = null;
  bind selection_end: Float? = null;
  view {
    Timeline(playhead, duration: 90, height: 96, markers: markers,
      loop_start: loop_start, loop_end: loop_end,
      selection_start: selection_start, selection_end: selection_end)
  }
}
"#;
    let harness = Preview(compile("session.ame", source).unwrap());
    let tree = harness.0.view_tree().expect("session compiles and lowers");
    fn find_timeline(node: &ViewNode) -> Option<&ViewNode> {
        if matches!(node.kind, ViewKind::Timeline { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_timeline)
    }
    let timeline = find_timeline(&tree.root).expect("timeline node exists");
    let ViewKind::Timeline {
        markers,
        loop_region,
        selection,
        ..
    } = &timeline.kind
    else {
        unreachable!("matched timeline");
    };
    assert_eq!(
        markers
            .iter()
            .map(|marker| (marker.time, marker.label.as_str()))
            .collect::<Vec<_>>(),
        [(30.0, "Drop"), (60.5, "Break")]
    );
    assert_eq!(*loop_region, Some((10.0, 20.0)));
    assert_eq!(*selection, None, "null region bindings clear the region");

    // Region bounds outside the duration are rejected with a clear diagnostic.
    let bad = compile(
        "bad.ame",
        &source.replace("loop_end: Float? = 20.0", "loop_end: Float? = 120.0"),
    )
    .expect("parse and type-check succeed; lowering validates regions");
    let error = bad
        .view_tree()
        .expect_err("an out-of-range loop region must fail to lower");
    assert!(
        error.message.contains("must stay within"),
        "the diagnostic must name the range constraint: {error:?}"
    );
}

#[test]
fn timeline_navigation_callbacks_fire_on_scroll_and_pan() {
    use std::sync::{Arc, Mutex};

    let zoom_received = Arc::new(Mutex::new(Vec::<f32>::new()));
    let pan_received = Arc::new(Mutex::new(Vec::<f64>::new()));
    let nav_received = Arc::new(Mutex::new(Vec::<(f32, f64)>::new()));

    let z_clone = Arc::clone(&zoom_received);
    let p_clone = Arc::clone(&pan_received);
    let n_clone = Arc::clone(&nav_received);

    struct SimpleApp {
        z: Arc<Mutex<Vec<f32>>>,
        p: Arc<Mutex<Vec<f64>>>,
        n: Arc<Mutex<Vec<(f32, f64)>>>,
    }

    impl App for SimpleApp {
        fn view(&mut self) -> View {
            let z = Arc::clone(&self.z);
            let p = Arc::clone(&self.p);
            let n = Arc::clone(&self.n);
            View::Timeline(
                ame_ui::view::TimelineView::new(0.0, 100.0, 96)
                    .offset(5.0)
                    .on_zoom(move |val| z.lock().unwrap().push(val))
                    .on_pan(move |val| p.lock().unwrap().push(val))
                    .on_navigation(move |z_val, p_val| n.lock().unwrap().push((z_val, p_val))),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        SimpleApp {
            z: z_clone,
            p: p_clone,
            n: n_clone,
        },
        Viewport {
            width: 500,
            height: 300,
        },
    )
    .unwrap();

    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let center_y = f64::from(bounds[1] + 60.0);

    // Pan via wheel scrolling
    assert!(
        harness
            .scroll_timeline_at(slot_x + 30.0, center_y, -60.0, 0.0, false)
            .unwrap(),
        "timeline must consume plain wheel"
    );

    assert!(
        !pan_received.lock().unwrap().is_empty(),
        "on_pan callback must fire"
    );
    assert!(
        !nav_received.lock().unwrap().is_empty(),
        "on_navigation callback must fire"
    );

    // Zoom via modifier wheel
    assert!(
        harness
            .scroll_timeline_at(slot_x + 30.0, center_y, 0.0, -80.0, true)
            .unwrap(),
        "timeline must consume zoom wheel"
    );

    assert!(
        !zoom_received.lock().unwrap().is_empty(),
        "on_zoom callback must fire"
    );
}

#[test]
fn timeline_beats_axis_and_header_indent_render_aligned_ticks() {
    let source = r#"
app Arranger {
  window { title: "Arranger" size: 640, 300 min_size: 320, 240 }
  bind playhead: Float = 0.0;
  view {
    Timeline(playhead, duration: 60, height: 96, header_indent: 104, bpm: 120.0, time_signature: "4/4")
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("arranger.ame", source).unwrap()),
        Viewport {
            width: 640,
            height: 300,
        },
    )
    .unwrap();

    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let ruler_y = f64::from(bounds[1] + 10.0);

    // Clicking at slot_x + 104px (the exact header indent) should seek to playhead 0.0s.
    harness.click_at(slot_x + 104.0, ruler_y).unwrap();
    let playhead = match harness.app().0.state("playhead").cloned() {
        Some(ame_ui::lang::Value::Float(value)) => value,
        other => panic!("playhead should be a Float, got {other:?}"),
    };
    assert!(
        playhead.abs() < 1e-4,
        "playhead at header_indent (104px) must be 0.0s: {playhead}"
    );

    // At 60px/s zoom (default), 1s later corresponds to 60px past the indent (104 + 60 = 164px).
    harness.click_at(slot_x + 164.0, ruler_y).unwrap();
    let playhead = match harness.app().0.state("playhead").cloned() {
        Some(ame_ui::lang::Value::Float(value)) => value,
        other => panic!("playhead should be a Float, got {other:?}"),
    };
    assert!(
        (playhead - 1.0).abs() < 0.05,
        "playhead at 104 + 60px must be ~1.0s: {playhead}"
    );
}

#[test]
fn timeline_marker_drag_reports_moves_without_scrubbing() {
    use std::sync::{Arc, Mutex};

    let moves = Arc::new(Mutex::new(Vec::<(usize, f64)>::new()));
    let scrubs = Arc::new(Mutex::new(Vec::<f64>::new()));

    struct MarkerApp {
        moves: Arc<Mutex<Vec<(usize, f64)>>>,
        scrubs: Arc<Mutex<Vec<f64>>>,
    }

    impl App for MarkerApp {
        fn view(&mut self) -> View {
            let moves = Arc::clone(&self.moves);
            let scrubs = Arc::clone(&self.scrubs);
            View::Timeline(
                ame_ui::view::TimelineView::new(0.0, 100.0, 96)
                    .zoom(10.0)
                    .markers([
                        ame_ui::view::TimelineMarker::new(20.0, "Verse"),
                        ame_ui::view::TimelineMarker::new(40.0, "Chorus"),
                    ])
                    .on_marker_move(move |index, time| moves.lock().unwrap().push((index, time)))
                    .on_scrub(move |time| scrubs.lock().unwrap().push(time)),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        MarkerApp {
            moves: Arc::clone(&moves),
            scrubs: Arc::clone(&scrubs),
        },
        Viewport {
            width: 500,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let ruler_y = f64::from(bounds[1] + 10.0);

    // Grab the first marker's flag (marker at 200px, flag box 196..240) and
    // drag it to 30 units; the playhead must stay put.
    assert!(
        harness
            .drag_timeline((slot_x + 210.0, ruler_y), (slot_x + 300.0, ruler_y))
            .unwrap(),
        "the marker flag must own the gesture"
    );
    let received = moves.lock().unwrap().clone();
    assert_eq!(received.len(), 1, "one edit per moved value: {received:?}");
    assert_eq!(received[0].0, 0);
    assert!((received[0].1 - 30.0).abs() < 1e-6, "got {received:?}");
    assert!(
        scrubs.lock().unwrap().is_empty(),
        "marker drags must not scrub the playhead"
    );

    // The second marker reports its own index.
    assert!(
        harness
            .drag_timeline((slot_x + 410.0, ruler_y), (slot_x + 450.0, ruler_y))
            .unwrap()
    );
    let received = moves.lock().unwrap().clone();
    assert_eq!(received.len(), 2);
    assert_eq!(received[1].0, 1);
    assert!((received[1].1 - 45.0).abs() < 1e-6, "got {received:?}");

    // A plain click on a flag is a no-op edit, not a scrub.
    harness.click(slot_x + 210.0, ruler_y).unwrap();
    assert!(scrubs.lock().unwrap().is_empty());
}

#[test]
fn timeline_marker_double_click_adds_and_deletes_via_host() {
    use std::sync::{Arc, Mutex};

    let adds = Arc::new(Mutex::new(Vec::<f64>::new()));
    let deletes = Arc::new(Mutex::new(Vec::<usize>::new()));
    let scrubs = Arc::new(Mutex::new(Vec::<f64>::new()));
    let markers = Arc::new(Mutex::new(vec![
        (20.0, "Verse".to_owned()),
        (40.0, "Chorus".to_owned()),
    ]));

    struct MarkerEditApp {
        adds: Arc<Mutex<Vec<f64>>>,
        deletes: Arc<Mutex<Vec<usize>>>,
        scrubs: Arc<Mutex<Vec<f64>>>,
        markers: Arc<Mutex<Vec<(f64, String)>>>,
    }

    impl App for MarkerEditApp {
        fn view(&mut self) -> View {
            let adds = Arc::clone(&self.adds);
            let deletes = Arc::clone(&self.deletes);
            let scrubs = Arc::clone(&self.scrubs);
            let owned_add = Arc::clone(&self.markers);
            let owned_delete = Arc::clone(&self.markers);
            let list = self.markers.lock().unwrap().clone();
            View::Timeline(
                ame_ui::view::TimelineView::new(0.0, 100.0, 96)
                    .zoom(10.0)
                    .markers(
                        list.into_iter()
                            .map(|(time, label)| ame_ui::view::TimelineMarker::new(time, label)),
                    )
                    .on_marker_add(move |time| {
                        adds.lock().unwrap().push(time);
                        owned_add.lock().unwrap().push((time, "New".to_owned()));
                    })
                    .on_marker_delete(move |index| {
                        deletes.lock().unwrap().push(index);
                        let mut list = owned_delete.lock().unwrap();
                        if index < list.len() {
                            list.remove(index);
                        }
                    })
                    .on_scrub(move |time| scrubs.lock().unwrap().push(time)),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        MarkerEditApp {
            adds: Arc::clone(&adds),
            deletes: Arc::clone(&deletes),
            scrubs: Arc::clone(&scrubs),
            markers: Arc::clone(&markers),
        },
        Viewport {
            width: 500,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let ruler_y = f64::from(bounds[1] + 10.0);
    let marker_count = |harness: &UiTestHarness<MarkerEditApp>| -> usize {
        let tree = harness.tree();
        let id = find_kind(&tree.root, |kind| matches!(kind, ViewKind::Timeline { .. }))
            .expect("timeline should exist");
        let node = tree.node(id).expect("timeline node");
        match &node.kind {
            ViewKind::Timeline { markers, .. } => markers.len(),
            _ => unreachable!(),
        }
    };

    // Double-click the empty ruler at 30 units: the first click scrubs, the
    // second requests an add and the host appends the marker.
    harness.click(slot_x + 300.0, ruler_y).unwrap();
    let scrubs_after_first = scrubs.lock().unwrap().len();
    assert!(scrubs_after_first > 0, "the first ruler click scrubs");
    harness.click(slot_x + 300.0, ruler_y).unwrap();
    assert_eq!(*adds.lock().unwrap(), vec![30.0]);
    assert!(deletes.lock().unwrap().is_empty());
    assert_eq!(
        scrubs.lock().unwrap().len(),
        scrubs_after_first,
        "the adding click must not scrub again"
    );
    assert_eq!(marker_count(&harness), 3, "the host-owned list grew");
    assert_eq!(markers.lock().unwrap()[2].0, 30.0);

    // Double-click the new flag (index 2 at 300px): the host removes it.
    harness.click(slot_x + 310.0, ruler_y).unwrap();
    harness.click(slot_x + 310.0, ruler_y).unwrap();
    assert_eq!(*deletes.lock().unwrap(), vec![2]);
    assert_eq!(marker_count(&harness), 2);
    assert_eq!(
        scrubs.lock().unwrap().len(),
        scrubs_after_first,
        "flag double-clicks never scrub"
    );

    // Two single clicks on different flags are not a double-click: the 4px
    // distance window resets, so nothing is deleted.
    harness.click(slot_x + 210.0, ruler_y).unwrap();
    harness.click(slot_x + 410.0, ruler_y).unwrap();
    assert_eq!(*deletes.lock().unwrap(), vec![2]);
    // Clicking the second flag again completes a double-click on it (index 1).
    harness.click(slot_x + 410.0, ruler_y).unwrap();
    assert_eq!(*deletes.lock().unwrap(), vec![2, 1]);
    assert_eq!(marker_count(&harness), 1);

    // The remaining flag (index 0) deletes the same way, then the empty ruler
    // accepts a fresh double-click add.
    harness.click(slot_x + 210.0, ruler_y).unwrap();
    harness.click(slot_x + 210.0, ruler_y).unwrap();
    assert_eq!(*deletes.lock().unwrap(), vec![2, 1, 0]);
    assert_eq!(marker_count(&harness), 0);
    harness.click(slot_x + 300.0, ruler_y).unwrap();
    harness.click(slot_x + 300.0, ruler_y).unwrap();
    assert_eq!(*adds.lock().unwrap(), vec![30.0, 30.0]);
    assert_eq!(marker_count(&harness), 1);
}

#[test]
fn timeline_loop_region_drag_resizes_and_moves() {
    use std::sync::{Arc, Mutex};

    let changes = Arc::new(Mutex::new(Vec::<(f64, f64)>::new()));

    struct LoopApp {
        changes: Arc<Mutex<Vec<(f64, f64)>>>,
    }

    impl App for LoopApp {
        fn view(&mut self) -> View {
            let changes = Arc::clone(&self.changes);
            View::Timeline(
                ame_ui::view::TimelineView::new(0.0, 100.0, 96)
                    .zoom(10.0)
                    .loop_region(20.0, 40.0)
                    .on_loop_region_change(move |start, end| {
                        changes.lock().unwrap().push((start, end))
                    }),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        LoopApp {
            changes: Arc::clone(&changes),
        },
        Viewport {
            width: 500,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let ruler_y = f64::from(bounds[1] + 10.0);
    let track_y = f64::from(bounds[1] + 60.0);

    // Ruler boundary handles resize the region.
    assert!(
        harness
            .drag_timeline((slot_x + 200.0, ruler_y), (slot_x + 150.0, ruler_y))
            .unwrap()
    );
    assert!(
        harness
            .drag_timeline((slot_x + 400.0, ruler_y), (slot_x + 450.0, ruler_y))
            .unwrap()
    );
    // Dragging the painted band in the track area moves the whole region,
    // preserving the grab offset; far drags clamp at the duration edge.
    assert!(
        harness
            .drag_timeline((slot_x + 300.0, track_y), (slot_x + 350.0, track_y))
            .unwrap()
    );
    assert!(
        harness
            .drag_timeline((slot_x + 300.0, track_y), (slot_x + 2000.0, track_y))
            .unwrap()
    );
    // The start handle cannot cross the end handle.
    assert!(
        harness
            .drag_timeline((slot_x + 200.0, ruler_y), (slot_x + 500.0, ruler_y))
            .unwrap()
    );

    let received = changes.lock().unwrap().clone();
    let expected = [
        (15.0, 40.0),
        (20.0, 45.0),
        (25.0, 45.0),
        (80.0, 100.0),
        (40.0, 40.0),
    ];
    assert_eq!(received.len(), expected.len(), "got {received:?}");
    for ((start, end), (want_start, want_end)) in received.iter().zip(expected) {
        assert!(
            (start - want_start).abs() < 1e-6 && (end - want_end).abs() < 1e-6,
            "got {received:?}, wanted {expected:?}"
        );
    }
}

#[test]
fn timeline_selection_drag_wins_overlapping_loop_band() {
    use std::sync::{Arc, Mutex};

    let selections = Arc::new(Mutex::new(Vec::<(f64, f64)>::new()));
    let loops = Arc::new(Mutex::new(Vec::<(f64, f64)>::new()));

    struct RegionApp {
        selections: Arc<Mutex<Vec<(f64, f64)>>>,
        loops: Arc<Mutex<Vec<(f64, f64)>>>,
    }

    impl App for RegionApp {
        fn view(&mut self) -> View {
            let selections = Arc::clone(&self.selections);
            let loops = Arc::clone(&self.loops);
            View::Timeline(
                ame_ui::view::TimelineView::new(0.0, 100.0, 96)
                    .zoom(10.0)
                    .loop_region(20.0, 40.0)
                    .selection(20.0, 40.0)
                    .on_selection_change(move |start, end| {
                        selections.lock().unwrap().push((start, end))
                    })
                    .on_loop_region_change(move |start, end| {
                        loops.lock().unwrap().push((start, end))
                    }),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        RegionApp {
            selections: Arc::clone(&selections),
            loops: Arc::clone(&loops),
        },
        Viewport {
            width: 500,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let ruler_y = f64::from(bounds[1] + 10.0);
    let track_y = f64::from(bounds[1] + 60.0);

    // The selection band paints above the loop band, so its interior owns
    // overlapping track drags.
    assert!(
        harness
            .drag_timeline((slot_x + 300.0, track_y), (slot_x + 350.0, track_y))
            .unwrap()
    );
    let received = selections.lock().unwrap().clone();
    assert_eq!(received.len(), 1);
    assert!(
        (received[0].0 - 25.0).abs() < 1e-6 && (received[0].1 - 45.0).abs() < 1e-6,
        "got {received:?}"
    );
    assert!(loops.lock().unwrap().is_empty());

    // Coincident ruler edges keep the documented loop-first priority.
    assert!(
        harness
            .drag_timeline((slot_x + 200.0, ruler_y), (slot_x + 150.0, ruler_y))
            .unwrap()
    );
    let received = loops.lock().unwrap().clone();
    assert_eq!(received.len(), 1);
    assert!(
        (received[0].0 - 15.0).abs() < 1e-6 && (received[0].1 - 40.0).abs() < 1e-6,
        "got {received:?}"
    );
    assert_eq!(selections.lock().unwrap().len(), 1);
}

#[test]
fn timeline_beats_domain_scrubs_in_beats_independent_of_tempo() {
    let source = r#"
app Arranger {
  window { title: "Arranger" size: 640, 300 min_size: 320, 240 }
  bind playhead: Float = 0.0;
  view {
    Timeline(playhead, duration: 64, height: 96, header_indent: 104, zoom: 60.0, beats_domain: "4/4")
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("arranger.ame", source).unwrap()),
        Viewport {
            width: 640,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let node = harness.tree().node(timeline).expect("timeline node");
    assert!(
        matches!(
            node.kind,
            ViewKind::Timeline {
                axis: ame_ui::view::TimelineTimeAxis::BeatsDomain {
                    numerator: 4,
                    denominator: 4,
                },
                ..
            }
        ),
        "the DSL must lower beats_domain to the pure beat axis"
    );
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let ruler_y = f64::from(bounds[1] + 10.0);
    let playhead = |harness: &UiTestHarness<Preview>| match harness.app().0.state("playhead") {
        Some(ame_ui::lang::Value::Float(value)) => *value,
        other => panic!("playhead should be a Float, got {other:?}"),
    };

    // 60px per beat: the indent origin is beat 0 and +120px is beat 2. No BPM
    // is involved anywhere, so any tempo map on the host side stays aligned.
    harness.click_at(slot_x + 104.0, ruler_y).unwrap();
    assert!(playhead(&harness).abs() < 1e-6);
    harness.click_at(slot_x + 104.0 + 120.0, ruler_y).unwrap();
    assert!(
        (playhead(&harness) - 2.0).abs() < 1e-6,
        "playhead must be 2 beats at +120px"
    );

    // In 6/8 a measure spans 3 quarter-note beats (180px at 60px/beat).
    let source_68 = source.replace("beats_domain: \"4/4\"", "beats_domain: [6, 8]");
    let mut harness = UiTestHarness::new(
        Preview(compile("arranger68.ame", &source_68).unwrap()),
        Viewport {
            width: 640,
            height: 300,
        },
    )
    .unwrap();
    let timeline = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Timeline { .. })
    })
    .expect("timeline should exist");
    let bounds = harness.layout_metrics(timeline).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let ruler_y = f64::from(bounds[1] + 10.0);
    harness.click_at(slot_x + 104.0 + 180.0, ruler_y).unwrap();
    let value = match harness.app().0.state("playhead") {
        Some(ame_ui::lang::Value::Float(value)) => *value,
        other => panic!("playhead should be a Float, got {other:?}"),
    };
    assert!(
        (value - 3.0).abs() < 1e-6,
        "one 6/8 measure must be 3 beats, got {value}"
    );

    // beats_domain is mutually exclusive with the constant-BPM axis options.
    let conflict = compile(
        "conflict.ame",
        &source.replace("beats_domain: \"4/4\"", "beats_domain: \"4/4\", bpm: 120.0"),
    );
    let error = conflict.expect_err("bpm + beats_domain must be rejected");
    assert!(
        error.message.contains("mutually exclusive"),
        "the diagnostic must name the conflict: {error:?}"
    );
}

#[test]
fn command_palette_typing_and_enter_invoke_commands() {
    use std::sync::{Arc, Mutex};

    let queries = Arc::new(Mutex::new(Vec::<String>::new()));
    let chosen = Arc::new(Mutex::new(Vec::<String>::new()));

    struct PaletteApp {
        queries: Arc<Mutex<Vec<String>>>,
        chosen: Arc<Mutex<Vec<String>>>,
    }

    impl App for PaletteApp {
        fn view(&mut self) -> View {
            let queries = Arc::clone(&self.queries);
            let chosen = Arc::clone(&self.chosen);
            View::CommandPalette(
                ame_ui::view::CommandPaletteView::new([
                    ame_ui::view::CommandEntry::new("file.save", "Save Project").with_hint("⌘S"),
                    ame_ui::view::CommandEntry::new("file.open", "Open Project…"),
                    ame_ui::view::CommandEntry::new("render.export", "Export Render"),
                ])
                .action_id("palette.run")
                .on_query(move |query| queries.lock().unwrap().push(query))
                .on_change(move |command_id| chosen.lock().unwrap().push(command_id)),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        PaletteApp {
            queries: Arc::clone(&queries),
            chosen: Arc::clone(&chosen),
        },
        Viewport {
            width: 600,
            height: 480,
        },
    )
    .unwrap();
    let palette = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::CommandPalette { .. })
    })
    .expect("palette should exist");
    let bounds = harness.layout_metrics(palette).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let top_y = f64::from(bounds[1]);
    let query_y = top_y + 20.0;

    // Clicking the query row focuses it; typing notifies on_query per edit.
    harness.click(slot_x + 40.0, query_y).unwrap();
    assert!(harness.type_text("save").unwrap());
    let received = queries.lock().unwrap().clone();
    assert_eq!(received.last().map(String::as_str), Some("save"));

    // Enter commits the highlighted (top-ranked) command.
    assert!(
        harness
            .press_key("Named(Enter)", ame_ui::event::KeyModifiers::default())
            .unwrap()
    );
    let committed = chosen.lock().unwrap().clone();
    assert_eq!(committed, vec!["file.save"], "got {committed:?}");

    // Clicking a result row commits it directly.
    harness.click(slot_x + 40.0, top_y + 44.0 + 16.0).unwrap();
    let committed = chosen.lock().unwrap().clone();
    assert_eq!(committed.len(), 2, "got {committed:?}");
    assert_eq!(committed[1], "file.save");
}

#[test]
fn command_palette_recent_history_ranks_empty_query() {
    use std::sync::{Arc, Mutex};

    let chosen = Arc::new(Mutex::new(Vec::<String>::new()));

    struct PaletteApp {
        chosen: Arc<Mutex<Vec<String>>>,
    }

    impl App for PaletteApp {
        fn view(&mut self) -> View {
            let chosen = Arc::clone(&self.chosen);
            View::CommandPalette(
                ame_ui::view::CommandPaletteView::new([
                    ame_ui::view::CommandEntry::new("file.save", "Save Project"),
                    ame_ui::view::CommandEntry::new("file.open", "Open Project…"),
                    ame_ui::view::CommandEntry::new("render.export", "Export Render"),
                ])
                .action_id("palette.run")
                .on_change(move |command_id| chosen.lock().unwrap().push(command_id)),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        PaletteApp {
            chosen: Arc::clone(&chosen),
        },
        Viewport {
            width: 600,
            height: 480,
        },
    )
    .unwrap();
    let palette = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::CommandPalette { .. })
    })
    .expect("palette should exist");
    let bounds = harness.layout_metrics(palette).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let top_y = f64::from(bounds[1]);

    // Focus, find Export by typing, and commit it with Enter.
    harness.click(slot_x + 40.0, top_y + 20.0).unwrap();
    assert!(harness.type_text("export").unwrap());
    assert!(
        harness
            .press_key("Named(Enter)", ame_ui::event::KeyModifiers::default())
            .unwrap()
    );
    assert_eq!(chosen.lock().unwrap().clone(), vec!["render.export"]);

    // Escape clears the query; the empty-query list now ranks history first,
    // so Enter re-commits Export instead of the first declared command.
    assert!(
        harness
            .press_key("Named(Escape)", ame_ui::event::KeyModifiers::default())
            .unwrap()
    );
    assert!(
        harness
            .press_key("Named(Enter)", ame_ui::event::KeyModifiers::default())
            .unwrap()
    );
    assert_eq!(
        chosen.lock().unwrap().clone(),
        vec!["render.export", "render.export"]
    );

    // Clicking the first result row also commits the most recent command.
    harness.click(slot_x + 40.0, top_y + 44.0 + 16.0).unwrap();
    let committed = chosen.lock().unwrap().clone();
    assert_eq!(committed.len(), 3, "got {committed:?}");
    assert_eq!(committed[2], "render.export");

    // Committing a different command moves it to the front of the history.
    assert!(harness.type_text("save").unwrap());
    assert!(
        harness
            .press_key("Named(Enter)", ame_ui::event::KeyModifiers::default())
            .unwrap()
    );
    assert!(
        harness
            .press_key("Named(Escape)", ame_ui::event::KeyModifiers::default())
            .unwrap()
    );
    assert!(
        harness
            .press_key("Named(Enter)", ame_ui::event::KeyModifiers::default())
            .unwrap()
    );
    let committed = chosen.lock().unwrap().clone();
    assert_eq!(committed.len(), 5, "got {committed:?}");
    assert_eq!(committed[3], "file.save");
    assert_eq!(committed[4], "file.save");
}

#[test]
fn command_palette_dsl_lowers_to_schema_valid_tree() {
    let source = r#"
app Tools {
  window { title: "Tools" size: 640, 480 min_size: 320, 240 }
  action run_command;
  view {
    CommandPalette(action: run_command, placeholder: "Search commands…") {
      Command("file.save", "Save Project", hint: "⌘S")
      Command("file.open", "Open Project…")
    }
  }
}
"#;
    let runtime = compile("tools.ame", source).unwrap();
    let tree = runtime.view_tree().expect("the DSL lowers");
    let palette = find_kind(&tree.root, |kind| {
        matches!(kind, ViewKind::CommandPalette { .. })
    })
    .expect("the DSL must lower CommandPalette");
    let node = tree.node(palette).unwrap();
    match &node.kind {
        ViewKind::CommandPalette {
            commands,
            action_id,
            placeholder,
        } => {
            assert_eq!(commands.len(), 2);
            assert_eq!(commands[0].id, "file.save");
            assert_eq!(commands[0].hint.as_deref(), Some("⌘S"));
            assert_eq!(action_id.as_deref(), Some("run_command"));
            assert_eq!(placeholder.as_deref(), Some("Search commands…"));
        }
        other => panic!("expected a command palette, got {other:?}"),
    }
}

#[test]
fn diff_dsl_lowers_resolves_rows_and_paints_both_modes() {
    use ame_ui::view::DiffRow;
    let source = r#"
app Patch {
  window { title: "Patch" size: 720, 480 min_size: 320, 240 }
  bind old_text: String = "fn main() {\n    let count = 0;\n}";
  bind new_text: String = "fn main() {\n    let count = 1;\n}";
  view {
    VStack(spacing: 8) {
      Diff(old_text, new_text, mode: split)
      Diff(old_text, new_text, mode: unified)
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("patch.ame", source).unwrap()),
        Viewport {
            width: 720,
            height: 480,
        },
    )
    .unwrap();
    let diffs = collect_kinds(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::Diff { .. })
    });
    assert_eq!(diffs.len(), 2, "both modes must lower");
    for id in diffs {
        let node = harness.tree().node(id).unwrap();
        match &node.kind {
            ViewKind::Diff { rows, .. } => {
                assert_eq!(rows.len(), 4, "equal, delete, insert, equal: {rows:?}");
                assert!(
                    rows.iter().any(|row| matches!(
                        row,
                        DiffRow::Insert { line, .. }
                            if !line.highlights.is_empty()
                    )),
                    "the changed word must carry a highlight"
                );
            }
            other => panic!("expected diff, got {other:?}"),
        }
    }
    // Both modes must paint without errors in headless rendering.
    harness.refresh().unwrap();
}

/// Collects every node whose kind satisfies `predicate`, in tree order.
fn collect_kinds(node: &ViewNode, predicate: fn(&ViewKind) -> bool) -> Vec<ame_ui::view::ViewId> {
    let mut found = Vec::new();
    if predicate(&node.kind) {
        found.push(node.id);
    }
    for child in &node.children {
        found.extend(collect_kinds(child, predicate));
    }
    found
}

#[test]
fn font_picker_dsl_lists_families_and_click_selects() {
    let source = r#"
app Fonts {
  window { title: "Fonts" size: 480, 360 min_size: 320, 240 }
  bind font_family: String = "";
  action font_changed;
  view {
    FontPicker(font_family, action: font_changed)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("fonts.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 360,
        },
    )
    .unwrap();
    let picker = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::FontPicker { .. })
    })
    .expect("font picker lowers");
    let bounds = harness.layout_metrics(picker).unwrap().bounds;
    // The runtime font system always exposes at least one family, so the
    // first row must carry a non-empty name through the click path.
    let first_click = (f64::from(bounds[0]) + 60.0, f64::from(bounds[1]) + 20.0);
    // Clicking the first row may or may not change the binding (it depends
    // on whether that family already equals the binding), but it must not
    // panic and the picker must paint.
    let _ = harness.click(first_click.0, first_click.1);
    harness.refresh().unwrap();
    assert!(
        harness.tree().node(picker).is_some(),
        "the picker survives interactions"
    );
}

#[test]
fn gradient_picker_dsl_round_trips_css_binding() {
    let source = r#"
app Theme2 {
  window { title: "Theme2" size: 480, 200 min_size: 320, 160 }
  bind gradient_css: String = "linear-gradient(90deg, 0% #FF6905, 100% #30D158)";
  action gradient_changed;
  view {
    GradientPicker(gradient_css, action: gradient_changed)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("theme2.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 200,
        },
    )
    .unwrap();
    let picker = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::GradientPicker { .. })
    })
    .expect("gradient picker lowers");
    let node = harness.tree().node(picker).unwrap();
    match &node.kind {
        ViewKind::GradientPicker { angle, stops, .. } => {
            assert_eq!(*angle, 90);
            assert_eq!(stops.len(), 2);
            assert_eq!(stops[0].color, "#FF6905");
            assert_eq!(stops[1].position, 100.0);
        }
        other => panic!("expected gradient picker, got {other:?}"),
    }
    harness.refresh().unwrap();

    // Invalid CSS in the binding fails lowering with a diagnostic.
    let broken = source.replace(
        "linear-gradient(90deg, 0% #FF6905, 100% #30D158)",
        "not-a-gradient",
    );
    let error = match compile("broken.ame", &broken) {
        Ok(runtime) => runtime.view_tree().expect_err("invalid CSS must fail"),
        Err(error) => error,
    };
    assert!(
        error.message.contains("linear-gradient"),
        "the diagnostic must name the expected form: {error:?}"
    );
}

#[test]
fn curve_editor_dsl_round_trips_json_binding() {
    let source = r#"
app Curves {
  window { title: "Curves" size: 480, 320 min_size: 320, 240 }
  bind curve_json: String = "[[0.0,0.0],[0.3,0.9],[1.0,1.0]]";
  action curve_changed;
  view {
    CurveEditor(curve_json, action: curve_changed)
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("curves.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 320,
        },
    )
    .unwrap();
    let editor = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::CurveEditor { .. })
    })
    .expect("curve editor lowers");
    let node = harness.tree().node(editor).unwrap();
    match &node.kind {
        ViewKind::CurveEditor { points, .. } => {
            assert_eq!(points.len(), 3);
            assert_eq!(points[1].x, 0.3);
            assert_eq!(points[1].y, 0.9);
        }
        other => panic!("expected curve editor, got {other:?}"),
    }
    harness.refresh().unwrap();

    let error = match compile(
        "broken_curve.ame",
        &source.replace("[[0.0,0.0],[0.3,0.9],[1.0,1.0]]", "[[0.1,0.0],[1.0,1.0]]"),
    ) {
        Ok(runtime) => runtime
            .view_tree()
            .expect_err("unpinned endpoints must fail"),
        Err(error) => error,
    };
    assert!(
        error.message.contains("[[x, y]"),
        "the diagnostic must name the expected form: {error:?}"
    );
}

#[test]
fn file_read_and_file_write_actions_round_trip_files() {
    use ame_ui::lang::Value;
    let directory = std::env::temp_dir().join("ame_file_io_test");
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("project.txt");
    std::fs::write(&path, "hello ame\n").unwrap();
    let path_string = path.to_string_lossy().into_owned();

    let source = format!(
        r#"
app Files {{
  window {{ title: "Files" size: 480, 320 min_size: 320, 240 }}
  bind project_path: String = "{path_string}";
  bind project_content: String? = null;
  bind save_status: Bool? = null;
  action load {{
    file_read: {{ path: project_path, into: project_content }}
  }}
  action save {{
    file_write: {{ path: project_path, from: project_content, status: save_status }}
  }}
  view {{
    Text("{{project_path}}")
  }}
}}
"#
    );
    let mut runtime = compile("files.ame", &source).unwrap();
    runtime.invoke_action("load").unwrap();
    match runtime.state("project_content") {
        Some(Value::Optional(Some(content))) => {
            let Value::String(content) = content.as_ref() else {
                panic!("expected String content");
            };
            assert_eq!(content, "hello ame\n");
        }
        other => panic!("expected Some(String), got {other:?}"),
    }

    // Modify the content state through a write action and read it back.
    let mut runtime = compile("files2.ame", &source).unwrap();
    runtime.invoke_action("load").unwrap();
    // Simulate an edit by writing through the save action after changing the
    // binding via the public state API? Binding writes go through actions;
    // instead rewrite the file and confirm the status binding reports it.
    runtime.invoke_action("save").unwrap();
    match runtime.state("save_status") {
        Some(Value::Optional(Some(boxed))) if matches!(boxed.as_ref(), Value::Bool(true)) => {}
        other => panic!("expected successful write status, got {other:?}"),
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello ame\n");

    // Missing files read as null.
    let missing = source.replace(
        &path_string,
        &directory.join("missing.txt").to_string_lossy(),
    );
    let mut runtime = compile("files3.ame", &missing).unwrap();
    runtime.invoke_action("load").unwrap();
    assert!(
        matches!(
            runtime.state("project_content"),
            Some(Value::Optional(None))
        ),
        "missing files read as null, got {:?}",
        runtime.state("project_content")
    );

    // Validation errors: wrong types are rejected at compile time.
    let bad = source.replace(
        "bind project_content: String? = null;",
        "bind project_content: Int? = null;",
    );
    let error = compile("bad.ame", &bad)
        .and_then(|runtime| runtime.view_tree().map(|_| runtime))
        .unwrap_err();
    assert!(
        error.message.contains("String? or String"),
        "the diagnostic must name the type: {error:?}"
    );
    std::fs::remove_dir_all(&directory).ok();
}

struct NarrowCardApp(std::rc::Rc<std::cell::Cell<bool>>);

impl App for NarrowCardApp {
    fn view(&mut self) -> View {
        let clicked = std::rc::Rc::clone(&self.0);
        View::Card(vec![View::Button(
            Button("A very wide button label for clip testing".to_owned())
                .on_press(move |_| clicked.set(true)),
        )])
        .frame(Some(80), Some(80))
    }
}

#[test]
fn card_clips_overflowing_children_paint_and_hit() {
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut harness = UiTestHarness::new(
        NarrowCardApp(std::rc::Rc::clone(&clicked)),
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .unwrap();
    let clips = harness.paint_clips().unwrap();
    assert!(
        clips
            .iter()
            .any(|clip| clip.visible_bounds[2] < clip.bounds[2]),
        "the overflowing button must report a horizontal paint clip under the narrow card: {clips:?}"
    );
    // Click far beyond the card's right edge but still inside the button's
    // intrinsic width: the clip hides that part of the button from hit testing.
    let report = harness.measurement_report().unwrap();
    let (bounds, _) = report
        .nodes
        .iter()
        .find(|node| node.kind == "button")
        .and_then(|node| node.geometry.map(|g| (g.bounds, g.center)))
        .unwrap_or_else(|| panic!("button node missing from report: {report:?}"));
    let mid_y = bounds[1] + bounds[3] / 2.0;
    let clip_right = report
        .nodes
        .iter()
        .find(|node| node.kind == "card")
        .and_then(|node| node.geometry.map(|g| g.bounds[0] + g.bounds[2]))
        .unwrap_or(80.0);
    assert!(
        bounds[0] + bounds[2] > clip_right,
        "button must overflow the card: button ends at {} > {clip_right}",
        bounds[0] + bounds[2]
    );
    let outside_x = f64::from(clip_right + 6.0);
    assert!(
        !harness.click_at(outside_x, f64::from(mid_y)).unwrap(),
        "clipped-out region of the button must not dispatch the action"
    );
    assert!(!clicked.get(), "clicked via a clipped-out hit region");
    assert!(
        harness
            .click_at(f64::from(bounds[0] + 4.0), f64::from(mid_y))
            .unwrap(),
        "left half of the button must still dispatch the action"
    );
    assert!(clicked.get());
}

struct NarrowFrameApp(std::rc::Rc<std::cell::Cell<bool>>);

impl App for NarrowFrameApp {
    fn view(&mut self) -> View {
        let clicked = std::rc::Rc::clone(&self.0);
        View::Button(
            Button("A very wide button label for frame clip testing".to_owned())
                .on_press(move |_| clicked.set(true)),
        )
        .frame(Some(80), None)
    }
}

/// 明示 width の Frame は transform 退避のためクリップしない（REQ-358 の transform bleed
/// を守るための判断。明示 Frame での content spill は残件）
#[test]
fn explicit_width_frame_does_not_clip_for_transform_bleed() {
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut harness = UiTestHarness::new(
        NarrowFrameApp(std::rc::Rc::clone(&clicked)),
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .unwrap();
    // The button intentionally paints and hit-tests beyond the declared
    // 80px width: `.scale(2.0)` relies on the same bleed for its painted
    // surface, and REQ-358 taps in painted-but-not-laid-out regions must
    // keep working. Card clipping is the bounded alternative (REQ-203).
    let clips = harness.paint_clips().unwrap();
    assert!(clips.is_empty(), "explicit Frames must not clip: {clips:?}");
    let report = harness.measurement_report().unwrap();
    let [button_x, button_y, button_w, button_h] = report
        .nodes
        .iter()
        .find(|node| node.kind == "button")
        .and_then(|node| node.geometry.map(|g| g.bounds))
        .unwrap_or_else(|| panic!("button node missing from report: {report:?}"));
    let mid_y = button_y + button_h / 2.0;
    assert!(
        button_x + button_w > 80.0,
        "probe requires an overflowing button"
    );
    assert!(harness.click_at(84.0, f64::from(mid_y)).unwrap());
}

struct HeightOnlyFrameApp;

impl App for HeightOnlyFrameApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Text(
            "Short text that would normally ellipsize or wrap".to_owned(),
        )])
        .frame(None, Some(16))
    }
}

#[test]
fn height_only_frame_does_not_clip_horizontally() {
    let mut harness = UiTestHarness::new(
        HeightOnlyFrameApp,
        Viewport {
            width: 400,
            height: 200,
        },
    )
    .unwrap();
    let clips = harness.paint_clips().unwrap();
    assert!(
        !clips
            .iter()
            .any(|clip| clip.visible_bounds[2] < clip.bounds[2] && clip.visible_bounds[2] > 400.0),
        "a height-only Frame must not clip horizontal content: {clips:?}"
    );
}

struct PressablePassthroughApp;

impl App for PressablePassthroughApp {
    fn view(&mut self) -> View {
        View::Button(
            Button("Nav")
                .secondary()
                .content(View::Text("Item".to_owned())),
        )
    }
}

#[test]
fn pressable_content_is_placed_without_forced_padding() {
    let mut harness = UiTestHarness::new(
        PressablePassthroughApp,
        Viewport {
            width: 320,
            height: 180,
        },
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let button = report
        .nodes
        .iter()
        .find(|node| node.kind == "button")
        .and_then(|node| node.geometry.map(|g| g.bounds))
        .unwrap_or_else(|| panic!("button missing from report: {report:?}"));
    let text = report
        .nodes
        .iter()
        .find(|node| node.kind == "text")
        .and_then(|node| node.geometry.map(|g| g.bounds))
        .unwrap_or_else(|| panic!("text missing from report: {report:?}"));
    assert_eq!(
        text[0], button[0],
        "pressable child must start at the button origin, not after forced padding"
    );
}

#[test]
fn foreach_row_card_stays_compact() {
    let source = r#"
app ForEachRowMeasure {
  window { title: "Measure" size: 480, 320 min_size: 300, 220 }
  theme dark;
  record Row { id: Int; label: String; done: Bool; }
  bind rows: List<Row> = [ { id: 1, label: "Close the window", done: false } ];
  action noop {}
  view {
    Padding(12) {
      VStack(spacing: 8) {
        ForEach(rows, row, key: id) {
          Card {
            HStack(spacing: 8) {
              Checkbox("t-{row.id}", row.done, action: noop)
              Text(row.label)
            }
          }
        }
      }
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("foreach_row.ame", source).unwrap()),
        Viewport {
            width: 480,
            height: 320,
        },
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let card = report
        .nodes
        .iter()
        .find(|node| node.kind == "card")
        .and_then(|node| node.geometry.map(|g| g.bounds))
        .unwrap_or_else(|| panic!("card node missing from report: {report:?}"));
    assert!(
        card[3] < 80.0,
        "single-line row card should stay compact (~52-60px), not blow out to 150px like in the original REQ-180 report: {card:?}"
    );
}

#[test]
fn command_palette_ime_preedit_composes_then_commit_reaches_query() {
    use std::sync::{Arc, Mutex};

    let queries = Arc::new(Mutex::new(Vec::<String>::new()));
    let chosen = Arc::new(Mutex::new(Vec::<String>::new()));

    struct PaletteApp {
        queries: Arc<Mutex<Vec<String>>>,
        chosen: Arc<Mutex<Vec<String>>>,
    }

    impl App for PaletteApp {
        fn view(&mut self) -> View {
            let queries = Arc::clone(&self.queries);
            let chosen = Arc::clone(&self.chosen);
            View::CommandPalette(
                ame_ui::view::CommandPaletteView::new([
                    ame_ui::view::CommandEntry::new("file.save", "Save Project"),
                    ame_ui::view::CommandEntry::new("file.open", "Open Project…"),
                    ame_ui::view::CommandEntry::new("render.export", "Export Render"),
                ])
                .action_id("palette.run")
                .on_query(move |query| queries.lock().unwrap().push(query))
                .on_change(move |command_id| chosen.lock().unwrap().push(command_id)),
            )
        }
    }

    let mut harness = UiTestHarness::new(
        PaletteApp {
            queries: Arc::clone(&queries),
            chosen: Arc::clone(&chosen),
        },
        Viewport {
            width: 600,
            height: 480,
        },
    )
    .unwrap();
    let palette = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::CommandPalette { .. })
    })
    .expect("palette should exist");
    let bounds = harness.layout_metrics(palette).unwrap().bounds;
    let slot_x = f64::from(bounds[0]);
    let query_y = f64::from(bounds[1]) + 20.0;

    // Focus the query row through a canvas click mirroring pointer-down.
    harness.click(slot_x + 40.0, query_y).unwrap();
    // IME preedit composes without committing.
    assert!(
        harness
            .ime_preedit("にほん".to_owned(), Some((0, "にほん".len())))
            .unwrap(),
        "preedit must reach the palette when it is focused"
    );
    assert_eq!(
        queries.lock().unwrap().last().map(String::as_str),
        None,
        "preedit alone must not dispatch on_query"
    );
    // Committing delivers the committed text as the query and fires on_query.
    assert!(harness.ime_commit("日本").unwrap());
    let received = queries.lock().unwrap().clone();
    assert_eq!(received.last().map(String::as_str), Some("日本"));
}
