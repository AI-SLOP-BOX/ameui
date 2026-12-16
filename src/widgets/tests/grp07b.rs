use super::*;

#[test]
fn drag_release_stretch_is_bounded_proportional_and_recorded_at_release() {
    use crate::widgets::interaction_helpers::{
        DRAG_RELEASE_REFERENCE_SPEED, DRAG_RELEASE_STRETCH_MAX, drag_release_stretch,
    };

    // Pure helper: rest at zero, velocity-proportional until the cap,
    // direction-agnostic, and finite for bogus host speeds (REQ-259).
    assert_eq!(drag_release_stretch(0.0), 1.0);
    let slow = drag_release_stretch(DRAG_RELEASE_REFERENCE_SPEED * 0.25);
    let fast = drag_release_stretch(DRAG_RELEASE_REFERENCE_SPEED * 0.5);
    assert!(
        slow > 1.0 && fast > slow,
        "stretch grows with release speed"
    );
    assert!(fast < 1.0 + DRAG_RELEASE_STRETCH_MAX);
    assert_eq!(
        drag_release_stretch(DRAG_RELEASE_REFERENCE_SPEED * 4.0),
        1.0 + DRAG_RELEASE_STRETCH_MAX,
        "stretch saturates at the ceiling"
    );
    assert_eq!(
        drag_release_stretch(-600.0),
        drag_release_stretch(600.0),
        "release direction does not change the stretch"
    );
    assert_eq!(drag_release_stretch(f32::NAN), 1.0);
    assert_eq!(drag_release_stretch(f32::INFINITY), 1.0);

    // Real wiring: a fast pointer release records the helper's factor against
    // the dragged source identity, which its next paint samples and decays.
    let tree = View::Frame {
        width: Some(120),
        height: Some(40),
        animation: None,
        child: Box::new(View::DragSource {
            action_id: "drag".to_owned(),
            payload: "payload".to_owned(),
            child: Box::new(View::Text("Card".to_owned())),
        }),
    }
    .build()
    .expect("tree builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 200,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw succeeds");
    assert_eq!(renderer.drag_source_bounds.len(), 1, "source recorded");
    let bounds = &renderer.drag_source_bounds[0];
    let identity = bounds.identity.clone();
    let cx = f64::from(bounds.x + bounds.width * 0.5);
    let cy = f64::from(bounds.y + bounds.height * 0.5);

    assert!(
        renderer.begin_pointer_drag(cx, cy),
        "press grabs the source"
    );
    assert!(
        renderer.update_pointer_drag(cx + 8.0, cy).is_some(),
        "drag activates past the threshold"
    );
    // Deterministic release: 60 px in 50 ms => 1200 px/s (full stretch budget).
    let base = std::time::Instant::now();
    renderer.drag_release_samples.clear();
    renderer.drag_release_samples.push((base, (0.0, 0.0)));
    renderer
        .drag_release_samples
        .push((base + std::time::Duration::from_millis(50), (60.0, 0.0)));
    let release = renderer.end_pointer_drag(cx + 60.0, cy);
    assert!(release.0, "an active drag ended");

    assert!(
        renderer.has_pending_drag_release_stretch(),
        "host can see a stretch is waiting for the next paint"
    );
    let (recorded_identity, recorded) = renderer
        .recorded_drag_release_stretch()
        .expect("stretch recorded at release");
    assert_eq!(recorded_identity, identity, "attached to the drag source");
    assert!(
        (recorded - drag_release_stretch(DRAG_RELEASE_REFERENCE_SPEED)).abs() < 1e-3,
        "recorded factor comes from the pure helper (got {recorded})"
    );
    assert!(
        (recorded - (1.0 + DRAG_RELEASE_STRETCH_MAX)).abs() < 1e-3,
        "release speed saturates the stretch budget"
    );

    // The next paint samples the factor for that source only, then springs
    // back to rest once the horizon passes.
    let sampled = renderer
        .sample_drag_release_stretch(&identity)
        .expect("source samples its stretch");
    assert!(
        sampled <= recorded && sampled > 1.0,
        "sampled factor decays from the peak"
    );
    assert_eq!(
        renderer.sample_drag_release_stretch(&crate::view::NodePath::default()),
        None,
        "an unrelated node is not stretched"
    );
    renderer.set_drag_release_stretch_stamp(base - std::time::Duration::from_millis(600));
    assert_eq!(renderer.sample_drag_release_stretch(&identity), None);
    assert_eq!(renderer.recorded_drag_release_stretch(), None);
    assert!(!renderer.has_pending_drag_release_stretch());
}

#[test]
fn command_palette_scroll_window_follows_selection_and_pointer_activation() {
    use crate::view::{CommandEntry, CommandPaletteView, View};

    let commands: Vec<CommandEntry> = (1..=12)
        .map(|i| CommandEntry::new(format!("c{i:02}"), format!("Command {i:02}")))
        .collect();
    let tree = View::CommandPalette(CommandPaletteView::new(commands).action_id("exec"))
        .build()
        .expect("builds palette")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();

    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 520,
                height: 420,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("initial render");
    let bounds = renderer.palette_bounds[0].clone();
    assert!(matches!(
        renderer.palette_pointer_down(
            &mut states,
            f64::from(bounds.x + 40.0),
            f64::from(bounds.y + 12.0),
        ),
        crate::widgets::PalettePointerOutcome::Focused(_)
    ));

    for _ in 0..9 {
        assert!(renderer.palette_move_selection(&mut states, 1));
    }
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 520,
                height: 420,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("scrolled render");

    let bottom_row_y = f64::from(
        bounds.y
            + crate::widgets::PALETTE_QUERY_ROW_HEIGHT
            + crate::widgets::PALETTE_ROW_HEIGHT * 7.0
            + 4.0,
    );
    let outcome =
        renderer.palette_pointer_down(&mut states, f64::from(bounds.x + 40.0), bottom_row_y);
    assert_eq!(
        outcome,
        crate::widgets::PalettePointerOutcome::Activated(bounds.id, "c10".to_owned())
    );
}

#[test]
fn virtual_list_stale_range_and_singular_transforms_do_not_panic_or_poison_nan() {
    use crate::view::{SliderView, View};

    let tree = View::VirtualList {
        height: 120,
        row_height: 30,
        total_count: 2,
        start_index: 0,
        overscan: 1,
        grid: None,
        variable_height: false,
        source_id: None,
        scrollbar: crate::view::ScrollbarVisibility::Auto,
        children: vec![
            (
                crate::view::StableKey::from("r0"),
                View::Text("Row 0".to_owned()),
            ),
            (
                crate::view::StableKey::from("r1"),
                View::Text("Row 1".to_owned()),
            ),
        ],
    }
    .build()
    .expect("builds virtual list")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let motion = states
        .state_for(&tree.root.identity, ScrollMotion::default())
        .expect("scroll motion");
    motion.set(ScrollMotion {
        offset: f32::NAN,
        overscroll: f32::NAN,
        ..Default::default()
    });
    renderer
        .virtual_ranges
        .insert(tree.root.identity.clone(), 0..50);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 320,
                height: 240,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("stale virtual range clamped cleanly");

    assert_eq!(renderer.update_table_column_drag(f64::NAN), None);
    assert_eq!(renderer.update_gradient_drag(f64::NAN), None);

    let slider_tree = View::Slider(SliderView::new(0.5, 0.0, 1.0))
        .build()
        .expect("builds slider")
        .tree;
    renderer.slider_bounds.push(SliderBounds {
        id: slider_tree.root.id,
        identity: slider_tree.root.identity.clone(),
        x: 0.0,
        y: 0.0,
        width: 100.0,
        height: 24.0,
        value: 0.5,
        min: 0.0,
        max: 1.0,
        disabled: false,
        scrub: None,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::new([0.0; 6]),
    });
    renderer.active_slider = Some(slider_tree.root.identity.clone());
    assert_eq!(renderer.update_slider_drag(50.0, 12.0), None);
    assert!(renderer.slider_bounds[0].value.is_finite());

    renderer.open_select = Some(slider_tree.root.identity);
    renderer.select_search_query = "abc".to_owned();
    renderer.select_search_preedit = "あ".to_owned();
    assert!(renderer.close_select_menu());
    assert!(renderer.select_search_query.is_empty());
    assert!(renderer.select_search_preedit.is_empty());
}

#[test]
fn password_field_selected_text_returns_none() {
    let context = crate::state::StateContext::default();
    let built = View::TextField(TextFieldView::new("s3cr3t", "Password").password(true))
        .build()
        .expect("password field builds");
    let mut renderer = WidgetRenderer::new();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &built.tree,
            Viewport {
                width: 240,
                height: 80,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("draws");
    assert!(renderer.move_focus(false));
    let field = renderer.focused_field().expect("focused").clone();
    field.editor.update(|ed| {
        ed.anchor = 0;
        ed.cursor = field.value.len();
    });
    assert_eq!(renderer.selected_text(), None);
}

#[test]
fn block_selection_insert_dedups_overlapping_ranges_and_strips_control_chars() {
    let context = crate::state::StateContext::default();
    let built = View::TextArea(TextAreaView::new("abcd\nefgh", "Editor"))
        .build()
        .expect("text area builds");
    let mut renderer = WidgetRenderer::new();
    let mut states = context.view_state_store();
    renderer
        .draw(
            &mut Scene::new(),
            &built.tree,
            Viewport {
                width: 240,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("draws");
    assert!(renderer.move_focus(false));
    let field = renderer.focused_field().expect("focused").clone();
    field.editor.update(|ed| {
        // Overlapping and unsorted ranges must not panic on replace_range.
        ed.block_selection = Some(vec![5..7, 0..3, 1..4]);
    });
    let (_, updated) = renderer
        .insert_text("X\x00Y")
        .expect("block insert succeeds");
    assert!(!updated.contains('\x00'));
    assert_eq!(updated, "XYd\nXYgh");
}

#[test]
fn text_field_selection_spans_handles_reversed_range() {
    let mut renderer = WidgetRenderer::new();
    let forward = renderer.text_field_selection_spans("hello", 1, 4, 14.0, 200.0);
    let reversed = renderer.text_field_selection_spans("hello", 4, 1, 14.0, 200.0);
    assert_eq!(forward, reversed);
}

#[test]
fn pagination_and_slider_queries_handle_extreme_and_inverted_bounds() {
    let mut renderer = WidgetRenderer::new();
    let pag_id = ViewId(101);
    let pag_path = crate::view::NodePath::default();
    renderer.pagination_bounds.push(PaginationBounds {
        id: pag_id,
        identity: pag_path.clone(),
        x: 0.0,
        y: 0.0,
        width: 120.0,
        height: 32.0,
        page: i64::MAX,
        total_pages: i64::MAX,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.focused_pagination = Some(pag_path);
    assert_eq!(renderer.adjust_focused_pagination(1), None);

    let slider_path = crate::view::NodePath::default();
    renderer.slider_bounds.push(SliderBounds {
        id: ViewId(102),
        identity: slider_path.clone(),
        x: 0.0,
        y: 40.0,
        width: 120.0,
        height: 24.0,
        value: 5.0,
        min: 10.0,
        max: 0.0,
        disabled: false,
        scrub: None,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    renderer.focused_slider = Some(slider_path);
    let adjusted = renderer.adjust_focused_slider(1.0, false);
    assert!(adjusted.is_some());
}

#[test]
fn timeline_knob_picker_tooltip_and_ink_handle_non_finite_or_degenerate_inputs() {
    use crate::widgets::interaction_helpers::clamp_picker_cursor_position;
    use crate::widgets::knob_interaction::knob_value_from_delta;
    use crate::widgets::tooltip::resolve_tooltip_rect;

    // Inverted bounds & NaN on knob_value_from_delta must not panic.
    let v = knob_value_from_delta(5.0, 1.0, 0.1, 1, false, 10.0, 0.0);
    assert!((0.0..=10.0).contains(&v));
    assert_eq!(
        knob_value_from_delta(1.0, 1.0, 0.1, 1, false, f64::NAN, 10.0),
        0.0
    );

    // Negative / NaN area on color picker cursor clamp must not panic.
    let (px, py) = clamp_picker_cursor_position(f32::NAN, 5.0, 10.0, 20.0, -4.0, -8.0, 6.0);
    assert!(px.is_finite() && py.is_finite());

    // NaN in tooltip placement must remain finite.
    let rect = resolve_tooltip_rect(
        [f32::NAN, f32::NAN, 40.0, 20.0],
        f32::NAN,
        24.0,
        400.0,
        300.0,
    );
    assert!(rect.iter().all(|c| c.is_finite()));

    // Unknown PageId in InkCanvas::strokes must return empty slice instead of panicking.
    let ink = crate::ink_canvas::InkCanvas::new(1);
    let other_ink = crate::ink_canvas::InkCanvas::new(3);
    assert!(
        ink.strokes(other_ink.page_at(2).expect("page 2"))
            .is_empty()
    );

    // Timeline navigation/drag/scroll with NaN inputs must not panic or poison.
    let mut renderer = WidgetRenderer::new();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let id = ViewId(202);
    let path = crate::view::NodePath::default();
    renderer.timeline_bounds.push(TimelineBounds {
        id,
        identity: path.clone(),
        playhead: 1.0,
        duration: f64::NAN,
        zoom: None,
        offset: None,
        header_indent: 0.0,
        axis: crate::view::TimelineTimeAxis::Seconds,
        markers: Vec::new(),
        loop_region: None,
        loop_gesture_band: false,
        selection: None,
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 48.0,
        ruler_height: 24.0,
        disabled: false,
        clips: Vec::new(),
        paint_transform: vello::kurbo::Affine::IDENTITY,
    });
    assert_eq!(
        renderer.scroll_timeline_at(&mut states, 50.0, 30.0, 0.0, f64::NAN, true),
        (false, None)
    );
    assert!(!renderer.seek_focused_timeline(&mut states, false).is_some());
    renderer.active_timeline = Some((
        path,
        TimelineDragMode::Pan {
            start_x: 10.0,
            start_offset: 0.0,
        },
    ));
    assert!(
        renderer
            .update_timeline_drag(&mut states, f64::NAN, 30.0)
            .is_none()
    );
}
