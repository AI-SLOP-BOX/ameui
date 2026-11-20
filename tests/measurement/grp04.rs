use super::*;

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
