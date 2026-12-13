use super::*;

#[test]
fn harness_snapshot_of_a_title_on_dark_renders_visible_pixels() {
    use crate::testing::UiTestHarness;
    let viewport = crate::app::Viewport {
        width: 320,
        height: 200,
    };
    let mut harness = UiTestHarness::from_view_factory(
        || View::Title("Visible title".to_owned()).padding_insets(crate::view::EdgeInsets::all(12)),
        viewport,
        1.0,
    )
    .expect("harness builds");
    let image = harness.capture_snapshot().expect("snapshot captures");
    let mut colors: std::collections::HashMap<[u8; 4], usize> = std::collections::HashMap::new();
    for pixel in image.pixels() {
        *colors.entry(pixel.0).or_default() += 1;
    }
    eprintln!("distinct colors: {}", colors.len());
    assert!(colors.len() > 2, "visible content expected");
}
#[test]
fn harness_snapshot_of_a_title_view_renders_visible_pixels() {
    use crate::testing::UiTestHarness;
    let viewport = crate::app::Viewport {
        width: 320,
        height: 200,
    };
    let mut harness =
        UiTestHarness::from_view_factory(|| View::Title("Visible title".to_owned()), viewport, 1.0)
            .expect("harness builds");
    eprintln!("tree size renders fine in layout; checking colors now");
    let image = harness.capture_snapshot().expect("snapshot captures");
    use std::collections::HashMap;
    let mut colors: HashMap<[u8; 4], usize> = HashMap::new();
    for pixel in image.pixels() {
        *colors.entry(pixel.0).or_default() += 1;
    }
    eprintln!("distinct colors in rust title capture: {:?}", colors);
    let background = harness_bg_color();
    let foreground_px = image
        .pixels()
        .filter(|px| px.0 != background && px.0[3] > 16)
        .count();
    eprintln!("non-background pixels = {foreground_px}");
    assert!(
        foreground_px > 0,
        "title text should produce non-background pixels"
    );
}

#[test]
fn ame_app_view_renders_visible_pixels_through_capture_sandbox() {
    use crate::testing::UiTestHarness;
    let viewport = crate::app::Viewport {
        width: 680,
        height: 460,
    };
    let runtime =
        crate::lang::compile_file("examples/localized_settings.ame").expect("example compiles");
    let mut harness = UiTestHarness::new(runtime, viewport).expect("harness builds");
    let image = harness.capture_snapshot().expect("snapshot captures");
    let background = {
        let bg = crate::theme::Theme::dark().background;
        let as_tuple = bg.to_rgba8().to_u8_array();
        [as_tuple[0], as_tuple[1], as_tuple[2], as_tuple[3]]
    };
    use std::collections::HashMap;
    let mut colors: HashMap<[u8; 4], usize> = HashMap::new();
    for pixel in image.pixels() {
        *colors.entry(pixel.0).or_default() += 1;
    }
    eprintln!("distinct colors in capture: {:?}", colors);
    let foreground_px = image
        .pixels()
        .filter(|px| px.0 != background && px.0[3] > 16)
        .count();
    eprintln!(
        "non-background pixels = {foreground_px}, background {:?}",
        background
    );
    assert!(
        foreground_px > 0,
        "ame app view should produce non-background pixels"
    );
}
#[test]
fn vello_primitive_fills_offscreen_probe_texture() {
    use crate::core::engine::Engine;
    use vello::{kurbo::Rect, util::RenderContext};

    let mut context = RenderContext::new();
    let Some(device_id) = pollster::block_on(context.device(None)) else {
        panic!("no adapter");
    };
    let device = &context.devices[device_id].device;
    let queue = &context.devices[device_id].queue;
    let mut engine = Engine::new(device).expect("engine");
    let width = 64u32;
    let height = 64u32;
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("probe"),
        size: vello::wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING | vello::wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let mut scene = vello::Scene::new();
    scene.fill(
        vello::peniko::Fill::NonZero,
        vello::kurbo::Affine::IDENTITY,
        vello::peniko::Color::from_rgb8(255, 0, 0),
        None,
        &Rect::new(0.0, 0.0, width as f64, height as f64),
    );
    engine
        .render_to_texture(
            device,
            queue,
            &scene,
            &view,
            width,
            height,
            vello::peniko::Color::from_rgb8(0, 0, 0),
        )
        .expect("render");
    let snap = crate::testing::read_snapshot_texture(device, queue, &texture, width, height)
        .expect("readback");
    let red_count = snap.pixels().filter(|px| px[0] == 255).count();
    eprintln!("red pixels = {red_count}");
    assert!(red_count as u32 >= width * height / 4, "red fill expected");
}

#[test]
fn a_simple_view_scene_receives_draw_tags() {
    let tree = View::Title("Hello".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = vello::Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    eprintln!(
        "draw_tags={} path_data={} draw_data={}",
        scene.encoding().draw_tags.len(),
        scene.encoding().path_data.len(),
        scene.encoding().draw_data.len()
    );
    assert!(
        !scene.encoding().draw_tags.is_empty(),
        "scene should contain painted primitives"
    );
}

#[test]
fn overlay_tall_foreground_stays_bounded_inside_window_viewport() {
    use crate::{app::Viewport, testing::UiTestHarness, view::View};

    let rows: Vec<View> = (0..60)
        .map(|index| View::Text(format!("Row {index}")))
        .collect();
    let built = crate::view::View::overlay_with_dismissal(
        View::Text("Backdrop".to_owned()),
        View::Card(vec![View::VStack(rows)]),
        "close",
    )
    .build()
    .expect("overlay tree builds");
    let tree = built.tree.clone();
    let viewport = Viewport {
        width: 900,
        height: 600,
    };
    let mut pending = Some(tree);
    let harness = UiTestHarness::from_view_factory(
        move || View::embedded_tree(pending.take().expect("factory called once")),
        viewport,
        1.0,
    )
    .expect("harness builds");

    let mut kinds = std::collections::HashMap::new();
    for node in crate::testing::collect_layout_tree(&harness) {
        let kind_name = format!("{:?}", node.kind)
            .split_whitespace()
            .next()
            .unwrap_or("unknown")
            .to_owned();
        kinds.insert(node.id, kind_name);
    }

    let mut center_id = None;
    let mut scroll_id = None;
    for (id, kind) in &kinds {
        if center_id.is_none() && kind == "Center" {
            center_id = Some(*id);
        }
        if scroll_id.is_none() && kind == "ScrollView" {
            scroll_id = Some(*id);
        }
    }
    let center_id = center_id.expect("Center child present");
    let scroll_id = scroll_id.expect("ScrollView viewport present");

    let center = harness
        .layout_bounds(center_id)
        .expect("Center bounds reported");
    let scroll = harness
        .layout_bounds(scroll_id)
        .expect("ScrollView bounds reported");

    // Window viewport 600; built-in window chrome reserves 28 px.
    let client_top = center[1];
    let client_height = center[3];
    assert_eq!(client_top, 0.0, "Center must start at the shell's y=0");
    assert!(
        (client_height - 572.0).abs() < 0.5,
        "client height fills the shell"
    );

    // The ScrollView must not reach past the bottom edge of the client
    // area, and its height must stay within the 88% cap of the client.
    assert!(
        scroll[1] >= client_top,
        "scroll viewport starts inside the client area"
    );
    assert!(
        scroll[1] + scroll[3] <= client_top + client_height,
        "scroll viewport ends inside the client area"
    );
    assert!(
        scroll[3] <= client_height * 0.88 + 1.0,
        "scroll viewport respects the 88% cap"
    );
}

#[test]
fn reduced_motion_spring_physics_jump_to_target_and_do_not_settle() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(
        300,
        crate::view::Easing::SpringPhysics {
            stiffness: 180,
            damping: 4,
            mass_milli: 1000,
        },
    );
    let mut renderer = WidgetRenderer::new();
    let now = std::time::Instant::now();
    renderer.set_animation_time_override(Some(now));
    renderer.set_reduced_motion(true);
    // Underdamped (damping far below critical) would oscillate visibly;
    // reduced motion must short-circuit every spring tween.
    assert_eq!(
        renderer.sample_opacity(&identity, 1.0, Some(animation.clone())),
        1.0
    );
    renderer.set_reduced_motion(false);
    assert!(!renderer.reduced_motion());
}

#[test]
fn reduced_motion_collapses_all_sample_paths_to_their_targets() {
    let identity = crate::view::NodePath::default();
    let animation = crate::view::AnimationSpec::new(200, crate::view::Easing::EaseOutCubic);
    let animation = || Some(animation.clone());
    let now = std::time::Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(now));

    renderer.sample_frame(&identity, [Some(100.0), None], animation());
    renderer.sample_opacity(&identity, 0.25, animation());
    renderer.sample_scale(&identity, 0.5, animation());
    renderer.sample_split_pane_ratio(&identity, 0.25, animation());
    renderer.sample_card_hover(&identity);

    renderer.set_animation_time_override(Some(now + std::time::Duration::from_millis(20)));
    assert_ne!(
        renderer.sample_frame(&identity, [Some(200.0), None], animation()),
        [Some(200.0), None]
    );
    assert_ne!(renderer.sample_opacity(&identity, 1.0, animation()), 1.0);
    assert_ne!(renderer.sample_scale(&identity, 1.1, animation()), 1.1);
    assert_ne!(
        renderer.sample_split_pane_ratio(&identity, 0.75, animation()),
        0.75
    );

    renderer.set_reduced_motion(true);
    assert!(renderer.reduced_motion());
    assert_eq!(
        renderer.sample_frame(&identity, [Some(200.0), None], animation()),
        [Some(200.0), None]
    );
    assert_eq!(renderer.sample_opacity(&identity, 1.0, animation()), 1.0);
    assert_eq!(renderer.sample_scale(&identity, 1.1, animation()), 1.1);
    assert_eq!(
        renderer.sample_split_pane_ratio(&identity, 0.75, animation()),
        0.75
    );
    renderer.set_reduced_motion(false);
    assert!(!renderer.reduced_motion());
}

#[test]
fn layout_motion_interpolation_offsets_reordered_foreach_children() {
    let viewport = crate::app::Viewport {
        width: 200,
        height: 100,
    };
    let tree1 = View::ForEach(vec![
        (StableKey::from(10), View::Text("A".to_owned())),
        (StableKey::from(11), View::Text("B".to_owned())),
    ])
    .build()
    .expect("tree1 builds")
    .tree;
    let tree2 = View::ForEach(vec![
        (StableKey::from(11), View::Text("B".to_owned())),
        (StableKey::from(10), View::Text("A".to_owned())),
    ])
    .build()
    .expect("tree2 builds")
    .tree;

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_motion_interpolation(true);
    assert!(renderer.layout_motion_interpolation());

    // First frame: baseline bounds for stable keys 10 and 11.
    renderer
        .draw(
            &mut Scene::new(),
            &tree1,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first draw succeeds");

    let key10_path = crate::view::NodePath::default().child_key(StableKey::from(10));
    let key11_path = crate::view::NodePath::default().child_key(StableKey::from(11));
    let bounds_of = |renderer: &WidgetRenderer, tree: &crate::view::ViewTree, id| {
        tree.root
            .children
            .iter()
            .find(|child| child.identity == id)
            .and_then(|child| renderer.layout_bounds(child.id))
    };

    let first_10 =
        bounds_of(&renderer, &tree1, key10_path.clone()).expect("key 10 bounds after first frame");
    let first_11 =
        bounds_of(&renderer, &tree1, key11_path.clone()).expect("key 11 bounds after first frame");
    assert!(first_10 != first_11, "rows start stacked");

    // Second frame: swap rows, key 10 now occupies key 11's slot.
    renderer
        .draw(
            &mut Scene::new(),
            &tree2,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("second draw succeeds");

    let second_10 =
        bounds_of(&renderer, &tree2, key10_path.clone()).expect("key 10 bounds after second frame");

    // The tween map holds an entry for the node that visibly moved.
    eprintln!(
        "first_10={:?} first_11={:?} second_10={:?}",
        first_10, first_11, second_10
    );
    eprintln!(
        "tweens keys: {:?}",
        renderer.layout_motion_tweens.keys().collect::<Vec<_>>()
    );
    assert!(
        renderer.layout_motion_tweens.contains_key(&key10_path),
        "key 10 must have a tween, got tweens = {:?}",
        renderer.layout_motion_tweens.keys().collect::<Vec<_>>()
    );
    let tween = renderer
        .layout_motion_tweens
        .get(&key10_path)
        .expect("tween present");
    let (offset_x, offset_y) = (tween.start_offset[0], tween.start_offset[1]);
    let expected_dy = first_10[1] - second_10[1];
    let expected_dx = first_10[0] - second_10[0];
    assert!(
        (offset_y - expected_dy).abs() < 0.5,
        "tween must cover vertical displacement"
    );
    assert!(
        (offset_x - expected_dx).abs() < 0.5,
        "tween must cover horizontal displacement"
    );

    // Reduced motion suppresses the tween and reports a settled pipeline.
    renderer.set_reduced_motion(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree1,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("third draw succeeds");
    assert_eq!(
        renderer.layout_motion_tweens.len(),
        0,
        "reduced_motion removes tweens"
    );
}

#[test]
fn layout_motion_tween_resumes_from_vanish_position_on_windowed_reinsert() {
    let viewport = crate::app::Viewport {
        width: 200,
        height: 100,
    };
    let build_rows = |rows: &[i32]| {
        let rows = rows
            .iter()
            .map(|key| (StableKey::from(*key), View::Text(format!("row {key}"))))
            .collect::<Vec<_>>();
        View::ForEach(rows).build().expect("rows build").tree
    };
    let tree_full = build_rows(&[10, 11]);
    let tree_full_swapped = build_rows(&[11, 10]);

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_motion_interpolation(true);

    let key10_path = crate::view::NodePath::default().child_key(StableKey::from(10));

    // Frame 1: baseline bounds for rows 10 and 11.
    renderer
        .draw(
            &mut Scene::new(),
            &tree_full,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame1");
    assert!(
        renderer.layout_motion_tweens.is_empty(),
        "no tween before first layout after baseline"
    );

    // Frame 2: rows swap — the moved row gains a tween.
    renderer
        .draw(
            &mut Scene::new(),
            &tree_full_swapped,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame2");
    assert!(
        renderer.layout_motion_tweens.contains_key(&key10_path),
        "row 10 has a tween after swap; got {:?}",
        renderer.layout_motion_tweens.keys().collect::<Vec<_>>()
    );

    // Frame 3: row 10 exits the tree — the tween is stashed as a ghost.
    let tree_without = build_rows(&[11]);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame3");
    assert!(
        renderer.vanished_motion_tweens.contains_key(&key10_path),
        "vanished tween stashed: {:?}",
        renderer.vanished_motion_tweens.keys().collect::<Vec<_>>()
    );
    assert!(
        !renderer.layout_motion_tweens.contains_key(&key10_path),
        "vanished tween no longer active"
    );

    // Frame 4: row 10 re-enters at its original (non-swapped) position —
    // different from where it vanished in frame 2's swap — so a motion tween
    // is re-armed from the stashed vanish-time position.
    let tree_full_again = build_rows(&[10, 11]);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_full_again,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame4");
    assert!(
        !renderer.vanished_motion_tweens.contains_key(&key10_path),
        "re-inserted row resumed from stash: stash consumed"
    );
    let resumed_tween = renderer
        .layout_motion_tweens
        .get(&key10_path)
        .expect("re-inserted row has a motion tween");
    assert!(
        resumed_tween.start_offset[1].abs() > 1.0,
        "re-inserted row offsets from where it vanished ({} px); eases to rest at the laid-out slot",
        resumed_tween.start_offset[1]
    );
}

#[test]
fn presence_residues_keep_vastly_removed_subtree_until_fade() {
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let build_tree = |visible: bool| {
        View::If {
            condition: visible,
            then_view: Box::new(View::Text("Ghost".to_owned())),
            else_view: None,
        }
        .build()
        .expect("if builds")
        .tree
    };

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_presence_enabled(true);
    assert!(renderer.presence_enabled());

    let tree_with = build_tree(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");
    assert_eq!(renderer.presence_records.len(), 0);

    // The branch vanishes. The ghost must be retained.
    let tree_without = build_tree(false);
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("second frame draws");
    assert_eq!(renderer.presence_records.len(), 1);
    assert_eq!(
        renderer.presence_records[0].subtree.identity,
        crate::view::NodePath::default().branch(crate::view::ConditionalBranch::Then)
    );

    // Interactive subtree ghosts: ghost painting does not panic.
    let interactive_tree_with = View::If {
        condition: true,
        then_view: Box::new(View::HStack(vec![View::Button(
            crate::view::ButtonView::new("Ghost button").action_id("ghost_action"),
        )])),
        else_view: None,
    }
    .build()
    .expect("button branch builds")
    .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &interactive_tree_with,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("button branch draws");
    let interactive_tree_without = View::If {
        condition: false,
        then_view: Box::new(View::HStack(vec![View::Button(
            crate::view::ButtonView::new("Ghost button").action_id("ghost_action"),
        )])),
        else_view: None,
    }
    .build()
    .expect("button branch builds")
    .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &interactive_tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("interactive ghost draws");
    assert!(
        renderer
            .presence_records
            .iter()
            .any(|record| { matches!(record.subtree.kind, crate::view::ViewKind::HStack) })
    );

    // Past the 220 ms duration, the record must be dropped.
    let later = std::time::Instant::now() + std::time::Duration::from_millis(400);
    renderer.set_animation_time_override(Some(later));
    renderer
        .draw(
            &mut Scene::new(),
            &tree_without,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("final frame draws");
    assert_eq!(renderer.presence_records.len(), 0);
}

#[test]
fn exit_retention_machine_tracks_detected_presence_ghost() {
    fn build(show: bool) -> crate::view::ViewTree {
        View::If {
            condition: show,
            then_view: Box::new(View::Text("ghost".to_owned()).frame(Some(80), Some(24))),
            else_view: None,
        }
        .build()
        .expect("tree builds")
        .tree
    }
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_presence_enabled(true);
    let viewport = Viewport {
        width: 240,
        height: 120,
    };
    renderer
        .draw(
            &mut Scene::new(),
            &build(true),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");
    assert!(renderer.machines.exit_retention.retained_path().is_none());

    renderer
        .draw(
            &mut Scene::new(),
            &build(false),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("second frame draws");
    assert_eq!(renderer.presence_records.len(), 1);
    assert_eq!(
        renderer.machines.exit_retention.retained_path(),
        Some(&crate::view::NodePath::default().branch(crate::view::ConditionalBranch::Then))
    );
}

#[test]
fn scene_cache_records_stats_and_evicts_unpinned_under_budget() {
    let rows = (0..200).map(|index| {
        (
            crate::view::StableKey::from(index as u64),
            View::HStack(vec![View::Text(format!("row-{index}"))]),
        )
    });
    let tree = View::virtual_list(400, 20, 0, rows)
        .build()
        .expect("builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = Viewport {
        width: 320,
        height: 480,
    };
    let mut total_evictions = 0usize;
    for step in 0..10 {
        if step > 0 {
            renderer.scroll_bounds[0].motion.set(ScrollMotion {
                offset: (step * 380) as f32,
                velocity: 0.0,
                ..ScrollMotion::default()
            });
        }
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("draws");
        total_evictions += renderer.repaint_boundary_stats().scene_cache_evictions;
    }
    let stats = renderer.repaint_boundary_stats();
    assert!(stats.scene_cache_entries <= 128);
    assert!(stats.scene_cache_bytes > 0);
    assert!(total_evictions > 0);
}

#[test]
fn exit_retention_freezes_presence_scene_and_excludes_hit_testing() {
    fn build(show: bool, label: &str) -> crate::view::ViewTree {
        View::If {
            condition: show,
            then_view: Box::new(
                View::HStack(vec![View::Button(
                    crate::view::ButtonView::new(label).action_id("ghost-btn"),
                )])
                .frame(Some(120), Some(36)),
            ),
            else_view: None,
        }
        .build()
        .expect("builds")
        .tree
    }
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_presence_enabled(true);
    let viewport = Viewport {
        width: 240,
        height: 120,
    };
    let t0 = std::time::Instant::now();
    renderer.set_animation_time_override(Some(t0));
    renderer
        .draw(
            &mut Scene::new(),
            &build(true, "Delete Me"),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("first frame draws");

    // Item vanishes at t0 + 16ms
    renderer.set_animation_time_override(Some(t0 + std::time::Duration::from_millis(16)));
    renderer
        .draw(
            &mut Scene::new(),
            &build(false, "Delete Me"),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("exit frame 1 draws");
    assert_eq!(renderer.presence_records.len(), 1);
    assert!(renderer.presence_records[0].frozen_scene.is_some());
    // Exiting ghost must not register interactive buttons.
    assert!(renderer.button_bounds.is_empty());

    // Subsequent frame at t0 + 100ms replays frozen_scene cleanly.
    renderer.set_animation_time_override(Some(t0 + std::time::Duration::from_millis(100)));
    renderer
        .draw(
            &mut Scene::new(),
            &build(false, "Delete Me"),
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("exit frame 2 draws");
    assert_eq!(renderer.presence_records.len(), 1);
    assert!(renderer.button_bounds.is_empty());
}
