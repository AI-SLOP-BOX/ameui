use super::*;

#[test]
fn inspector_click_pins_the_view_under_the_pointer() {
    let tree = View::Text("Target".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let identity = tree.root.identity.clone();
    let mut renderer = WidgetRenderer::new();
    renderer.inspector_enabled = true;
    renderer.inspector_panel = Some(InspectorPanelBounds {
        x: 300.0,
        y: 20.0,
        width: 100.0,
        height: 100.0,
        rows_y: 50.0,
        row_height: 22.0,
        visible_rows: 2,
    });
    renderer.inspector_nodes.push(InspectorNodeBounds {
        id: tree.root.id,
        identity: identity.clone(),
        kind: "Text",
        label: "Target".to_owned(),
        layout: None,
        accessibility: None,
        depth: 0,
        x: 10.0,
        y: 10.0,
        width: 80.0,
        height: 32.0,
        paint_x: 10.0,
        paint_y: 10.0,
        paint_width: 80.0,
        paint_height: 32.0,
        ink_center: None,
        clip_x: 10.0,
        clip_y: 10.0,
        clip_width: 80.0,
        clip_height: 32.0,
        is_clipped: false,
        is_overflow: false,
        clips: Vec::new(),
    });

    renderer.update_inspector_pointer(30.0, 20.0);
    assert!(renderer.select_inspector_at(30.0, 20.0));
    assert_eq!(renderer.inspector_selected, Some(identity));

    renderer.update_inspector_pointer(200.0, 200.0);
    assert!(!renderer.select_inspector_at(200.0, 200.0));
}

#[test]
fn inspector_compare_button_pins_and_clears_the_current_selection() {
    let tree = View::Text("Reference".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let identity = tree.root.identity.clone();
    let mut renderer = WidgetRenderer::new();
    renderer.inspector_enabled = true;
    renderer.inspector_selected = Some(identity.clone());
    renderer.inspector_compare_button = Some(InspectorCompareButtonBounds {
        x: 20.0,
        y: 20.0,
        width: 60.0,
        height: 20.0,
    });

    assert!(renderer.select_inspector_at(30.0, 30.0));
    assert_eq!(renderer.inspector_compare_anchor, Some(identity.clone()));
    assert!(renderer.select_inspector_at(30.0, 30.0));
    assert_eq!(renderer.inspector_compare_anchor, None);
}

#[test]
fn inspector_visual_center_prefers_measured_text_ink_to_the_layout_box() {
    let tree = View::Text("Reference".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let node = InspectorNodeBounds {
        id: tree.root.id,
        identity: tree.root.identity.clone(),
        kind: "Text",
        label: "Reference".to_owned(),
        layout: None,
        accessibility: None,
        depth: 0,
        x: 10.0,
        y: 10.0,
        width: 100.0,
        height: 30.0,
        paint_x: 10.0,
        paint_y: 10.0,
        paint_width: 100.0,
        paint_height: 30.0,
        ink_center: Some(Point::new(38.0, 22.0)),
        clip_x: 10.0,
        clip_y: 10.0,
        clip_width: 100.0,
        clip_height: 30.0,
        is_clipped: false,
        is_overflow: false,
        clips: Vec::new(),
    };
    let mut other = node.clone();
    other.paint_x = 130.0;
    other.ink_center = Some(Point::new(151.0, 23.0));
    assert_eq!(
        inspector_comparison_centers(&node, &other),
        (Point::new(38.0, 22.0), Point::new(151.0, 23.0), true)
    );

    other.ink_center = None;
    assert_eq!(
        inspector_comparison_centers(&node, &other),
        (Point::new(60.0, 25.0), Point::new(180.0, 25.0), false)
    );
}

#[test]
fn inspector_measures_visible_text_ink_center_in_viewport_coordinates() {
    let tree = View::Text("I".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    renderer.scale_factor = 2.0;

    let center = renderer
        .inspector_ink_center(&tree.root, 180.0, 42.0, 24.0, 18.0)
        .expect("text raster has a visible ink centroid");

    assert!(center.x >= 24.0 && center.x < 204.0);
    assert!(center.y >= 18.0 && center.y < 60.0);
    assert!(
        (center.x - 114.0).abs() > 20.0,
        "left-aligned glyph ink should not be reported at the center of its wide layout box: {center:?}"
    );
    assert!(renderer.inspector_ink_center_cache.is_some());

    renderer.paint_transform = Affine::translate((10.0, 3.0));
    let transformed = renderer
        .inspector_ink_center(&tree.root, 180.0, 42.0, 24.0, 18.0)
        .expect("transformed glyph still has an ink centroid");
    assert!((transformed.x - center.x - 10.0).abs() < 0.01);
    assert!((transformed.y - center.y - 3.0).abs() < 0.01);
}

#[test]
fn inspector_layout_summary_reports_resolved_adaptive_grid_geometry() {
    let tree = View::adaptive_grid_bounded(
        120,
        160,
        4,
        12,
        (0..8).map(|index| View::Text(format!("Card {index}"))),
    )
    .build()
    .expect("adaptive grid tree builds")
    .tree;
    let summary = inspector_layout_summary(&tree.root.kind, 900.0, 8)
        .expect("adaptive grid has a layout summary");
    assert!(summary.contains("4 cols × 160px"), "{summary}");
    assert!(summary.contains("224px spare"), "{summary}");

    let narrow = inspector_layout_summary(&tree.root.kind, 100.0, 8)
        .expect("adaptive grid has a layout summary");
    assert!(narrow.contains("min width overflow"), "{narrow}");
}

#[test]
fn inspector_measurement_label_prefers_explicit_accessible_names() {
    let tree = View::accessible(
        View::HStack(vec![View::Spacer]),
        crate::view::AccessibilityRole::Group,
        "Workspace canvas",
    )
    .build()
    .expect("accessible layout builds")
    .tree;

    assert_eq!(inspector_node_label(&tree.root), "Workspace canvas");
}

#[test]
fn live_inspector_attaches_ink_center_to_selected_text() {
    use crate::{app::Viewport, asset::AssetStore, theme::Theme};

    let context = StateContext::default();
    let mut state = context.view_state_store();
    let tree = View::Text("Yureru".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    renderer.inspector_enabled = true;
    renderer.inspector_selected = Some(tree.root.identity.clone());
    let mut scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            Viewport {
                width: 640,
                height: 400,
            },
            &mut state,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
        )
        .expect("preview frame draws");
    renderer.draw_layout_inspector_overlay(
        &mut scene,
        Viewport {
            width: 640,
            height: 400,
        },
        &Theme::light(),
    );

    let measured = renderer
        .inspector_nodes
        .iter()
        .find(|node| node.identity == tree.root.identity)
        .expect("selected text is in the inspector tree");
    let ink_center = measured
        .ink_center
        .expect("selected text has an alpha-weighted ink center");
    assert!(ink_center.x >= measured.x as f64);
    assert!(ink_center.x <= (measured.x + measured.width) as f64);
    assert!(ink_center.y >= measured.y as f64);
    assert!(ink_center.y <= (measured.y + measured.height) as f64);
    let compare_button = renderer
        .inspector_compare_button
        .expect("the rendered inspector exposes its compare control");
    assert!(renderer.select_inspector_at(compare_button.x + 2.0, compare_button.y + 2.0));
    assert_eq!(
        renderer.inspector_compare_anchor,
        Some(tree.root.identity.clone())
    );
}

#[test]
fn inspector_tracks_scaled_paint_bounds_separately_from_layout_bounds() {
    use crate::{
        app::Viewport, asset::AssetStore, state::StateContext, theme::Theme, view::Button,
    };
    let context = StateContext::default();
    let mut state = context.view_state_store();
    let tree = View::Button(Button("Scale"))
        .scale(1.25)
        .build()
        .unwrap()
        .tree;
    let mut renderer = WidgetRenderer::new();
    renderer.inspector_enabled = true;
    let mut scene = Scene::new();
    renderer
        .draw_with_assets(
            &mut scene,
            &tree,
            Viewport {
                width: 320,
                height: 180,
            },
            &mut state,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
        )
        .unwrap();

    let button = renderer
        .inspector_nodes
        .iter()
        .find(|node| node.kind == "Button")
        .unwrap()
        .clone();
    let layout_geometry = format!(
        "layout {:.1},{:.1} {:.1}×{:.1}",
        button.x, button.y, button.width, button.height
    );
    let paint_geometry = format!(
        "paint {:.1},{:.1} {:.1}×{:.1}",
        button.paint_x, button.paint_y, button.paint_width, button.paint_height
    );
    assert!(
        renderer.measure_text(&layout_geometry, 10.0).0 <= 274.0
            && renderer.measure_text(&paint_geometry, 10.0).0 <= 274.0,
        "inspector geometry rows are too wide: layout={}, paint={}",
        renderer.measure_text(&layout_geometry, 10.0).0,
        renderer.measure_text(&paint_geometry, 10.0).0
    );
    assert!((button.paint_width / button.width - 1.25).abs() < 0.01);
    assert!((button.paint_height / button.height - 1.25).abs() < 0.01);
    let layout_center_x = button.x + button.width * 0.5;
    let paint_center_x = button.paint_x + button.paint_width * 0.5;
    let wrapper_center_x = 160.0;
    let expected_paint_center_x = wrapper_center_x + (layout_center_x - wrapper_center_x) * 1.25;
    assert!(
        (paint_center_x - expected_paint_center_x).abs() < 0.01,
        "layout=({}, {}, {}, {}), paint=({}, {}, {}, {})",
        button.x,
        button.y,
        button.width,
        button.height,
        button.paint_x,
        button.paint_y,
        button.paint_width,
        button.paint_height
    );
    let paint_only_x = button.paint_x.max(0.0) + 1.0;
    let paint_only_y = button.paint_y + button.paint_height * 0.5;
    assert!(paint_only_x < button.x || paint_only_x >= button.x + button.width);
    assert_eq!(
        renderer
            .inspector_node_at(paint_only_x, paint_only_y)
            .map(|node| node.kind),
        Some("Button")
    );
    assert_eq!(
        renderer.button_at(f64::from(paint_only_x), f64::from(paint_only_y)),
        Some(button.id),
        "pointer hit testing must include the visible scaled button bounds"
    );
}

#[test]
fn inspector_reports_progress_for_the_selected_geometry_tween() {
    let tree = View::Text("Animated target".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let identity = tree.root.identity.clone();
    let started = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.positioned_tweens.insert(
        identity.clone(),
        PositionTween {
            from: [0.0; 6],
            target: [100.0; 6],
            started,
            duration: std::time::Duration::from_millis(200),
            easing: crate::view::Easing::Linear,
        },
    );

    let summary = renderer
        .inspector_motion_summary(&identity, started + std::time::Duration::from_millis(40));
    assert_eq!(summary, "motion · position 20%→20% / 200ms · Linear");
}

#[test]
fn inspector_distinguishes_elapsed_time_from_eased_animation_progress() {
    let tree = View::Text("Animated target".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let identity = tree.root.identity.clone();
    let started = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.positioned_tweens.insert(
        identity.clone(),
        PositionTween {
            from: [0.0; 6],
            target: [100.0; 6],
            started,
            duration: std::time::Duration::from_millis(200),
            easing: crate::view::Easing::EaseOutCubic,
        },
    );

    let summary = renderer
        .inspector_motion_summary(&identity, started + std::time::Duration::from_millis(40));
    assert_eq!(summary, "motion · position 20%→49% / 200ms · EaseOutCubic");
}

#[test]
fn inspector_reports_scale_motion_that_does_not_change_the_layout_slot() {
    let tree = View::Text("Hover target".to_owned())
        .animated_scale(1.25, 200, crate::view::Easing::EaseOutCubic)
        .build()
        .expect("tree builds")
        .tree;
    let identity = tree.root.identity.clone();
    let started = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.scale_tweens.insert(
        identity.clone(),
        SplitPaneTween {
            from: 1.0,
            target: 1.25,
            started,
            duration: std::time::Duration::from_millis(200),
            easing: crate::view::Easing::EaseOutCubic,
        },
    );

    let progress = renderer
        .animation_progress(&identity, started + std::time::Duration::from_millis(40))
        .expect("scale tween should be measured");
    assert_eq!(progress.property, "scale");
    assert!((progress.time_fraction - 0.2).abs() < 0.001);
    assert!((progress.eased_fraction - 0.488).abs() < 0.001);
}

#[test]
fn frame_metrics_click_breakdown_fits_a_narrow_overlay() {
    let metrics = crate::app::FrameMetrics {
        tree_build_ms: 23.0,
        ui_record_ms: 31.0,
        canvas_record_ms: 2.0,
        gpu_submit_ms: 17.0,
        input_dispatch_ms: Some(120.0),
        input_pre_dispatch_ms: Some(10.0),
        input_release_count: Some(1),
        input_app_event_ms: Some(20.0),
        input_widget_dispatch_ms: Some(100.0),
        input_to_present_ms: Some(1130.0),
        input_to_redraw_start_ms: Some(1030.0),
        redraw_to_present_return_ms: Some(100.0),
        surface_retry_count: Some(2),
        ..Default::default()
    };
    let lines = WidgetRenderer::frame_metrics_input_lines(metrics);
    assert!(lines[0].contains("CLICK 1x 10 pre · 20 app · 100 widgets"));
    assert!(lines[1].contains("TOTAL 1130 · FRAME 73 ms"));
    assert!(lines[1].contains("RETRY 2"));
    assert!(lines[2].contains("WAIT 900 · PRESENT 27 ms"));
    let mut renderer = WidgetRenderer::new();
    for line in lines {
        assert!(
            renderer.measure_text(&line, 11.0).0 <= 272.0,
            "overlay line exceeds narrow-window width: {line}"
        );
    }
}

#[test]
fn repaint_flash_overlay_records_repainted_node_bounds_and_can_be_disabled() {
    let tree = View::Text("Cache miss".to_owned())
        .build()
        .expect("text tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_repaint_flash_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 240,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("first frame draws");

    assert!(!renderer.repaint_flash_regions.is_empty());
    assert!(renderer.has_active_animations());
    assert!(
        renderer
            .repaint_flash_regions
            .iter()
            .all(|region| { region.bounds[2] > 0.0 && region.bounds[3] > 0.0 })
    );

    renderer.set_repaint_flash_enabled(false);
    assert!(renderer.repaint_flash_regions.is_empty());
    assert!(!renderer.has_active_animations());
}
