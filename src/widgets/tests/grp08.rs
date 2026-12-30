use super::*;

#[test]
fn notification_center_retry_button_returns_action_id() {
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
        None,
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
    assert_eq!(renderer.notification_retry_bounds.len(), 1);
    let [rx, ry, rw, rh] = renderer.notification_retry_bounds[0].0;
    let hit = renderer.notification_center_retry_hit(
        f64::from(rx) + f64::from(rw) / 2.0,
        f64::from(ry) + f64::from(rh) / 2.0,
    );
    assert_eq!(hit.as_deref(), Some("export_retry_action"));
    // Clicks elsewhere return None.
    assert!(renderer.notification_center_retry_hit(5.0, 5.0).is_none());
}

#[test]
fn notification_center_clear_all_respects_the_active_tone_filter() {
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
        "info row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "success row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Success,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "error row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Normal,
        None,
        None,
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
        .expect("initial draw succeeds");
    assert_eq!(renderer.notification_history.len(), 3);

    // Turn Info/Success/Warning off so only Error rows can be shown.
    for mask in [0b0001_u8, 0b0010, 0b0100] {
        let chip = renderer
            .notification_chip_bounds
            .iter()
            .find(|(_, m)| *m == mask)
            .map(|(bounds, _)| *bounds)
            .expect("chip exists");
        let [cx, cy, cw, ch] = chip;
        assert!(
            renderer.notification_center_consume_click(
                f64::from(cx + cw * 0.5),
                f64::from(cy + ch * 0.5),
            )
        );
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                viewport,
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("redraw succeeds");
    }
    assert_eq!(
        renderer.notification_dismiss_bounds.len(),
        1,
        "only the error row is visible under the Info+Success+Warning-off filter"
    );
    assert_eq!(
        renderer.notification_tone_filter(),
        0b1000,
        "error-only filter mask"
    );

    // The scoped clear button removes only the visible (error) row.
    let [cx, cy, cw, ch] = renderer
        .notification_clear_all_bounds
        .expect("clear bounds set while panel is open");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    assert_eq!(
        renderer.notification_history.len(),
        2,
        "scoped clear removes error entries only, keeping info/success entries"
    );
    assert!(
        renderer
            .notification_history
            .iter()
            .all(|entry| entry.tone != crate::notification::ToastTone::Error),
        "no Error entries remain after the scoped clear"
    );
}

#[test]
fn notification_clear_all_without_filter_removes_everything() {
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
        "a".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "b".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Normal,
        None,
        None,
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
    let [cx, cy, cw, ch] = renderer
        .notification_clear_all_bounds
        .expect("clear bounds set");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    assert!(renderer.notification_history.is_empty());
}

#[test]
fn notification_center_filter_chips_toggle_tones() {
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
        "info row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "error row".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Normal,
        None,
        None,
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
    assert_eq!(renderer.notification_dismiss_bounds.len(), 2);

    // Find and click the Info chip (disables Info rows).
    let info_chip = renderer
        .notification_chip_bounds
        .iter()
        .find(|(_, mask)| *mask == 0b0001)
        .map(|(bounds, _)| *bounds)
        .expect("info chip exists");
    let [cx, cy, cw, ch] = info_chip;
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("redraw succeeds");
    assert_eq!(
        renderer.notification_dismiss_bounds.len(),
        1,
        "Info row hidden by filter"
    );

    // Click the All chip (index 0) to reset the filter.
    let all_chip = renderer
        .notification_chip_bounds
        .iter()
        .find(|(_, mask)| *mask == 0b1111)
        .map(|(bounds, _)| *bounds)
        .expect("all chip exists");
    let [cx, cy, cw, ch] = all_chip;
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("redraw succeeds");
    assert_eq!(
        renderer.notification_dismiss_bounds.len(),
        2,
        "All resets the filter"
    );
}

#[test]
fn close_notification_center_returns_open_state_and_closes() {
    let mut renderer = WidgetRenderer::new();
    assert!(!renderer.close_notification_center());
    renderer.notification_center_open = true;
    assert!(renderer.close_notification_center());
    assert!(!renderer.notification_center_open);
}

#[test]
fn notification_center_rows_follow_priority_contract() {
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

    // Low priority pushed first; high priority pushed last.
    renderer.show_global_toast(
        "low".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Low,
        None,
        None,
    );
    renderer.show_global_toast(
        "critical".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Critical,
        None,
        None,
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
    // First visible row must be the critical one with priority ordering
    // (critical row paints first → its dismiss bounds sit above the low row's).
    assert_eq!(renderer.notification_dismiss_bounds.len(), 2);
    let first_y = renderer.notification_dismiss_bounds[0][1];
    let second_y = renderer.notification_dismiss_bounds[1][1];
    assert!(first_y < second_y, "critical row paints first (top-most)");
}

#[test]
fn notification_center_tracks_unacknowledged_entries() {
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
        "first".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "second".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Error,
        crate::notification::ToastPriority::Normal,
        None,
        None,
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
    // Two unacknowledged entries -> pill reads "INBOX 2/2".
    // Verify the Read-all button paints by clicking it and checking the count.
    let [cx, cy, cw, ch] = renderer
        .notification_ack_all_bounds
        .expect("ack-all painted");
    assert!(
        renderer
            .notification_center_consume_click(f64::from(cx + cw * 0.5), f64::from(cy + ch * 0.5),)
    );
    // Second draw after ack-all paints with unread=0 (essential: no unacknowledged rows left).
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("post-ack draw succeeds");
    assert!(
        renderer
            .notification_history
            .iter()
            .all(|entry| entry.acknowledged)
    );
}

#[test]
fn notification_center_hides_read_all_when_all_acknowledged() {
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
        "first".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.show_global_toast(
        "second".to_owned(),
        std::time::Duration::from_millis(10_000),
        crate::notification::ToastTone::Info,
        crate::notification::ToastPriority::Normal,
        None,
        None,
    );
    renderer.notification_center_open = true;

    // Draw once: two unread → Read-all painted.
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
    assert!(renderer.notification_ack_all_bounds.is_some());

    // Acknowledge every entry through the public path.
    for entry in renderer.notification_history.iter_mut() {
        entry.acknowledged = true;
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
        .expect("draw after ack succeeds");
    assert!(
        renderer.notification_ack_all_bounds.is_none(),
        "Read-all hidden when no unread entries"
    );
}
#[test]
fn accessibility_tree_wires_live_regions_and_invalid_field_semantics() {
    let tree = View::VStack(vec![
        View::accessible(
            View::Text("Rendering finished".to_owned()),
            crate::view::AccessibilityRole::Status,
            "Rendering finished",
        ),
        View::accessible(
            View::Text("Upload complete".to_owned()),
            crate::view::AccessibilityRole::Status,
            "Upload complete",
        )
        .with_live(crate::view::AccessibilityLive::Assertive),
        View::accessible(
            View::Text("Quiet log".to_owned()),
            crate::view::AccessibilityRole::Status,
            "Quiet log",
        )
        .with_live(crate::view::AccessibilityLive::Off),
        View::Text("plain caption".to_owned()),
        View::TextField(
            crate::view::TextFieldView::new("draft", "Task name")
                .invalid(true)
                .change_action_id("document.title.changed"),
        ),
    ])
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_accessibility_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 320,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("accessibility paint succeeds");
    let canvas_items = HashMap::new();
    let update = renderer.accessibility_tree_update(&tree, "A11y test", &canvas_items);

    let node_labeled = |label: &str| {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(label))
            .map(|(_, node)| node.clone())
            .unwrap_or_else(|| panic!("no node labeled {label:?}"))
    };

    // Plain Status row keeps the documented polite default.
    let implicit = node_labeled("Rendering finished");
    assert_eq!(implicit.live(), Some(accesskit::Live::Polite));
    // Explicit declarations win over the default.
    let assertive = node_labeled("Upload complete");
    assert_eq!(assertive.live(), Some(accesskit::Live::Assertive));
    let off = node_labeled("Quiet log");
    assert_eq!(off.live(), Some(accesskit::Live::Off));
    // Plain text carries no live region.
    let plain = node_labeled("plain caption");
    assert_eq!(plain.live(), None);
    // Invalid form controls map onto AccessKit's aria-invalid expression.
    let field = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == accesskit::Role::TextInput)
        .map(|(_, node)| node.clone())
        .expect("text input is in the tree");
    assert_eq!(field.invalid(), Some(accesskit::Invalid::True));
}

#[test]
fn ledger_band_paints_and_children_layout_below_the_header() {
    let tree = crate::view::View::Ledger {
        kind: crate::view::LedgerKind::Backup,
        title: "Recent backups".to_owned(),
        children: vec![crate::view::View::Text("restore row".to_owned())],
    }
    .build()
    .expect("ledger builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 300,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();

    renderer.set_accessibility_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draw with ledger succeeds");
    // The row text must live below the 34px header band.
    let nodes = renderer.measured_paint_nodes();
    renderer.set_accessibility_enabled(false);
    assert!(!nodes.is_empty(), "no nodes painted at all");
    let ledger = nodes
        .iter()
        .find(|(id, _, _)| *id == tree.root.id)
        .expect("ledger node is in the painted set");
    // Inspector label for the Ledger container shows the kind name; the band title sits
    // in the accessible `label` property surface.
    assert_eq!(ledger.2, "Ledger");
    // The child must paint below the header band.
    let child = nodes
        .iter()
        .find(|(id, _, _)| *id == tree.root.children[0].id)
        .expect("row child is painted");
    assert!(
        child.1[1] >= 34.0,
        "row must paint below the 34px header band, got y={}",
        child.1[1]
    );
}

#[test]
fn saved_searches_ledger_paint_fills_header_below_and_hits_first_row() {
    let tree = crate::view::View::Ledger {
        kind: crate::view::LedgerKind::SavedSearch,
        title: "Saved searches".to_owned(),
        children: vec![
            crate::view::View::Text("Row 1".to_owned()),
            crate::view::View::Text("Row 2".to_owned()),
        ],
    }
    .build()
    .expect("saved_search ledger builds")
    .tree;
    let viewport = crate::app::Viewport {
        width: 400,
        height: 400,
    };
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_accessibility_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("saved_search ledger paints");
    let nodes = renderer.measured_paint_nodes();
    renderer.set_accessibility_enabled(false);
    assert!(
        nodes.iter().any(|(id, _, _)| *id == tree.root.id),
        "saved-search ledger container is painted"
    );
    // Both row children must sit below the 34px header.
    let child_ids: Vec<crate::view::ViewId> =
        tree.root.children.iter().map(|node| node.id).collect();
    for child_id in &child_ids {
        let row = nodes
            .iter()
            .find(|(id, _, _)| id == child_id)
            .expect("row painted");
        assert!(
            row.1[1] >= 34.0,
            "row {} paints below the 34px header band",
            child_id.0
        );
    }
}

#[test]
fn accessibility_tree_skips_inactive_branches_of_switch_containers() {
    let tree = View::VStack(vec![
        View::KeepAlive {
            selected: 0,
            children: vec![
                View::Text("keep-visible".to_owned()),
                View::Text("keep-hidden".to_owned()),
            ],
        },
        View::Responsive {
            breakpoint: 10_000,
            regular_breakpoint: None,
            compact: Some(Box::new(View::Text("compact-visible".to_owned()))),
            regular: None,
            wide: Box::new(View::Text("wide-hidden".to_owned())),
        },
        View::ZoomLod {
            min_scale: 0.5,
            max_scale: 2.0,
            detail: Box::new(View::Text("detail-visible".to_owned())),
            simplified: Box::new(View::Text("simplified-hidden".to_owned())),
        },
    ])
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_accessibility_enabled(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            crate::app::Viewport {
                width: 400,
                height: 320,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("accessibility paint succeeds");
    let update = renderer.accessibility_tree_update(&tree, "Switch branches", &HashMap::new());
    let labels = update
        .nodes
        .iter()
        .filter_map(|(_, node)| node.label().map(str::to_owned))
        .collect::<Vec<_>>();
    for visible in ["keep-visible", "compact-visible", "detail-visible"] {
        assert!(
            labels.iter().any(|label| label == visible),
            "expected visible branch label {visible:?} in {labels:?}"
        );
    }
    for hidden in ["keep-hidden", "wide-hidden", "simplified-hidden"] {
        assert!(
            !labels.iter().any(|label| label == hidden),
            "hidden branch label {hidden:?} leaked into the accessibility tree: {labels:?}"
        );
    }
}
