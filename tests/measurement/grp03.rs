use super::*;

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
fn color_picker_release_callback_commits_once_per_gesture() {
    use ame_ui::view::ColorPickerView;
    use std::{cell::RefCell, rc::Rc};

    let changes = Rc::new(RefCell::new(0usize));
    let releases = Rc::new(RefCell::new(Vec::<String>::new()));
    let change_counter = changes.clone();
    let release_sink = releases.clone();
    let mut harness = UiTestHarness::from_view_factory(
        move || {
            let changes = change_counter.clone();
            let releases = release_sink.clone();
            View::ColorPicker(
                ColorPickerView::new("#3355FF")
                    .on_change(move |_| *changes.borrow_mut() += 1)
                    .on_release(move |color| releases.borrow_mut().push(color)),
            )
        },
        Viewport {
            width: 300,
            height: 300,
        },
        1.0,
    )
    .unwrap();

    let picker = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::ColorPicker { .. })
    })
    .expect("color picker should exist");
    let bounds = harness.layout_metrics(picker).unwrap().bounds;
    let field_y = f64::from(bounds[1] + 10.0);
    let bright_x = f64::from(bounds[0] + bounds[2] * 0.9);
    let dim_x = f64::from(bounds[0] + bounds[2] * 0.1);

    assert!(
        harness
            .drag_color_picker_to(picker, bright_x, field_y)
            .unwrap()
    );
    assert_eq!(
        releases.borrow().len(),
        1,
        "one drag must produce exactly one release commit"
    );
    assert!(
        *changes.borrow() > 1,
        "a drag must still stream per-move changes"
    );
    assert!(
        harness
            .drag_color_picker_to(picker, dim_x, field_y)
            .unwrap()
    );
    assert_eq!(
        releases.borrow().len(),
        2,
        "each gesture commits exactly once"
    );
    for color in releases.borrow().iter() {
        assert!(
            ame_ui::view::is_valid_hex_color(color),
            "release callback must carry #RRGGBB, got {color}"
        );
    }
}
