use super::*;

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

#[test]
fn layout_motion_does_not_compound_ancestor_offset_on_children() {
    let viewport = crate::app::Viewport {
        width: 300,
        height: 200,
    };
    let build = |spacer_h: u32| {
        View::VStack(vec![
            View::Text("header".to_owned()).frame(None, Some(spacer_h)),
            View::VStack(vec![View::Text("child".to_owned())]),
        ])
        .build()
        .expect("tree builds")
        .tree
    };
    let tree1 = build(10);
    let tree2 = build(50);
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_layout_motion_interpolation(true);

    renderer
        .draw(
            &mut Scene::new(),
            &tree1,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame 1");
    renderer
        .draw(
            &mut Scene::new(),
            &tree2,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("frame 2");

    let parent_path = tree2.root.children[1].identity.clone();
    let child_path = tree2.root.children[1].children[0].identity.clone();
    let parent_tween = renderer
        .layout_motion_tweens
        .get(&parent_path)
        .expect("moved ancestor gets layout motion tween");
    assert!(
        (parent_tween.start_offset[1] - (-40.0)).abs() < 0.5,
        "ancestor offset should match -40px, got {:?}",
        parent_tween.start_offset
    );
    assert!(
        !renderer.layout_motion_tweens.contains_key(&child_path),
        "child that moved only with its ancestor must not get a duplicate compounding tween; got {:?}",
        renderer.layout_motion_tweens.keys().collect::<Vec<_>>()
    );
}
