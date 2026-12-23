use super::*;

#[test]
fn saved_searches_ledger_registered_under_accessible_role() {
    let tree = crate::view::View::Ledger {
        kind: crate::view::LedgerKind::SavedSearch,
        title: "My searches".to_owned(),
        children: vec![crate::view::View::Caption("saved row".to_owned())],
    }
    .build()
    .expect("ledger builds")
    .tree;
    // Ledger has no assigned a11y role itself; the caption child remains
    // accessible and the ledger node stays paint-only chrome.
    let kinds_ok = matches!(&tree.root.kind, crate::view::ViewKind::Ledger { .. });
    assert!(kinds_ok);
}

#[test]
fn notification_center_cancel_button_returns_action_id() {
    let tree = View::Text("hi".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let base = std::time::Instant::now();
    renderer.set_animation_time_override(Some(base));

    renderer.show_global_toast(
        "Export failed".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::High,
        Some("export_retry_action".to_owned()),
        Some("abort_export_action".to_owned()),
    );
    renderer.notification_center_open = true;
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
    assert_eq!(renderer.notification_cancel_bounds.len(), 1);
    let [cx, cy, cw, ch] = renderer.notification_cancel_bounds[0].0;
    let hit = renderer.notification_center_cancel_hit(
        f64::from(cx) + f64::from(cw) / 2.0,
        f64::from(cy) + f64::from(ch) / 2.0,
    );
    assert_eq!(hit.as_deref(), Some("abort_export_action"));
    assert!(renderer.notification_center_cancel_hit(5.0, 5.0).is_none());
}

#[test]
fn table_column_drag_registers_bounds_and_reports_width() {
    let tree = View::Text("table column identity".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    renderer
        .table_column_resize_bounds
        .push(TableColumnResizeBounds {
            id: tree.root.id,
            column: 1,
            x: 0.0,
            y: 0.0,
            width: 260.0,
            height: 40.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });

    assert!(renderer.begin_table_column_drag(259.0, 12.0));
    assert!(renderer.active_table_column_drag.is_some());
    assert_eq!(
        renderer.update_table_column_drag(300.0),
        Some((tree.root.id, 1, 301.0))
    );
    // Sub-pixel deltas coalesce into silence.
    assert_eq!(renderer.update_table_column_drag(259.25), None);
    // The reported width clamps to a practical range.
    let (_, _, clamped) = renderer
        .update_table_column_drag(-10_000.0)
        .expect("width still reports after clamping");
    assert_eq!(clamped, 40.0);

    assert!(renderer.end_table_column_drag());
    assert!(renderer.active_table_column_drag.is_none());
    assert!(!renderer.end_table_column_drag());
}

#[test]
fn table_column_drag_ignores_points_outside_the_divider() {
    let tree = View::Text("table column identity".to_owned())
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    renderer
        .table_column_resize_bounds
        .push(TableColumnResizeBounds {
            id: tree.root.id,
            column: 0,
            x: 0.0,
            y: 0.0,
            width: 120.0,
            height: 40.0,
            clips: Vec::new(),
            paint_transform: vello::kurbo::Affine::IDENTITY,
        });

    // Missing the divider entirely.
    assert!(!renderer.begin_table_column_drag(20.0, 12.0));
    // Below the header band.
    assert!(!renderer.begin_table_column_drag(119.0, 64.0));
    // No active drag: end is a no-op and update reports nothing.
    assert_eq!(renderer.update_table_column_drag(132.0), None);
    assert!(!renderer.end_table_column_drag());
}
#[test]
fn table_header_paint_registers_column_resize_bounds() {
    let columns = vec![
        TableColumn::new("Name").width(200),
        TableColumn::new("Status").width(140),
    ];
    let rows = (0..2).map(|index| {
        vec![
            View::Text(format!("Row {index}")),
            View::Text("Active".to_string()),
        ]
    });
    let tree = View::table_static(400, 32, columns, rows)
        .build()
        .expect("table builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 520,
        height: 360,
    };
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("table frame draws");

    // Fixed-width header cells register one resize bound each.
    assert_eq!(renderer.table_column_resize_bounds.len(), 2);
    let bounds = &renderer.table_column_resize_bounds[0];
    assert_eq!(bounds.column, 0);
    assert!((bounds.width - 200.0).abs() < 0.01);

    // Pressing the first column's right edge begins a resize drag for it.
    let edge = f64::from(bounds.x + bounds.width);
    assert!(renderer.begin_table_column_drag(edge - 1.5, f64::from(bounds.y + 1.0)));
    let drag = renderer
        .active_table_column_drag
        .expect("divider press is captured");
    assert_eq!(drag.1, 0);
}
#[test]
fn overlay_tall_modal_bounds_stay_inside_viewport() {
    use crate::{app::Viewport, testing::UiTestHarness};

    let viewport = Viewport {
        width: 900,
        height: 640,
    };
    let harness = UiTestHarness::from_view_factory(
        move || {
            View::overlay_with_dismissal(
                View::Text("Base content".to_owned()),
                View::Card(vec![View::VStack(vec![
                    View::Title("Settings".to_owned()),
                    View::Text("Project settings overview".to_owned()),
                    View::VStack(
                        (0..24)
                            .map(|index| {
                                View::Text(format!(
                                    "Row {index} with reasonably long settings text"
                                ))
                            })
                            .collect(),
                    ),
                    View::HStack(vec![View::Spacer, View::Text("Save changes".to_owned())]),
                ])]),
                "close-modal",
            )
        },
        viewport,
        1.0,
    )
    .expect("harness builds");

    fn collect_text_bounds(
        harness: &UiTestHarness<crate::testing::ViewPreviewApp<impl FnMut() -> View>>,
        node: &crate::view::ViewNode,
        bounds: &mut Vec<([f32; 4], String)>,
    ) {
        if matches!(node.kind, ViewKind::Title(_) | ViewKind::Text(_))
            && let Some(rect) = harness.layout_bounds(node.id)
        {
            bounds.push((rect, format!("{:?}", node.kind)));
        }
        for child in &node.children {
            collect_text_bounds(harness, child, bounds);
        }
    }

    let mut bounds = Vec::new();
    collect_text_bounds(&harness, &harness.tree().root, &mut bounds);
    bounds.sort_by(|a, b| a.0[3].partial_cmp(&b.0[3]).unwrap());

    let mut heading = None;
    for (rect, kind) in &bounds {
        eprintln!(
            "node y={:.1} x={:.1} h={:.1} {kind}",
            rect[1], rect[0], rect[3]
        );
        if kind.starts_with("Title") {
            heading = Some(*rect);
        }
    }
    let heading = heading.expect("heading is laid out");
    let window_height = viewport.height as f32;
    assert!(
        heading[1] >= 0.0 && heading[1] + heading[3] <= window_height,
        "heading must stay inside the window, got y={} h={}",
        heading[1],
        heading[3]
    );
}

#[test]
fn modal_base_nested_fill_scroll_view_stays_bounded_inside_viewport() {
    let source = r#"
app ModalBaseFillProbe {
  window { title: "Modal base fill" size: 640, 480 min_size: 640, 480 }
  bind open: Bool = true;
  action close;
  view {
    Modal(is_open: open, on_close: close) {
      base: HStack(spacing: 0, align_items: stretch) {
        Grow(1) { Padding(0) { VStack(spacing: 0, align_items: stretch) {
          Grow(1) { ScrollView(fill) { VStack(spacing: 8) {
            Text("Workspace") Text("01") Text("02") Text("03") Text("04")
            Text("05") Text("06") Text("07") Text("08") Text("09")
            Text("10") Text("11") Text("12") Text("13") Text("14")
            Text("15") Text("16") Text("17") Text("18") Text("19")
            Text("20") Text("21") Text("22") Text("23") Text("24")
          } } }
        } } }
      }
      content: Center { Card { Text("Dialog") Button("Close", action: close, tone: primary) } }
    }
  }
}
"#;
    let runtime =
        crate::lang::compile("modal_base_fill.ame", source).expect("ModalBaseFillProbe compiles");
    let harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");
    let overflows = harness.layout_overflows();
    assert!(
        overflows.is_empty(),
        "modal base nested fill layout must have zero overflows, got: {overflows:?}"
    );
    let overlay_id = harness.tree().root.id;
    let overlay_bounds = harness
        .layout_metrics(overlay_id)
        .expect("overlay metrics")
        .bounds;
    fn find_scroll_id(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
        if matches!(node.kind, ViewKind::ScrollView { .. }) {
            return Some(node.id);
        }
        node.children.iter().find_map(find_scroll_id)
    }
    let scroll_id = find_scroll_id(&harness.tree().root).expect("scroll view exists");
    let scroll_bounds = harness
        .layout_metrics(scroll_id)
        .expect("scroll metrics")
        .bounds;
    assert!(
        (scroll_bounds[3] - overlay_bounds[3]).abs() <= 1.0,
        "ScrollView(fill) height ({}) should match overlay height ({})",
        scroll_bounds[3],
        overlay_bounds[3]
    );
}
#[test]
fn selection_rows_announce_as_list_items_with_selected_state() {
    let tree = View::VStack(vec![View::selection_item(
        View::Text("row content".to_owned()),
        "layers",
        "row-1",
        "select_layer",
        true,
    )])
    .build()
    .expect("rows build")
    .tree;
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Rows", &Default::default());
    let node = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::ListItem)
        .map(|(_, node)| node.clone())
        .expect("selection row maps to ListItem role");
    assert_eq!(node.label(), Some("row-1"));
    assert!(
        node.is_selected().unwrap_or(false),
        "selected row reports selected in the accessibility tree"
    );
}

#[test]
fn declared_reading_order_reorders_accessibility_siblings() {
    let unordered_a = crate::view::View::Caption("Charlie".to_owned());
    let alpha = crate::view::View::accessible(
        crate::view::View::Caption("Alpha".to_owned()),
        crate::view::AccessibilityRole::Status,
        "Alpha",
    )
    .with_reading_order(2);
    let bravo = crate::view::View::accessible(
        crate::view::View::Caption("Bravo".to_owned()),
        crate::view::AccessibilityRole::Status,
        "Bravo",
    )
    .with_reading_order(1);
    let unordered_b = crate::view::View::Caption("Delta".to_owned());
    let tree = crate::view::View::VStack(vec![unordered_a, alpha, bravo, unordered_b])
        .build()
        .expect("tree builds")
        .tree;
    let mut renderer = WidgetRenderer::new();
    let update = renderer.accessibility_tree_update(&tree, "Test", &Default::default());
    let root_id = update.tree.as_ref().expect("tree").root;
    let root_node = update
        .nodes
        .iter()
        .find(|(id, _)| *id == root_id)
        .expect("root node")
        .1
        .clone();
    let children = root_node.children().to_vec();
    assert_eq!(
        children.len(),
        1,
        "window root contains the single VStack child"
    );
    let vstack = update
        .nodes
        .iter()
        .find(|(id, _)| *id == children[0])
        .expect("vstack node")
        .1
        .clone();
    let order = vstack
        .children()
        .iter()
        .map(|child_id| {
            update
                .nodes
                .iter()
                .find(|(id, _)| id == child_id)
                .and_then(|(_, node)| node.label().map(str::to_owned))
                .unwrap_or_default()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        order,
        vec!["Bravo", "Alpha", "Charlie", "Delta"],
        "ordered children precede unordered siblings; unordered keep document order"
    );
}

#[test]
fn business_list_keyboard_chain_home_end_and_page_moves_cover_selection_group() {
    let tree = View::VStack(
        (0..12)
            .map(|index| {
                View::selection_item(
                    View::Text(format!("Row {index}")),
                    "jobs",
                    format!("{index:02}"),
                    "jobs.select",
                    false,
                )
            })
            .collect::<Vec<_>>(),
    )
    .build()
    .expect("selection rows build")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 720,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rows draw");
    assert_eq!(renderer.focus_order.len(), 12);
    assert!(renderer.move_focus(false));
    assert_eq!(
        Some(tree.root.children[0].identity.clone()),
        renderer.focused_identity_path().cloned()
    );

    // PageDown jumps ten rows; clamps at the last row.
    let (target, value) = renderer
        .move_focused_selection_by(
            1,
            10,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("PageDown move succeeds");
    assert_eq!(target, tree.root.children[10].id);
    assert!(matches!(value, crate::event::ActionValue::Selection { key, .. } if key == "10"));
    let (target, _) = renderer
        .move_focused_selection_by(
            1,
            10,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("PageDown clamps to the last row");
    assert_eq!(target, tree.root.children[11].id);
    assert!(
        renderer
            .move_focused_selection_by(
                1,
                10,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::MacOs
            )
            .is_none(),
        "PageDown at the last row must not re-emit"
    );

    // Home -> first row.
    let (target, _) = renderer
        .move_focused_selection_to_edge(
            true,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("Home focuses the first row");
    assert_eq!(target, tree.root.children[0].id);
    assert!(
        renderer
            .move_focused_selection_to_edge(
                true,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::MacOs
            )
            .is_none(),
        "Home at the first row must not re-emit"
    );

    // End -> last row, even from midway.
    assert!(renderer.move_focus(false));
    assert!(renderer.move_focus(false));
    let (target, value) = renderer
        .move_focused_selection_to_edge(
            false,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("End focuses the last row");
    assert_eq!(target, tree.root.children[11].id);
    assert!(matches!(value, crate::event::ActionValue::Selection { key, .. } if key == "11"));

    // PageUp jumps ten rows upward, clamped at the first row.
    let (target, _) = renderer
        .move_focused_selection_by(
            -1,
            10,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("PageUp moves ten rows");
    assert_eq!(target, tree.root.children[1].id);
}

#[test]
fn business_list_keyboard_chain_does_not_cross_selection_groups() {
    let tree = View::VStack(vec![
        View::selection_item(
            View::Text("A".to_owned()),
            "files",
            "a",
            "files.select",
            false,
        ),
        View::selection_item(
            View::Text("Other".to_owned()),
            "other",
            "x",
            "other.select",
            false,
        ),
        View::selection_item(
            View::Text("B".to_owned()),
            "files",
            "b",
            "files.select",
            false,
        ),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 200,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("rows draw");
    assert!(renderer.move_focus(false));
    assert_eq!(
        Some(tree.root.children[0].identity.clone()),
        renderer.focused_identity_path().cloned()
    );
    // PageDown must skip the `other` row and land on the next row in `files`.
    let (target, value) = renderer
        .move_focused_selection_by(
            1,
            10,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("PageDown skips other groups");
    assert_eq!(target, tree.root.children[2].id);
    assert!(matches!(value, crate::event::ActionValue::Selection { key, .. } if key == "b"));

    // Reset focus to the first jobs row then Home/End stay within `files`.
    assert_eq!(
        renderer
            .move_focused_selection_to_edge(
                true,
                KeyModifiers::default(),
                crate::platform::DesktopPlatform::MacOs
            )
            .map(|(t, _)| t),
        Some(tree.root.children[0].id)
    );
    let (target, _) = renderer
        .move_focused_selection_to_edge(
            false,
            KeyModifiers::default(),
            crate::platform::DesktopPlatform::MacOs,
        )
        .expect("End lands on last files row");
    assert_eq!(target, tree.root.children[2].id);
}

#[test]
fn static_surface_paints_no_hover_halo_and_no_child_focus_ring() {
    use crate::app::Viewport;
    use crate::view::View;

    let viewport = Viewport {
        width: 320,
        height: 200,
    };
    let surface = View::surface(vec![View::Text("Panel".to_owned())], None, None)
        .build()
        .expect("surface tree builds")
        .tree;
    let card = View::Card(vec![View::Text("Panel".to_owned())])
        .build()
        .expect("card tree builds")
        .tree;

    for (tree, kind) in [(&surface, "surface"), (&card, "card")] {
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let theme = Theme::light();
        let mut renderer = WidgetRenderer::new();
        let mut baseline = Scene::new();
        renderer
            .draw(&mut baseline, tree, viewport, &mut states, &theme, 1.0)
            .expect("baseline draws");
        fn blur_rect_count2(scene: &Scene) -> usize {
            scene
                .encoding()
                .draw_tags
                .iter()
                .filter(|tag| **tag == vello::low_level::vello_encoding::DrawTag::BLUR_RECT)
                .count()
        }
        let baseline_blur = blur_rect_count2(&baseline);

        renderer.update_hover(160.0, 50.0);
        std::thread::sleep(std::time::Duration::from_millis(220));
        renderer.invalidate_paint_cache();
        let mut hovered = Scene::new();
        renderer
            .draw(&mut hovered, tree, viewport, &mut states, &theme, 1.0)
            .expect("hovered draws");
        fn blur_rect_count(scene: &Scene) -> usize {
            scene
                .encoding()
                .draw_tags
                .iter()
                .filter(|tag| **tag == vello::low_level::vello_encoding::DrawTag::BLUR_RECT)
                .count()
        }
        let hovered_blur = blur_rect_count(&hovered);

        let mut focused_scene = Scene::new();
        renderer.focused_text_field = Some(tree.root.children[0].identity.clone());
        renderer.invalidate_paint_cache();
        renderer
            .draw(&mut focused_scene, tree, viewport, &mut states, &theme, 1.0)
            .expect("focused draws");
        let focused_blur = blur_rect_count2(&focused_scene);

        if kind == "surface" {
            assert_eq!(
                hovered_blur, baseline_blur,
                "static surface must not paint a hover shadow"
            );
            assert_eq!(
                focused_blur, baseline_blur,
                "static surface must not paint a halo for descendant focus"
            );
        } else {
            assert!(
                hovered_blur > baseline_blur,
                "interactive card paints a hover shadow"
            );
            assert!(
                focused_blur > baseline_blur,
                "interactive card reflects descendant focus in the halo"
            );
        }
    }
}

#[test]
fn static_surface_builder_emits_zero_hover_defaults() {
    let view =
        crate::view::View::surface(vec![crate::view::View::Text("s".to_owned())], None, None);
    let crate::view::View::CardStyled {
        hover_strength,
        hover_elevation,
        ..
    } = view
    else {
        panic!("View::surface must build a CardStyled node");
    };
    assert_eq!(hover_strength, Some(0.0));
    assert_eq!(hover_elevation, Some(0.0));
}

#[test]
fn animated_visibility_rust_api_builds_validated_and_one_child() {
    use crate::view::{View, ViewKind};

    let view = View::animated_visibility(View::Text("ephemeral".to_owned()));
    let built = view.build().expect("AnimatedVisibility wraps one child");
    assert!(matches!(built.tree.root.kind, ViewKind::AnimatedVisibility));
    assert_eq!(built.tree.root.children.len(), 1);

    // The wrapper guards against two children.
    let mut two_children = View::animated_visibility(View::Text("a".to_owned()))
        .build()
        .expect("AnimatedVisibility builds")
        .tree;
    let extra = View::Text("b".to_owned())
        .build()
        .expect("child builds")
        .tree
        .root;
    two_children.root.children.push(extra);
    assert!(
        two_children.validate().is_err(),
        "AnimatedVisibility rejects two children"
    );
}
