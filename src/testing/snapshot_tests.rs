use super::{UiTestHarness, compare_snapshots, contrast_weighted_centroid, save_snapshot_png};
use std::time::Duration;

#[test]
fn visual_mass_centroid_weights_stronger_contrast_more_heavily() {
    let mut image = image::RgbaImage::from_pixel(10, 10, image::Rgba([0, 0, 0, 255]));
    for y in 4..6 {
        for x in 1..3 {
            image.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
        }
        for x in 7..9 {
            image.put_pixel(x, y, image::Rgba([128, 128, 128, 255]));
        }
    }
    let (centroid, mass, pixels) =
        contrast_weighted_centroid(&image, [0, 0, 10, 10], [0, 0, 0, 255]);
    let centroid = centroid.unwrap();
    assert!((centroid[0] - 4.0).abs() < 0.01);
    assert!((centroid[1] - 5.0).abs() < 0.01);
    assert!(mass > 1_500.0);
    assert_eq!(pixels, 8);

    let (empty, mass, pixels) =
        contrast_weighted_centroid(&image, [20, 20, 30, 30], [0, 0, 0, 255]);
    assert_eq!(empty, None);
    assert_eq!(mass, 0.0);
    assert_eq!(pixels, 0);
}

#[test]
fn material_presets_change_actual_headless_pixels() {
    use crate::{
        app::Viewport,
        view::{MaterialKind, MaterialSpec, StackAxis, View},
    };

    fn tile(spec: MaterialSpec) -> View {
        View::Material {
            spec,
            child: Box::new(View::Text(" ".into()).frame(Some(112), Some(76))),
        }
    }

    let mut harness = UiTestHarness::from_view_factory(
        || View::Stack {
            axis: StackAxis::Horizontal,
            spacing: 24,
            children: vec![
                tile(MaterialSpec::default()),
                tile(MaterialSpec {
                    kind: MaterialKind::Bloom,
                    ..MaterialSpec::default()
                }),
                tile(MaterialSpec {
                    kind: MaterialKind::Neumorphic,
                    elevation: 16.0,
                    light_angle: 45.0,
                    ..MaterialSpec::default()
                }),
                tile(MaterialSpec {
                    kind: MaterialKind::MeshGradient,
                    ..MaterialSpec::default()
                }),
            ],
        },
        Viewport {
            width: 640,
            height: 128,
        },
        1.0,
    )
    .expect("material comparison should build a headless view");
    let ids = harness
        .tree()
        .root
        .children
        .iter()
        .map(|node| node.id)
        .collect::<Vec<_>>();
    let bounds = ids
        .iter()
        .map(|id| harness.layout_bounds(*id).expect("material tile bounds"))
        .collect::<Vec<_>>();
    let image = harness
        .capture_snapshot()
        .expect("the production GPU path should render the material comparison");

    let [base_x, base_y, base_width, base_height] = bounds[0];
    for (index, [x, y, width, height]) in bounds.iter().copied().enumerate().skip(1) {
        let compare_width = base_width.min(width).floor() as u32;
        let compare_height = base_height.min(height).floor() as u32;
        let mut changed_pixels = 0;
        for dy in 0..compare_height {
            for dx in 0..compare_width {
                let base =
                    image.get_pixel((base_x + dx as f32) as u32, (base_y + dy as f32) as u32);
                let actual = image.get_pixel((x + dx as f32) as u32, (y + dy as f32) as u32);
                if base
                    .0
                    .iter()
                    .zip(actual.0.iter())
                    .any(|(left, right)| left.abs_diff(*right) > 5)
                {
                    changed_pixels += 1;
                }
            }
        }
        assert!(
            changed_pixels > 0,
            "material preset {} must alter pixels beyond the plain glass baseline ({base_x},{base_y} {base_width}x{base_height} vs {x},{y} {width}x{height})",
            index
        );
    }
}

#[test]
fn navigation_item_icon_and_label_have_balanced_visual_centers() {
    use crate::{app::Viewport, view::View};

    fn find_icon(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, crate::view::ViewKind::Svg { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_icon)
    }
    for scale_factor in [1.0, 2.0] {
        let mut harness = UiTestHarness::from_view_factory(
            || {
                View::navigation_item(
                    "Library",
                    crate::view::Icon("home", 20).unwrap(),
                    280,
                    true,
                    "sidebar",
                    "library",
                    "open_library",
                )
            },
            Viewport {
                width: 360,
                height: 120,
            },
            scale_factor,
        )
        .unwrap();
        let report = harness.measurement_report().unwrap();
        let label_node = report
            .nodes
            .iter()
            .find(|node| node.label.as_deref() == Some("Library"))
            .unwrap();
        let label_bounds = label_node.geometry.unwrap().bounds;
        let label_raster = report
            .text_rasters
            .iter()
            .find(|raster| raster.node == label_node.id)
            .unwrap();
        let label_centroid = label_raster.ink_centroid_px.unwrap();
        let label_center_px = label_bounds[1] * scale_factor + label_centroid[1];
        let icon_id = find_icon(&harness.tree().root).unwrap();
        let icon_mass = harness.visual_mass_metrics(icon_id).unwrap();
        let icon_center_px = icon_mass.centroid_px.unwrap()[1];
        assert!(
            icon_mass.contributing_pixels > 0,
            "the SVG icon should contribute visible pixels to the optical balance measurement"
        );
        assert!(
            (icon_center_px - label_center_px).abs() <= 2.0,
            "navigation icon and label visual centers differ at {scale_factor}x: icon={icon_center_px:.2}, label={label_center_px:.2}"
        );
    }
}

#[test]
fn app_font_registry_is_loaded_before_headless_text_rendering() {
    use crate::{
        app::{App, Viewport, WindowConfig},
        font::FontRegistry,
        view::View,
    };

    struct FontFixture {
        fonts: FontRegistry,
        family: String,
    }

    impl App for FontFixture {
        fn window_config(&self) -> WindowConfig {
            WindowConfig::default()
        }

        fn font_family(&self) -> Option<&str> {
            Some(&self.family)
        }

        fn font_data(&self) -> Vec<&[u8]> {
            self.fonts.font_data()
        }

        fn view(&mut self) -> View {
            View::Text("Ame Mono 0123456789".into())
        }
    }

    let mut fonts = FontRegistry::default();
    fonts
        .load_font(include_bytes!(
            "../../tests/fixtures/fonts/FiraMono-Medium.ttf"
        ))
        .unwrap();
    let mut harness = UiTestHarness::new(
        FontFixture {
            fonts,
            family: "Fira Mono".into(),
        },
        Viewport {
            width: 320,
            height: 80,
        },
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let raster = report
        .text_rasters
        .first()
        .expect("the app text should be shaped by the renderer");
    assert!(
        raster.ink_pixels > 0,
        "registered font should draw visible glyphs"
    );
}

#[test]
fn overflowing_scrollbar_thumb_is_visible_in_the_rendered_snapshot() {
    use crate::{
        app::{App, Viewport},
        view::View,
    };

    struct LongScroll;
    impl App for LongScroll {
        fn view(&mut self) -> View {
            View::ScrollView {
                height: 160,
                follow_bottom: false,
                scroll_to: None,
                id: None,
                children: vec![View::Frame {
                    width: None,
                    height: Some(640),
animation: None,
                    child: Box::new(View::Spacer),
                }],
            }
        }
    }

    let mut harness = UiTestHarness::new(
        LongScroll,
        Viewport {
            width: 360,
            height: 240,
        },
    )
    .unwrap();
    for scale_factor in [1.0, 1.5, 2.0] {
        harness.set_scale_factor(scale_factor).unwrap();
        let report = harness.measurement_report().unwrap();
        let scroll = report
            .nodes
            .iter()
            .find(|node| node.kind.to_ascii_lowercase().contains("scroll"))
            .expect("scroll view should be present in the measurement report");
        let [x, y, width, _height] = scroll.geometry.unwrap().bounds;
        let snapshot = harness.capture_snapshot().unwrap();
        let physical = |logical: f32| (logical * scale_factor) as u32;
        // The vertical scrollbar now lives within its clipped viewport; sample
        // the inner rail and the nearby content area on its left.
        let thumb_pixel = snapshot.get_pixel(physical(x + width - 3.0), physical(y + 12.0));
        let adjacent_pixel = snapshot.get_pixel(physical(x + width - 12.0), physical(y + 12.0));

        assert_ne!(
            thumb_pixel, adjacent_pixel,
            "the thumb center should render differently from the nearby background at {scale_factor}x"
        );
    }
}

#[test]
fn navigation_push_back_cycles_keep_the_view_tree_bounded() {
    use crate::{
        app::{App, State, StateContext, Viewport},
        navigation::NavigationStack,
        view::{Easing, StableKey, View},
    };

    struct NavigationFixture {
        history: State<NavigationStack<u32>>,
    }

    impl App for NavigationFixture {
        fn view(&mut self) -> View {
            let history = self.history.get();
            let (outgoing, incoming) = history.transition_direction().offsets(640);
            View::keyed_zstack(
                history
                    .routes()
                    .iter()
                    .enumerate()
                    .filter_map(|(index, route)| {
                        let active = index == history.current_index();
                        let outgoing_page = Some(index) == history.transition_from_index();
                        if !active && !outgoing_page {
                            return None;
                        }
                        let inactive = if outgoing_page { outgoing } else { incoming };
                        Some((
                            StableKey::from(route.to_string()),
                            View::Text(format!("Page {route}")).navigation_page(
                                active,
                                inactive,
                                180,
                                Easing::EaseOutCubic,
                            ),
                        ))
                    }),
            )
        }
    }

    fn count_nodes(node: &crate::view::ViewNode) -> usize {
        1 + node.children.iter().map(count_nodes).sum::<usize>()
    }

    let context = StateContext::default();
    let mut harness = UiTestHarness::new(
        NavigationFixture {
            history: context.state(NavigationStack::new(0)),
        },
        Viewport {
            width: 640,
            height: 360,
        },
    )
    .unwrap();

    let mut settled_count = None;
    for route in 1..=1_000 {
        harness
            .app_mut()
            .history
            .update(|history| history.push(route));
        harness.rebuild().unwrap();
        harness.app_mut().history.update(|history| {
            assert!(history.back());
        });
        harness.rebuild().unwrap();

        let node_count = count_nodes(&harness.tree().root);
        if let Some(expected) = settled_count {
            assert_eq!(
                node_count, expected,
                "tree grew after navigation cycle {route}"
            );
        } else {
            settled_count = Some(node_count);
        }
        assert_eq!(harness.app().history.get().history_len(), 2);
        let (position_tweens, opacity_tweens) =
            harness.renderer.position_opacity_animation_counts();
        assert!(
            position_tweens <= 2,
            "position animation state grew after navigation cycle {route}"
        );
        assert!(
            opacity_tweens <= 2,
            "opacity animation state grew after navigation cycle {route}"
        );
    }
}

#[test]
fn pointer_leave_cancels_a_drag_before_a_late_pointer_up() {
    use crate::{
        app::Viewport,
        view::{ButtonView, View, ViewId, ViewKind, ViewNode},
    };

    fn find_drag_source(node: &ViewNode) -> Option<ViewId> {
        if matches!(node.kind, ViewKind::DragSource { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_drag_source)
    }

    let mut harness = UiTestHarness::from_view_factory(
        || {
            View::drag_source(
                "move_item",
                "item-1",
                View::Button(ButtonView::new("Move item")),
            )
        },
        Viewport {
            width: 240,
            height: 120,
        },
        1.0,
    )
    .unwrap();
    let source = find_drag_source(&harness.tree().root).unwrap();
    let bounds = harness.renderer.layout_bounds(source).unwrap();
    let origin = harness.renderer.layout_origin().unwrap();
    let x = f64::from(origin[0] + bounds[0] + bounds[2] * 0.5);
    let y = f64::from(origin[1] + bounds[1] + bounds[3] * 0.5);
    assert!(harness.renderer.begin_pointer_drag(x, y));
    assert!(harness.renderer.update_pointer_drag(x + 8.0, y).is_some());

    harness.pointer_leave().unwrap();

    assert!(!harness.renderer.pointer_drag_active());
    let (was_drag, drop_action) = harness.renderer.end_pointer_drag(x + 8.0, y);
    assert!(!was_drag);
    assert!(drop_action.is_none());
}

#[test]
fn snapshot_png_writer_creates_parent_directories_and_round_trips() {
    let path = std::env::temp_dir()
        .join(format!("ameui-snapshot-{}", std::process::id()))
        .join("nested")
        .join("baseline.png");
    let image = image::RgbaImage::from_pixel(3, 2, image::Rgba([24, 48, 96, 255]));

    save_snapshot_png(&image, &path).unwrap();

    assert_eq!(image::open(&path).unwrap().to_rgba8(), image);
    std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap()).unwrap();
}

#[test]
fn button_hover_background_transitions_through_intermediate_colors() {
    use crate::{
        app::{App, Viewport},
        view::{Button, View},
    };

    struct HoverButton;
    impl App for HoverButton {
        fn view(&mut self) -> View {
            View::Button(Button("Hover me"))
        }
    }

    let mut harness = UiTestHarness::new(
        HoverButton,
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    let button = harness.find_button("Hover me").unwrap();
    let initial = harness.capture_snapshot().unwrap();
    let [x, y, width, height] = harness.button_bounds(button).unwrap();
    harness
        .move_pointer(f64::from(x + width * 0.5), f64::from(y + height * 0.5))
        .unwrap();
    harness
        .advance_animation_time(Duration::from_millis(90))
        .unwrap();
    let middle = harness.capture_snapshot().unwrap();
    harness
        .advance_animation_time(Duration::from_millis(150))
        .unwrap();
    let hovered = harness.capture_snapshot().unwrap();

    assert!(
        compare_snapshots(&initial, &middle, 0)
            .unwrap()
            .changed_pixels
            > 0
    );
    assert!(
        compare_snapshots(&middle, &hovered, 0)
            .unwrap()
            .changed_pixels
            > 0
    );
    assert!(
        compare_snapshots(&initial, &hovered, 0)
            .unwrap()
            .changed_pixels
            > 0
    );
}

#[test]
fn scale_changes_painted_pixels_and_hit_test_bounds() {
    use crate::{
        app::Viewport,
        view::{Button, View},
    };
    let viewport = Viewport {
        width: 320,
        height: 180,
    };
    let mut normal =
        UiTestHarness::from_view_factory(|| View::Button(Button("Scale me")), viewport, 1.0)
            .unwrap();
    let mut enlarged = UiTestHarness::from_view_factory(
        || View::Button(Button("Scale me")).scale(1.25),
        viewport,
        1.0,
    )
    .unwrap();
    let normal_id = normal.find_button("Scale me").unwrap();
    let enlarged_id = enlarged.find_button("Scale me").unwrap();
    let normal_bounds = normal.button_bounds(normal_id).unwrap();
    let enlarged_bounds = enlarged.button_bounds(enlarged_id).unwrap();
    assert!((enlarged_bounds[2] / normal_bounds[2] - 1.25).abs() < 0.01);
    assert!((enlarged_bounds[3] / normal_bounds[3] - 1.25).abs() < 0.01);
    let normal_image = normal.capture_snapshot().unwrap();
    let enlarged_image = enlarged.capture_snapshot().unwrap();
    let visual_mass = normal.visual_mass_metrics(normal_id).unwrap();
    assert_eq!(visual_mass.node, normal_id);
    assert!(visual_mass.centroid_px.is_some());
    assert!(visual_mass.contributing_pixels > 0);
    assert!(visual_mass.is_centered(24.0));
    assert!(
        compare_snapshots(&normal_image, &enlarged_image, 0)
            .unwrap()
            .changed_pixels
            > 0
    );

    let mut hidpi =
        UiTestHarness::from_view_factory(|| View::Button(Button("Scale me")), viewport, 2.0)
            .unwrap();
    let hidpi_id = hidpi.find_button("Scale me").unwrap();
    let hidpi_image = hidpi.capture_snapshot().unwrap();
    let hidpi_mass = hidpi.visual_mass_metrics(hidpi_id).unwrap();
    assert_eq!(hidpi_image.dimensions(), (640, 360));
    assert!(hidpi_mass.contributing_pixels > 0);
    assert!(
        hidpi_mass.is_centered(24.0),
        "HiDPI pixel centroid should use native physical scene coordinates: {hidpi_mass:?}"
    );
}

#[test]
fn headless_scale_can_change_repeatedly_without_changing_logical_layout() {
    use crate::{app::Viewport, view::View};

    let mut harness = UiTestHarness::from_view_factory(
        || View::Text("Retina scale check".to_owned()),
        Viewport {
            width: 360,
            height: 180,
        },
        1.0,
    )
    .unwrap();
    let text_id = harness.tree().root.id;
    let logical_bounds = harness.layout_bounds(text_id).unwrap();
    let one_x = harness.measurement_report().unwrap().text_rasters[0].raster_size;

    harness.set_scale_factor(2.0).unwrap();
    assert_eq!(harness.scale_factor(), 2.0);
    let two_x = harness.measurement_report().unwrap().text_rasters[0].raster_size;
    assert_eq!(harness.layout_bounds(text_id).unwrap(), logical_bounds);
    assert!(two_x[0] > one_x[0] && two_x[1] > one_x[1]);

    harness.set_scale_factor(1.5).unwrap();
    assert_eq!(harness.scale_factor(), 1.5);
    let one_and_half_x = harness.measurement_report().unwrap().text_rasters[0].raster_size;
    assert_eq!(harness.layout_bounds(text_id).unwrap(), logical_bounds);
    assert!(one_and_half_x[0] > one_x[0] && one_and_half_x[1] > one_x[1]);
    assert!(one_and_half_x[0] < two_x[0] && one_and_half_x[1] < two_x[1]);
}

#[test]
fn visual_mass_uses_transformed_subtree_bounds_for_pixel_analysis() {
    use crate::app::{App, Viewport};

    let mut harness = UiTestHarness::from_view_factory(
        || {
            crate::view::View::HStack(vec![
                crate::view::View::Text("X".into()),
                crate::view::View::Spacer,
            ])
            .frame(Some(200), Some(80))
            .scale(1.2)
        },
        Viewport {
            width: 320,
            height: 180,
        },
        1.0,
    )
    .unwrap();
    let report = harness.measurement_report().unwrap();
    let node = report
        .nodes
        .iter()
        .find(|node| node.label.as_deref() == Some("X"))
        .unwrap();
    let id = node.id;
    let bounds = node.visual_bounds.unwrap();
    let expected_bounds = [
        (bounds[0] * harness.scale_factor).floor() as i64,
        (bounds[1] * harness.scale_factor).floor() as i64,
        ((bounds[0] + bounds[2]) * harness.scale_factor).ceil() as i64,
        ((bounds[1] + bounds[3]) * harness.scale_factor).ceil() as i64,
    ];
    let snapshot = harness.capture_snapshot().unwrap();
    let background = harness.app.theme().background.to_rgba8();
    let (expected_centroid, _, _) = contrast_weighted_centroid(
        &snapshot,
        expected_bounds,
        [background.r, background.g, background.b, background.a],
    );
    let geometry_bounds = node.geometry.unwrap().bounds;
    let layout_bounds = [
        (geometry_bounds[0] * harness.scale_factor).floor() as i64,
        (geometry_bounds[1] * harness.scale_factor).floor() as i64,
        ((geometry_bounds[0] + geometry_bounds[2]) * harness.scale_factor).ceil() as i64,
        ((geometry_bounds[1] + geometry_bounds[3]) * harness.scale_factor).ceil() as i64,
    ];
    let (layout_crop_centroid, _, _) = contrast_weighted_centroid(
        &snapshot,
        layout_bounds,
        [background.r, background.g, background.b, background.a],
    );
    let metrics = harness.visual_mass_metrics(id).unwrap();

    let actual = metrics.centroid_px.unwrap_or_else(|| {
        panic!("the subtree has visible contrast: node={node:?}, metrics={metrics:?}")
    });
    let expected = expected_centroid.expect("the transformed subtree has visible contrast");
    assert!(
        layout_crop_centroid.is_none_or(|layout_crop| {
            (layout_crop[0] - expected[0]).abs() > 0.1 || (layout_crop[1] - expected[1]).abs() > 0.1
        }),
        "fixture must expose the bias caused by cropping to layout bounds"
    );
    assert!(
        (actual[0] - expected[0]).abs() < 0.01 && (actual[1] - expected[1]).abs() < 0.01,
        "the centroid should include the full transformed subtree bounds: actual={actual:?}, expected={expected:?}, metrics={metrics:?}"
    );
    assert_eq!(
        metrics.center_delta_px,
        Some([
            actual[0] - metrics.bounds_px[0] as f32 - metrics.bounds_px[2] as f32 * 0.5,
            actual[1] - metrics.bounds_px[1] as f32 - metrics.bounds_px[3] as f32 * 0.5,
        ]),
        "visual offset must be reported relative to the untransformed layout slot"
    );
}

#[test]
fn headless_pointer_motion_updates_hover_and_dispatches_host_events() {
    use crate::{
        app::{App, Viewport},
        event::AmeEvent,
        view::{Button, View},
    };
    use std::cell::Cell;
    use std::rc::Rc;

    struct PointerApp(Rc<Cell<u32>>);
    impl App for PointerApp {
        fn view(&mut self) -> View {
            View::Button(Button("Hover target"))
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if matches!(event, AmeEvent::PointerMoved { .. } | AmeEvent::PointerLeft) {
                self.0.set(self.0.get() + 1);
            }
        }
    }

    let events = Rc::new(Cell::new(0));
    let mut harness = UiTestHarness::new(
        PointerApp(Rc::clone(&events)),
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    let button = harness.find_button("Hover target").unwrap();
    let [x, y, width, height] = harness.button_bounds(button).unwrap();

    assert!(
        harness
            .move_pointer(f64::from(x + width * 0.5), f64::from(y + height * 0.5))
            .unwrap()
    );
    assert_eq!(events.get(), 1);
    assert!(harness.pointer_leave().unwrap());
    assert_eq!(events.get(), 2);
    assert!(harness.move_pointer(f64::NAN, 10.0).is_err());
}

#[test]
fn hover_action_fires_once_on_entry_and_once_on_exit() {
    use crate::{
        app::{App, Viewport},
        event::AmeEvent,
        view::{View, ViewId},
    };
    use std::{cell::RefCell, rc::Rc};

    struct HoverActionApp(Rc<RefCell<Vec<(ViewId, String)>>>);
    impl App for HoverActionApp {
        fn view(&mut self) -> View {
            View::Text("Hover me".into())
                .on_hover(Some("show_controls".into()), Some("hide_controls".into()))
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked {
                target, action_id, ..
            } = event
            {
                self.0.borrow_mut().push((*target, action_id.clone()));
            }
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let mut harness = UiTestHarness::new(
        HoverActionApp(Rc::clone(&events)),
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    let bounds = harness.layout_metrics(ViewId(0)).unwrap().bounds;
    let point = (
        f64::from(bounds[0] + bounds[2] * 0.5),
        f64::from(bounds[1] + bounds[3] * 0.5),
    );
    harness.move_pointer(point.0, point.1).unwrap();
    harness.move_pointer(point.0, point.1).unwrap();
    assert_eq!(
        events.borrow().as_slice(),
        [(ViewId(0), "show_controls".into())]
    );
    harness.pointer_leave().unwrap();
    assert_eq!(
        events.borrow().as_slice(),
        [
            (ViewId(0), "show_controls".into()),
            (ViewId(0), "hide_controls".into())
        ]
    );
}

#[test]
fn focus_action_fires_for_keyboard_focus_entry_and_exit() {
    use crate::{
        app::{App, Viewport},
        event::AmeEvent,
        view::{ButtonView, View, ViewId},
    };
    use std::{cell::RefCell, rc::Rc};

    struct FocusActionApp(Rc<RefCell<Vec<(ViewId, String)>>>);
    impl App for FocusActionApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                View::Button(ButtonView::new("First"))
                    .on_focus(Some("focus_enter".into()), Some("focus_exit".into())),
                View::Button(ButtonView::new("Second")),
            ])
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked {
                target, action_id, ..
            } = event
            {
                self.0.borrow_mut().push((*target, action_id.clone()));
            }
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let mut harness = UiTestHarness::new(
        FocusActionApp(Rc::clone(&events)),
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    assert!(harness.tab(false));
    assert_eq!(
        events.borrow().as_slice(),
        &[(ViewId(1), "focus_enter".into())]
    );
    assert!(harness.tab(false));
    assert_eq!(
        events.borrow().as_slice(),
        &[
            (ViewId(1), "focus_enter".into()),
            (ViewId(1), "focus_exit".into())
        ]
    );
}

#[test]
fn focus_action_exit_is_delivered_when_its_focused_subtree_is_removed() {
    use crate::{
        app::{App, Viewport},
        event::AmeEvent,
        view::{ButtonView, View},
    };
    use std::{cell::RefCell, rc::Rc};

    struct RemovingFocusApp {
        show_first: bool,
        events: Rc<RefCell<Vec<String>>>,
    }
    impl App for RemovingFocusApp {
        fn view(&mut self) -> View {
            View::VStack(vec![
                if self.show_first {
                    View::Button(ButtonView::new("First"))
                        .on_focus(Some("focus_enter".into()), Some("focus_exit".into()))
                } else {
                    View::Spacer
                },
                View::Button(ButtonView::new("Second")),
            ])
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if let AmeEvent::ActionInvoked { action_id, .. } = event {
                self.events.borrow_mut().push(action_id.clone());
                if action_id == "focus_enter" {
                    self.show_first = false;
                }
            }
        }
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let mut harness = UiTestHarness::new(
        RemovingFocusApp {
            show_first: true,
            events: Rc::clone(&events),
        },
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    assert!(harness.tab(false));
    assert_eq!(events.borrow().as_slice(), &["focus_enter"]);
    harness.refresh().unwrap();
    assert_eq!(events.borrow().as_slice(), &["focus_enter", "focus_exit"]);
}

#[test]
fn headless_drag_and_drop_dispatches_typed_source_and_target_events() {
    use crate::{
        app::{App, Viewport},
        event::{ActionValue, AmeEvent, DropPosition},
        view::{ButtonView, View, ViewId, ViewKind},
    };
    use std::{cell::RefCell, rc::Rc};

    struct DragApp(Rc<RefCell<Vec<AmeEvent>>>);
    impl App for DragApp {
        fn view(&mut self) -> View {
            View::HStack(vec![
                View::drag_source(
                    "dock.panel",
                    "scene",
                    View::Button(ButtonView::new("Scene")),
                ),
                View::drop_target(
                    "dock.group.main",
                    View::Card(vec![View::Text("Workspace".into())]),
                ),
            ])
        }

        fn on_event(&mut self, event: &AmeEvent) {
            if matches!(event, AmeEvent::ActionInvoked { .. }) {
                self.0.borrow_mut().push(event.clone());
            }
        }
    }

    fn find_kind(node: &crate::view::ViewNode, is_target: bool) -> Option<ViewId> {
        let matches = if is_target {
            matches!(node.kind, ViewKind::DropTarget { .. })
        } else {
            matches!(node.kind, ViewKind::DragSource { .. })
        };
        matches.then_some(node.id).or_else(|| {
            node.children
                .iter()
                .find_map(|child| find_kind(child, is_target))
        })
    }

    let events = Rc::new(RefCell::new(Vec::new()));
    let mut harness = UiTestHarness::new(
        DragApp(Rc::clone(&events)),
        Viewport {
            width: 640,
            height: 360,
        },
    )
    .unwrap();
    let source = find_kind(&harness.tree().root, false).unwrap();
    let target = find_kind(&harness.tree().root, true).unwrap();
    let target_center = harness.layout_metrics(target).unwrap().center;

    assert!(
        harness
            .drag_and_drop(
                source,
                f64::from(target_center[0]),
                f64::from(target_center[1]),
            )
            .unwrap()
    );
    assert_eq!(
        events.borrow().as_slice(),
        &[
            AmeEvent::ActionInvoked {
                target: source,
                action_id: "dock.panel".into(),
                value: Some(ActionValue::Text("scene".into())),
            },
            AmeEvent::ActionInvoked {
                target,
                action_id: "dock.group.main".into(),
                value: Some(ActionValue::Drop {
                    payload: "scene".into(),
                    position: DropPosition::Inside,
                }),
            },
        ]
    );
}

#[test]
fn active_dock_drop_target_renders_its_preview_before_release() {
    use crate::{
        app::{App, Viewport},
        view::{ButtonView, DropPreview, View, ViewId, ViewKind},
    };

    struct DockPreviewApp;
    impl App for DockPreviewApp {
        fn view(&mut self) -> View {
            View::HStack(vec![
                View::drag_source(
                    "dock.panel",
                    "scene",
                    View::Button(ButtonView::new("Scene")),
                ),
                View::drop_target_with_options(
                    "dock.group.main",
                    Vec::new(),
                    DropPreview::Dock,
                    View::Card(vec![View::Text("Workspace".into())]),
                ),
            ])
        }
    }

    fn find_kind(node: &crate::view::ViewNode, target: bool) -> Option<ViewId> {
        let matches = if target {
            matches!(node.kind, ViewKind::DropTarget { .. })
        } else {
            matches!(node.kind, ViewKind::DragSource { .. })
        };
        matches.then_some(node.id).or_else(|| {
            node.children
                .iter()
                .find_map(|child| find_kind(child, target))
        })
    }

    let mut harness = UiTestHarness::new(
        DockPreviewApp,
        Viewport {
            width: 640,
            height: 360,
        },
    )
    .unwrap();
    let source = find_kind(&harness.tree().root, false).unwrap();
    let target = find_kind(&harness.tree().root, true).unwrap();
    let source_bounds = harness.layout_metrics(source).unwrap().bounds;
    let target_bounds = harness.layout_metrics(target).unwrap().bounds;
    let source_x = f64::from(source_bounds[0] + source_bounds[2] * 0.5);
    let source_y = f64::from(source_bounds[1] + source_bounds[3] * 0.5);
    let target_x = f64::from(target_bounds[0] + target_bounds[2] * 0.5);
    let target_y = f64::from(target_bounds[1] + target_bounds[3] * 0.5);
    let before = harness.capture_snapshot().unwrap();

    assert!(harness.renderer.begin_pointer_drag(source_x, source_y));
    let threshold_x = source_x + 6.0;
    harness.renderer.update_hover(threshold_x, source_y);
    harness.renderer.update_pointer_drag(threshold_x, source_y);
    harness.renderer.update_hover(target_x, target_y);
    harness.renderer.update_pointer_drag(target_x, target_y);
    let during = harness.capture_snapshot().unwrap();

    let left = target_bounds[0].floor().max(0.0) as u32;
    let top = target_bounds[1].floor().max(0.0) as u32;
    let right = (target_bounds[0] + target_bounds[2])
        .ceil()
        .min(before.width() as f32) as u32;
    let bottom = (target_bounds[1] + target_bounds[3])
        .ceil()
        .min(before.height() as f32) as u32;
    let changed_pixels = (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter(|(x, y)| before.get_pixel(*x, *y) != during.get_pixel(*x, *y))
        .count();
    assert!(
        changed_pixels > 0,
        "active Dock preview did not alter target pixels"
    );
}

#[test]
fn typography_theme_tokens_change_text_layout_and_raster_measurements() {
    use crate::{
        app::{App, Viewport},
        theme::{Theme, TypographyTokens},
        view::View,
    };

    struct TypographyApp(u32);
    impl App for TypographyApp {
        fn view(&mut self) -> View {
            View::Title("Ame typography".into())
        }

        fn theme(&self) -> Theme {
            Theme {
                typography: TypographyTokens {
                    title_size: self.0,
                    ..TypographyTokens::default()
                },
                ..Theme::light()
            }
        }
    }

    fn measure_title(size: u32) -> (f32, u32) {
        let mut harness = UiTestHarness::new(
            TypographyApp(size),
            Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();
        let report = harness.measurement_report().unwrap();
        let node = report
            .nodes
            .iter()
            .find(|node| node.label.as_deref() == Some("Ame typography"))
            .expect("title should be present in the measurement report");
        let height = node.geometry.expect("title geometry").bounds[3];
        let raster_height = report
            .text_rasters
            .iter()
            .find(|raster| raster.node == node.id)
            .expect("title raster measurement")
            .raster_size[1];
        (height, raster_height)
    }

    let (small_height, small_raster_height) = measure_title(16);
    let (large_height, large_raster_height) = measure_title(32);
    assert!(large_height > small_height * 1.5);
    assert!(large_raster_height > small_raster_height);
}

#[test]
fn image_diff_reports_changed_region_and_threshold() {
    let expected = image::RgbaImage::from_pixel(8, 6, image::Rgba([0, 0, 0, 255]));
    let mut actual = expected.clone();
    actual.put_pixel(3, 2, image::Rgba([40, 0, 0, 255]));
    actual.put_pixel(4, 2, image::Rgba([1, 0, 0, 255]));
    let diff = compare_snapshots(&expected, &actual, 2).unwrap();
    assert_eq!(diff.changed_pixels, 1);
    assert_eq!(diff.bounds, Some([3, 2, 1, 1]));
    assert!(!diff.matches(0.0));
    assert!(diff.matches(1.0 / 48.0));
}

#[test]
fn image_diff_rejects_different_viewports() {
    let a = image::RgbaImage::new(1, 1);
    let b = image::RgbaImage::new(2, 1);
    assert!(compare_snapshots(&a, &b, 0).is_err());
}

#[test]
fn headless_measurement_samples_animated_layout_at_deterministic_times() {
    use crate::{
        app::{App, Viewport},
        view::{Button, Easing, View},
    };
    use std::cell::Cell;
    use std::rc::Rc;

    struct AnimationApp(Rc<Cell<bool>>);
    impl App for AnimationApp {
        fn view(&mut self) -> View {
            let shown = self.0.get();
            let state = Rc::clone(&self.0);
            View::VStack(vec![
                View::Button(Button("Toggle").on_press(move |_| {
                    state.set(!state.get());
                })),
                View::ZStack(vec![View::animated_positioned_sized(
                    View::Text("Panel".to_owned()),
                    crate::view::AnimatedPositionedSpec {
                        top: None,
                        right: None,
                        bottom: None,
                        left: Some(if shown { 200 } else { 0 }),
                        width: Some(120),
                        height: Some(48),
                        duration_ms: 200,
                        easing: Easing::Linear,
                    },
                )])
                .frame(Some(320), Some(240)),
            ])
        }
    }

    fn panel_x<A: App>(harness: &mut UiTestHarness<A>) -> f32 {
        harness
            .measurement_report()
            .unwrap()
            .nodes
            .into_iter()
            .find(|node| node.label.as_deref() == Some("Panel"))
            .and_then(|node| node.geometry)
            .expect("panel should have measured geometry")
            .bounds[0]
    }

    let state = Rc::new(Cell::new(false));
    let mut harness = UiTestHarness::new(
        AnimationApp(Rc::clone(&state)),
        Viewport {
            width: 640,
            height: 360,
        },
    )
    .unwrap();
    let initial_x = panel_x(&mut harness);
    let button = harness.find_button("Toggle").expect("toggle button");
    assert!(
        harness.click_button(button).unwrap(),
        "toggle bounds: {:?}",
        harness.button_bounds(button)
    );
    harness
        .advance_animation_time(Duration::from_millis(100))
        .unwrap();
    let middle_x = panel_x(&mut harness);
    harness
        .advance_animation_time(Duration::from_millis(100))
        .unwrap();
    let final_x = panel_x(&mut harness);

    assert!(middle_x > initial_x + 90.0, "{initial_x} -> {middle_x}");
    assert!(middle_x < final_x - 90.0, "{middle_x} -> {final_x}");
    assert!((final_x - initial_x - 200.0).abs() < 1.0);
}

#[test]
fn animated_visibility_offset_and_opacity_share_the_same_tween_progress() {
    use crate::{
        app::{App, Viewport},
        view::{Button, Easing, View},
    };
    use std::cell::Cell;
    use std::rc::Rc;

    struct RevealApp(Rc<Cell<bool>>);
    impl App for RevealApp {
        fn view(&mut self) -> View {
            let is_visible = self.0.get();
            let state = Rc::clone(&self.0);
            View::VStack(vec![
                View::Button(Button("Reveal").on_press(move |_| {
                    state.set(!state.get());
                })),
                View::Text("Hover action".to_owned()).animated_visibility_with_offset(
                    is_visible,
                    0,
                    12,
                    180,
                    Easing::EaseOutCubic,
                ),
            ])
        }
    }

    let state = Rc::new(Cell::new(false));
    let mut harness = UiTestHarness::new(
        RevealApp(Rc::clone(&state)),
        Viewport {
            width: 320,
            height: 200,
        },
    )
    .unwrap();
    let button = harness.find_button("Reveal").unwrap();
    assert!(harness.click_button(button).unwrap());
    harness
        .advance_animation_time(Duration::from_millis(90))
        .unwrap();

    let report = harness.measurement_report().unwrap();
    let offset = report
        .nodes
        .iter()
        .find(|node| node.kind == "offset")
        .and_then(|node| node.animation_progress)
        .expect("offset animation progress is measurable");
    let opacity = report
        .nodes
        .iter()
        .find(|node| node.kind == "opacity")
        .and_then(|node| node.animation_progress)
        .expect("opacity animation progress is measurable");
    assert_eq!(offset.duration_ms, 180);
    assert_eq!(opacity.duration_ms, 180);
    assert!((offset.time_fraction - 0.5).abs() < 0.01);
    assert!((opacity.time_fraction - offset.time_fraction).abs() < 0.01);
    assert!((opacity.eased_fraction - offset.eased_fraction).abs() < 0.01);
}

#[test]
fn adaptive_grid_changes_columns_with_available_width() {
    use crate::{
        app::{App, Viewport},
        view::View,
    };
    struct GridApp;
    impl App for GridApp {
        fn view(&mut self) -> View {
            View::adaptive_grid(
                120,
                4,
                12,
                (0..8).map(|_| View::Text("album".into()).frame(None, Some(32))),
            )
        }
    }
    let mut app = GridApp;
    let mut narrow = UiTestHarness::new(
        app,
        Viewport {
            width: 250,
            height: 240,
        },
    )
    .unwrap();
    let narrow_children = narrow
        .tree()
        .root
        .children
        .iter()
        .map(|child| narrow.layout_bounds(child.id).unwrap())
        .collect::<Vec<_>>();
    let narrow_first_row = narrow_children
        .iter()
        .filter(|bounds| bounds[1] == narrow_children[0][1])
        .count();
    let narrow_metrics = narrow
        .measurement_report()
        .unwrap()
        .nodes
        .into_iter()
        .find_map(|node| node.adaptive_grid)
        .expect("adaptive grid metrics should be reported");
    app = GridApp;
    let mut wide = UiTestHarness::new(
        app,
        Viewport {
            width: 900,
            height: 240,
        },
    )
    .unwrap();
    let wide_children = wide
        .tree()
        .root
        .children
        .iter()
        .map(|child| wide.layout_bounds(child.id).unwrap())
        .collect::<Vec<_>>();
    let wide_first_row = wide_children
        .iter()
        .filter(|bounds| bounds[1] == wide_children[0][1])
        .count();
    let wide_metrics = wide
        .measurement_report()
        .unwrap()
        .nodes
        .into_iter()
        .find_map(|node| node.adaptive_grid)
        .expect("adaptive grid metrics should be reported");
    assert!(
        narrow_first_row < wide_first_row,
        "narrow={narrow_first_row}, wide={wide_first_row}"
    );
    assert!(wide_first_row <= 4);
    assert!(
        wide_children[0][2] > narrow_children[0][2],
        "wide item width {} should exceed narrow item width {}",
        wide_children[0][2],
        narrow_children[0][2]
    );
    assert_eq!(narrow_metrics.columns, narrow_first_row);
    assert_eq!(wide_metrics.columns, wide_first_row);
    assert_eq!(narrow_metrics.item_width, narrow_children[0][2]);
    assert_eq!(wide_metrics.item_width, wide_children[0][2]);
}

#[test]
fn adaptive_grid_uses_its_parent_width_not_the_window_width() {
    use crate::{
        app::{App, Viewport},
        view::{View, ViewKind},
    };

    struct NestedGridApp;
    impl App for NestedGridApp {
        fn view(&mut self) -> View {
            View::Center(vec![
                View::adaptive_grid_bounded(
                    100,
                    160,
                    6,
                    12,
                    (0..12).map(|index| View::Text(format!("Item {index}")).frame(None, Some(24))),
                )
                .frame(Some(360), None),
            ])
        }
    }

    fn grid_measurement(width: u32) -> super::AdaptiveGridMeasurement {
        let mut harness =
            UiTestHarness::new(NestedGridApp, Viewport { width, height: 320 }).unwrap();
        let mut pending = vec![harness.tree().root.clone()];
        let mut grid_id = None;
        while let Some(node) = pending.pop() {
            if matches!(node.kind, ViewKind::AdaptiveGrid { .. }) {
                grid_id = Some(node.id);
                break;
            }
            pending.extend(node.children);
        }
        let grid_id = grid_id.expect("nested adaptive grid should be in the built tree");
        let bounds = harness.layout_bounds(grid_id).unwrap();
        let metrics = harness
            .measurement_report()
            .unwrap()
            .nodes
            .into_iter()
            .find_map(|node| node.adaptive_grid)
            .expect("adaptive grid metrics should be reported");
        assert!((bounds[2] - 360.0).abs() < 1.0, "grid width: {}", bounds[2]);
        metrics
    }

    let medium_window = grid_measurement(640);
    let wide_window = grid_measurement(1280);
    assert_eq!(medium_window.columns, wide_window.columns);
    assert!((medium_window.item_width - wide_window.item_width).abs() < 1.0);
}

#[test]
fn responsive_branches_follow_their_container_width() {
    use crate::{
        app::{App, Viewport},
        view::{View, ViewKind},
    };

    struct ResponsiveApp(u32);
    impl App for ResponsiveApp {
        fn view(&mut self) -> View {
            View::responsive(
                400,
                None,
                Some(View::Text("Compact".into())),
                None,
                View::Text("Wide".into()),
            )
            .frame(Some(self.0), None)
        }
    }

    fn branch_bounds(panel_width: u32) -> (Option<[f32; 4]>, Option<[f32; 4]>) {
        let harness = UiTestHarness::new(
            ResponsiveApp(panel_width),
            Viewport {
                width: 1280,
                height: 480,
            },
        )
        .unwrap();
        let mut pending = vec![harness.tree().root.clone()];
        let mut compact = None;
        let mut wide = None;
        let mut has_responsive = false;
        while let Some(node) = pending.pop() {
            match &node.kind {
                ViewKind::Responsive { .. } => has_responsive = true,
                ViewKind::Text(text) if text == "Compact" => {
                    compact = harness.layout_bounds(node.id);
                }
                ViewKind::Text(text) if text == "Wide" => {
                    wide = harness.layout_bounds(node.id);
                }
                _ => {}
            }
            pending.extend(node.children);
        }
        assert!(
            has_responsive,
            "Responsive should remain inspectable in the tree"
        );
        (compact, wide)
    }

    let (compact, wide) = branch_bounds(360);
    assert!(compact.is_some_and(|bounds| bounds[2] > 0.0));
    assert!(
        wide.is_none(),
        "inactive wide branch should have no geometry"
    );

    let (compact, wide) = branch_bounds(520);
    assert!(
        compact.is_none(),
        "inactive compact branch should have no geometry"
    );
    assert!(wide.is_some_and(|bounds| bounds[2] > 0.0));
}

#[test]
fn nested_responsive_branches_relayout_until_parent_widths_stabilize() {
    use crate::{
        app::{App, Viewport},
        view::View,
    };

    struct NestedResponsiveApp;
    impl App for NestedResponsiveApp {
        fn view(&mut self) -> View {
            View::responsive(
                600,
                None,
                Some(View::responsive(
                    400,
                    None,
                    Some(View::Text("Inner compact".into())),
                    None,
                    View::Text("Inner wide".into()),
                )),
                None,
                View::Text("Outer wide".into()),
            )
            .frame(Some(500), None)
        }
    }

    let mut harness = UiTestHarness::new(
        NestedResponsiveApp,
        Viewport {
            width: 1280,
            height: 480,
        },
    )
    .unwrap();
    let labels = harness
        .measurement_report()
        .unwrap()
        .nodes
        .into_iter()
        .filter_map(|node| node.label)
        .filter(|label| label.starts_with("Inner") || label == "Outer wide")
        .collect::<Vec<_>>();
    assert_eq!(labels, ["Inner wide"]);
}

#[test]
fn bounded_adaptive_grid_stops_tracks_at_the_card_width_limit() {
    use crate::{
        app::{App, Viewport},
        view::View,
    };
    struct GridApp;
    impl App for GridApp {
        fn view(&mut self) -> View {
            View::adaptive_grid_bounded(
                120,
                160,
                4,
                12,
                (0..8).map(|index| View::Card(vec![View::Text(format!("Card {index}"))])),
            )
        }
    }

    let wide = UiTestHarness::new(
        GridApp,
        Viewport {
            width: 900,
            height: 300,
        },
    )
    .unwrap();
    let first = wide.layout_bounds(wide.tree().root.children[0].id).unwrap();
    assert!((first[2] - 160.0).abs() < 1.0, "card bounds: {first:?}");
    let second = wide.layout_bounds(wide.tree().root.children[1].id).unwrap();
    assert!((second[0] - first[0] - 172.0).abs() < 1.0);
}

#[test]
fn view_factory_previews_a_component_and_reports_overflow() {
    use crate::{app::Viewport, view::View};
    let preview = UiTestHarness::from_view_factory(
        || {
            View::Text("wide child".into())
                .frame(Some(160), Some(28))
                .frame(Some(100), Some(48))
        },
        Viewport {
            width: 240,
            height: 120,
        },
        1.0,
    )
    .unwrap();
    assert!(!preview.tree().root.children.is_empty());
    assert!(
        preview
            .layout_overflows()
            .iter()
            .any(|item| item.horizontal && item.overflow_x >= 59.0)
    );
}
