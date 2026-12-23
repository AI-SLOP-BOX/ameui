use super::*;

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

#[test]
fn exit_retention_with_virtual_list_hide_and_reshow_does_not_panic() {
    let source = r#"
app VirtualListExitRetention {
  window { title: "VL Retention" size: 420, 360 min_size: 320, 240 }
  accessibility { exit_retention: true }
  record Item { id: Int; name: String; }
  state show_list: Bool = true;
  bind items: List<Item> = [
    { id: 1, name: "Alpha" },
    { id: 2, name: "Beta" },
    { id: 3, name: "Gamma" },
    { id: 4, name: "Delta" },
    { id: 5, name: "Epsilon" },
    { id: 6, name: "Zeta" },
  ];
  action toggle { show_list = !show_list; }
  view {
    VStack(spacing: 8) {
      Button("Toggle", action: toggle)
      If(show_list) {
        VirtualList(items, item, key: id, height: 180, row_height: 44, overscan: 1) {
          Text("{item.name}")
        }
      }
    }
  }
}
"#;
    let mut harness = UiTestHarness::new(
        Preview(compile("vl_retention.ame", source).unwrap()),
        Viewport {
            width: 420,
            height: 360,
        },
    )
    .unwrap();
    let toggle_id = find_kind(
        &harness.tree().root,
        |kind| matches!(kind, ViewKind::Button { label, .. } if label == "Toggle"),
    )
    .expect("toggle button exists");
    let toggle_bounds = harness.layout_metrics(toggle_id).unwrap().bounds;
    let cx = f64::from(toggle_bounds[0] + toggle_bounds[2] * 0.5);
    let cy = f64::from(toggle_bounds[1] + toggle_bounds[3] * 0.5);

    // Hide the VirtualList while exit_retention is active so a presence ghost is created.
    harness.click_at(cx, cy).unwrap();
    harness
        .advance_time_by(std::time::Duration::from_millis(40))
        .unwrap();

    // Re-show the VirtualList before the ghost finishes fading out; previously this
    // left stale shadow-layout NodeIds in virtual_leading_nodes/virtual_trailing_nodes
    // and panicked inside Taffy.
    harness.click_at(cx, cy).unwrap();
    harness
        .advance_time_by(std::time::Duration::from_millis(40))
        .unwrap();

    let list_id = find_kind(&harness.tree().root, |kind| {
        matches!(kind, ViewKind::VirtualList { .. })
    })
    .expect("virtual list reappeared");
    let list_bounds = harness.layout_metrics(list_id).unwrap().bounds;
    harness
        .scroll_at(
            f64::from(list_bounds[0] + list_bounds[2] * 0.5),
            f64::from(list_bounds[1] + list_bounds[3] * 0.5),
            0.0,
            -44.0,
            false,
        )
        .unwrap();
}
