    use super::*;
    use crate::view::{ButtonView, View};

    #[test]
    fn reconcile_preserves_retained_ids_and_tracks_dirty_props() {
        let now = Instant::now();
        let tree1 = View::VStack(vec![
            View::Text("Static".into()),
            View::Button(ButtonView::new("Count: 0")),
        ])
        .build()
        .expect("builds")
        .tree;

        let mut retained = RetainedTree::new();
        let s1 = retained.reconcile(&tree1.root, now);
        assert_eq!(s1.mounted, 3);
        assert_eq!(s1.reused, 0);

        let root_id = retained.root().expect("root");
        let text_id = retained.get(root_id).unwrap().children[0];
        let btn_id = retained.get(root_id).unwrap().children[1];
        retained.clear_dirty_recursive(root_id);

        // Rebuild with only the button label changed.
        let tree2 = View::VStack(vec![
            View::Text("Static".into()),
            View::Button(ButtonView::new("Count: 1")),
        ])
        .build()
        .expect("builds")
        .tree;

        let s2 = retained.reconcile(&tree2.root, now);
        assert_eq!(s2.reused, 3);
        assert_eq!(s2.updated_props, 1);
        assert_eq!(retained.get(root_id).unwrap().children[0], text_id);
        assert_eq!(retained.get(root_id).unwrap().children[1], btn_id);
        assert!(retained.get(text_id).unwrap().dirty.is_empty());
        assert!(
            retained
                .get(btn_id)
                .unwrap()
                .dirty
                .contains(DirtyFlags::NEEDS_LAYOUT | DirtyFlags::NEEDS_PAINT)
        );
        assert!(
            retained
                .get(root_id)
                .unwrap()
                .dirty
                .contains(DirtyFlags::CHILD_NEEDS_LAYOUT | DirtyFlags::CHILD_NEEDS_PAINT)
        );
    }

    #[test]
    fn dirty_layout_bubbling_stops_at_relayout_boundary() {
        let now = Instant::now();
        let tree1 = View::VStack(vec![View::Frame {
            width: Some(200),
            height: Some(100),
            animation: None,
            child: Box::new(View::Text("A".into())),
        }])
        .build()
        .expect("builds")
        .tree;

        let mut retained = RetainedTree::new();
        retained.reconcile(&tree1.root, now);
        let root_id = retained.root().unwrap();
        let frame_id = retained.get(root_id).unwrap().children[0];
        assert!(retained.get(frame_id).unwrap().is_relayout_boundary);
        retained.clear_dirty_recursive(root_id);

        let tree2 = View::VStack(vec![View::Frame {
            width: Some(200),
            height: Some(100),
            animation: None,
            child: Box::new(View::Text("B".into())),
        }])
        .build()
        .expect("builds")
        .tree;

        let stats = retained.reconcile(&tree2.root, now);
        assert_eq!(stats.relayout_roots, 1);
        assert!(
            retained
                .get(frame_id)
                .unwrap()
                .dirty
                .contains(DirtyFlags::CHILD_NEEDS_LAYOUT)
        );
        // Relayout boundary stops CHILD_NEEDS_LAYOUT from bubbling to root.
        assert!(
            !retained
                .get(root_id)
                .unwrap()
                .dirty
                .contains(DirtyFlags::CHILD_NEEDS_LAYOUT)
        );
    }

    #[test]
    fn repaint_boundary_caches_and_invalidates_vello_scene() {
        let now = Instant::now();
        let tree = View::Card(vec![View::Text("Hello".into())])
            .build()
            .expect("builds")
            .tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree.root, now);
        let card_id = retained.root().unwrap();
        assert!(retained.get(card_id).unwrap().is_repaint_boundary);
        assert!(retained.clean_boundary_scene(card_id).is_none());

        assert!(retained.store_boundary_scene(card_id, vello::Scene::new()));
        assert!(retained.clean_boundary_scene(card_id).is_some());

        // Mutating child invalidates the parent repaint boundary scene.
        let tree2 = View::Card(vec![View::Text("World".into())])
            .build()
            .expect("builds")
            .tree;
        let stats = retained.reconcile(&tree2.root, now);
        assert_eq!(stats.repaint_boundaries_invalidated, 1);
        assert!(retained.clean_boundary_scene(card_id).is_none());
    }

    #[test]
    fn frame_pipeline_guard_enforces_unidirectional_passes() {
        let mut guard = FramePipelineGuard::new();
        assert!(guard.begin_event().is_ok());
        assert!(guard.assert_can_mutate_structure().is_err());
        assert!(guard.begin_paint().is_err());
        assert!(guard.begin_update_lifecycle().is_ok());
        assert!(guard.assert_can_mutate_structure().is_ok());
        assert!(guard.begin_layout().is_ok());
        assert!(guard.assert_can_mutate_structure().is_err());
        assert!(guard.begin_paint().is_ok());
        guard.finish_frame();
        assert_eq!(guard.current_pass(), FramePass::Idle);
    }

    #[test]
    fn binding_arena_resolves_state_path_and_detects_stale_handles() {
        let mut bindings = BindingArena::new();
        let path = StatePath::from_dotted("layers.id:42.opacity");
        let handle = bindings.resolve_or_insert(path.clone(), 0.5_f32);
        assert_eq!(bindings.get(handle), Some(&0.5));

        let fake_node = RetainedNodeId {
            index: 0,
            generation: 1,
        };
        assert!(bindings.subscribe(handle, fake_node));
        assert_eq!(bindings.set(handle, 0.5), Ok(false));
        assert!(bindings.drain_dirty_subscribers().is_empty());

        assert_eq!(bindings.set(handle, 0.8), Ok(true));
        assert_eq!(bindings.drain_dirty_subscribers(), vec![fake_node]);

        assert!(bindings.remove(handle));
        assert!(bindings.set(handle, 1.0).is_err());
    }

    #[test]
    fn binding_arena_hybrid_static_and_dynamic_slots() {
        let mut bindings = BindingArena::with_static_slots([
            (StatePath::from_dotted("count"), 10_i64),
            (StatePath::from_dotted("title"), 20_i64),
        ]);
        assert_eq!(bindings.static_count(), 2);

        let static_h0 = BindingHandle::static_slot(0);
        let static_h1 = BindingHandle::static_slot(1);
        assert!(static_h0.is_static());
        assert_eq!(bindings.get(static_h0), Some(&10));
        assert_eq!(bindings.get(static_h1), Some(&20));
        assert_eq!(bindings.get_static(1), Some(&20));
        assert_eq!(bindings.set_static(0, 42), Ok(true));
        assert_eq!(bindings.get_static(0), Some(&42));

        // Hybrid resolution returns the same static handle with generation = 0.
        let resolved_static = bindings.resolve_or_insert(StatePath::from_dotted("count"), 99);
        assert_eq!(resolved_static, static_h0);
        assert_eq!(bindings.get(resolved_static), Some(&42));

        // Static slots cannot be removed.
        assert!(!bindings.remove(static_h0));
        assert_eq!(bindings.get_static(0), Some(&42));

        // Dynamic slots live at static_count.. with generation >= 1.
        let dyn_h = bindings.resolve_or_insert(StatePath::from_dotted("embedded.zoom"), 100);
        assert!(!dyn_h.is_static());
        assert_eq!(dyn_h.slot, 2);
        assert!(dyn_h.generation >= 1);
        assert!(bindings.remove(dyn_h));
        assert!(bindings.get(dyn_h).is_none());
    }

    #[test]
    fn retained_node_embedded_text_layout_invalidates_on_props_change() {
        let now = Instant::now();
        let tree1 = View::Text("Hello".into()).build().expect("builds").tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree1.root, now);
        let root_id = retained.root().unwrap();
        assert!(retained.cached_text_layout(root_id).is_none());

        let cached = CachedTextLayout {
            content_hash: 123,
            available_width_bits: 100.0_f32.to_bits(),
            scaled_size_bits: 14.0_f32.to_bits(),
            wrap_tag: 2,
            max_lines: None,
            layout: parley::Layout::new(),
        };
        assert!(retained.store_text_layout(root_id, cached));
        assert_eq!(
            retained.cached_text_layout(root_id).map(|c| c.content_hash),
            Some(123)
        );

        // Same props keep the embedded layout
        retained.reconcile(&tree1.root, now);
        assert!(retained.cached_text_layout(root_id).is_some());

        // Changing text invalidates the embedded layout
        let tree2 = View::Text("World".into()).build().expect("builds").tree;
        retained.reconcile(&tree2.root, now);
        assert!(retained.cached_text_layout(root_id).is_none());
    }

    #[test]
    fn exit_retention_freezes_snapshot_and_resets_on_reentry() {
        let t0 = Instant::now();
        let tree_with = View::VStack(vec![View::AnimatedVisibility {
            child: Box::new(View::Text("Toast".into())),
        }])
        .build()
        .expect("builds")
        .tree;
        let tree_without = View::VStack(vec![]).build().expect("builds").tree;

        let mut retained = RetainedTree::new();
        retained.reconcile(&tree_with.root, t0);
        let root_id = retained.root().unwrap();
        let anim_id = retained.get(root_id).unwrap().children[0];
        assert!(retained.get(anim_id).unwrap().exit_grace.is_some());
        assert!(!retained.get(anim_id).unwrap().is_exiting());

        // Vanish at t0 + 10ms -> transitions to Exiting(FrozenSnapshot)
        let t1 = t0 + Duration::from_millis(10);
        let stats = retained.reconcile(&tree_without.root, t1);
        assert_eq!(stats.exit_retained, 1);
        assert!(retained.get(anim_id).unwrap().is_exiting());

        // Still exiting at t0 + 100ms
        let t2 = t0 + Duration::from_millis(100);
        let stats2 = retained.reconcile(&tree_without.root, t2);
        assert_eq!(stats2.exit_retained, 1);

        // Re-appear at t0 + 120ms -> mounts active node
        let t3 = t0 + Duration::from_millis(120);
        retained.reconcile(&tree_with.root, t3);
        let new_anim_id = retained.get(root_id).unwrap().children[0];
        assert!(!retained.get(new_anim_id).unwrap().is_exiting());

        // Vanish again and wait past 220ms -> unmounted
        let t4 = t0 + Duration::from_millis(130);
        retained.reconcile(&tree_without.root, t4);
        assert!(retained.get(new_anim_id).unwrap().is_exiting());
        let t5 = t0 + Duration::from_millis(400);
        let stats_end = retained.reconcile(&tree_without.root, t5);
        assert_eq!(stats_end.exit_retained, 0);
        assert!(retained.get(anim_id).is_none());
        assert!(retained.get(new_anim_id).is_none());
    }

    #[test]
    fn retained_tree_hit_test_uses_cumulative_affine_and_skips_exiting() {
        let now = Instant::now();
        let tree = View::VStack(vec![
            View::Text("ChildA".into()),
            View::AnimatedVisibility {
                child: Box::new(View::Text("Exiting".into())),
            },
        ])
        .build()
        .expect("builds")
        .tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree.root, now);
        let root_id = retained.root().unwrap();
        let child_a = retained.get(root_id).unwrap().children[0];
        let anim_id = retained.get(root_id).unwrap().children[1];

        // Root translates by (+100, +50), child_a scales 2x at local (0, 0, 20, 10)
        retained.set_node_bounds(root_id, [0.0, 0.0, 400.0, 400.0]);
        retained.set_node_visual_transform(
            root_id,
            vello::kurbo::Affine::translate((100.0, 50.0)),
        );
        retained.set_node_bounds(child_a, [0.0, 0.0, 20.0, 10.0]);
        retained.set_node_visual_transform(child_a, vello::kurbo::Affine::scale(2.0));
        retained.set_node_bounds(anim_id, [0.0, 0.0, 100.0, 100.0]);

        // World point (130, 65) -> root local (30, 15) -> child_a local (15, 7.5), inside [0..20, 0..10]
        assert_eq!(retained.world_to_local(child_a, 130.0, 65.0), Some((15.0, 7.5)));
        // Topmost child_a vs anim_id: anim_id is later in children, so at (130, 65) -> root local (30, 15) anim_id hits first while Active
        assert_eq!(retained.hit_test_point(130.0, 65.0), Some(anim_id));

        // Transition anim_id to Exiting -> hit_test_point must skip Exiting and hit child_a
        let tree_without_anim = View::VStack(vec![View::Text("ChildA".into())])
            .build()
            .expect("builds")
            .tree;
        retained.reconcile(&tree_without_anim.root, now + Duration::from_millis(10));
        assert!(retained.get(anim_id).unwrap().is_exiting());
        assert_eq!(retained.world_to_local(anim_id, 130.0, 65.0), None);
        assert_eq!(retained.hit_test_point(130.0, 65.0), Some(child_a));
    }

    #[test]
    fn leaf_prop_fast_path_updates_dirty_flags_without_structural_relower() {
        let now = Instant::now();
        let tree = View::VStack(vec![
            View::Text("00:00".into()),
            View::ProgressBar(10),
        ])
        .build()
        .expect("builds")
        .tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree.root, now);
        let root_id = retained.root().unwrap();
        let text_id = retained.get(root_id).unwrap().children[0];
        let progress_id = retained.get(root_id).unwrap().children[1];
        retained.clear_dirty_recursive(root_id);

        let mut arena = BindingArena::with_static_slots([
            (StatePath::from_dotted("progress"), 10_i64),
            (StatePath::from_dotted("timecode"), 0_i64),
        ]);
        let h_prog = BindingHandle::static_slot(0);
        let h_time = BindingHandle::static_slot(1);
        assert!(arena.subscribe_leaf_prop(h_prog, progress_id, LeafPropTarget::ProgressBarValue));
        assert!(arena.subscribe_leaf_prop(h_time, text_id, LeafPropTarget::TextContent));

        arena.set_static(0, 50).unwrap();
        assert!(arena.can_fast_path_dirty());
        let updates = arena.drain_dirty_leaf_updates().expect("fast path");
        assert_eq!(updates, vec![(progress_id, h_prog, LeafPropTarget::ProgressBarValue)]);
        let flags = retained.apply_leaf_prop_dirty(progress_id, LeafPropTarget::ProgressBarValue);
        assert_eq!(flags, DirtyFlags::NEEDS_PAINT | DirtyFlags::NEEDS_A11Y);
        assert!(!retained.get(progress_id).unwrap().dirty.contains(DirtyFlags::NEEDS_LAYOUT));
        assert!(retained.get(progress_id).unwrap().dirty.contains(DirtyFlags::NEEDS_PAINT));

        // TextContent requires NEEDS_LAYOUT | NEEDS_PAINT
        arena.set_static(1, 42).unwrap();
        let text_updates = arena.drain_dirty_leaf_updates().expect("fast path");
        assert_eq!(text_updates, vec![(text_id, h_time, LeafPropTarget::TextContent)]);
        let text_flags = retained.apply_leaf_prop_dirty(text_id, LeafPropTarget::TextContent);
        assert_eq!(text_flags, DirtyFlags::NEEDS_LAYOUT | DirtyFlags::NEEDS_PAINT | DirtyFlags::NEEDS_A11Y);
    }

    #[test]
    fn leaf_prop_dirty_sets_needs_a11y_and_drain_clears_it() {
        let now = Instant::now();
        let tree_view = View::VStack(vec![View::Text("Hello".into())]).build().unwrap().tree;
        let mut tree = RetainedTree::new();
        tree.reconcile(&tree_view.root, now);
        let root_id = tree.root().unwrap();
        let text_id = tree.get(root_id).unwrap().children[0];
        let initial = tree.drain_dirty_a11y_nodes();
        assert!(initial.contains(&text_id));
        assert!(tree.drain_dirty_a11y_nodes().is_empty());

        let flags = tree.apply_leaf_prop_dirty(text_id, LeafPropTarget::TextContent);
        assert!(flags.contains(DirtyFlags::NEEDS_A11Y));
        assert!(tree.get(root_id).unwrap().dirty.contains(DirtyFlags::CHILD_NEEDS_A11Y));
        let drained = tree.drain_dirty_a11y_nodes();
        assert_eq!(drained, vec![text_id]);
        assert!(!tree.get(root_id).unwrap().dirty.contains(DirtyFlags::CHILD_NEEDS_A11Y));
    }

    #[test]
    fn reactive_propagation_halts_after_max_hops() {
        let mut arena = BindingArena::<i32>::new();
        let slot = arena.resolve_or_insert(StatePath::default(), 0);
        arena.begin_reactive_frame();
        for i in 1..=MAX_REACTIVE_PROPAGATION_HOPS {
            assert!(arena.set(slot, i as i32).unwrap());
            let _ = arena.drain_dirty_subscribers();
        }
        assert!(arena.take_propagation_warning().is_none());
        assert!(arena.set(slot, 999).unwrap());
        let halted = arena.drain_dirty_subscribers();
        assert!(halted.is_empty());
        assert!(arena.take_propagation_warning().is_some());
    }

    #[test]
    fn sweep_unsubscribes_unmounted_nodes_from_binding_arena() {
        let now = Instant::now();
        let tree1 = View::VStack(vec![
            View::Text("keep".into()),
            View::ProgressBar(10),
        ])
        .build()
        .expect("builds")
        .tree;
        let mut retained = RetainedTree::new();
        retained.reconcile(&tree1.root, now);
        let root_id = retained.root().unwrap();
        let keep_id = retained.get(root_id).unwrap().children[0];
        let drop_id = retained.get(root_id).unwrap().children[1];

        let mut arena = BindingArena::with_static_slots([
            (StatePath::from_dotted("keep"), 1_i64),
            (StatePath::from_dotted("drop"), 10_i64),
        ]);
        let h_keep = BindingHandle::static_slot(0);
        let h_drop = BindingHandle::static_slot(1);
        assert!(arena.subscribe_leaf_prop(h_keep, keep_id, LeafPropTarget::TextContent));
        assert!(arena.subscribe_leaf_prop(h_drop, drop_id, LeafPropTarget::ProgressBarValue));

        // Unmount the ProgressBar
        let tree2 = View::VStack(vec![View::Text("keep".into())])
            .build()
            .expect("builds")
            .tree;
        retained.reconcile(&tree2.root, now);
        let swept = retained.take_last_swept_ids();
        assert_eq!(swept, vec![drop_id]);
        assert_eq!(arena.unsubscribe_nodes(&swept), 1);
        assert!(retained.take_last_swept_ids().is_empty());

        // Setting the unsubscribed slot no longer targets the dead node
        arena.set_static(1, 99).unwrap();
        assert!(!arena.can_fast_path_dirty());
        assert!(arena.drain_dirty_subscribers().is_empty());

        // Surviving subscription still fast-paths
        arena.set_static(0, 2).unwrap();
        assert!(arena.can_fast_path_dirty());
        assert_eq!(
            arena.drain_dirty_leaf_updates(),
            Some(vec![(keep_id, h_keep, LeafPropTarget::TextContent)])
        );
    }
