use super::*;

fn sample_workspace() -> Workspace {
    let mut ws = Workspace::new("arrange");
    ws.add_panel(
        "timeline",
        PanelPlacement::Dock {
            side: DockSide::Bottom,
            rect: Rect::new(0.0, 900.0, 1920.0, 180.0),
        },
        PanelRole::Primary,
    )
    .unwrap();
    ws.add_panel(
        "mixer",
        PanelPlacement::Float {
            rect: Rect::new(1600.0, 700.0, 500.0, 400.0),
        },
        PanelRole::Auxiliary,
    )
    .unwrap();
    ws.add_panel(
        "browser",
        PanelPlacement::Tab {
            group: "left".to_string(),
            rect: Rect::new(-40.0, 120.0, 240.0, 360.0),
        },
        PanelRole::Auxiliary,
    )
    .unwrap();
    ws
}

#[test]
fn saved_workspace_restores_with_all_panels_on_screen_after_resolution_change() {
    // Completion pin: a saved 1920x1080 workspace restored at 800x600 must
    // leave *every* panel fully inside the new viewport.
    let saved = sample_workspace().save();
    let smaller = Viewport::size(800.0, 600.0);
    let restored = Workspace::restore(&saved, smaller);

    assert_eq!(restored.panel_names().count(), 3);
    for name in restored.panel_names().collect::<Vec<_>>() {
        let rect = restored.panel(name).unwrap().placement.rect();
        assert!(
            rect.is_within(smaller),
            "panel {name} restored off-screen: {rect:?}"
        );
    }
    // The oversized/floating panel must actually shrink, not just move.
    let mixer = restored.panel("mixer").unwrap().placement.rect();
    assert!(mixer.width <= smaller.width && mixer.height <= smaller.height);
    // The left-side tab had a negative x and must be pulled in.
    assert!(restored.panel("browser").unwrap().placement.rect().x >= 0.0);
}

#[test]
fn clamp_rect_moves_partly_offscreen_rect_without_resizing_it() {
    let clamped = clamp_rect(
        Rect::new(1800.0, 500.0, 200.0, 100.0),
        Viewport::size(1920.0, 1080.0),
    );
    assert_eq!(clamped, Rect::new(1720.0, 500.0, 200.0, 100.0));
}

#[test]
fn clamp_rect_shrinks_oversized_rect_to_the_viewport() {
    assert_eq!(
        clamp_rect(
            Rect::new(-100.0, -100.0, 3000.0, 2000.0),
            Viewport::size(800.0, 600.0),
        ),
        Rect::new(0.0, 0.0, 800.0, 600.0),
    );
}

#[test]
fn clamp_rect_respects_a_nonzero_viewport_origin_on_monitor_change() {
    let monitor = Viewport::new(-1920.0, 0.0, 1920.0, 1080.0);
    let clamped = clamp_rect(Rect::new(100.0, 100.0, 200.0, 100.0), monitor);
    assert_eq!(clamped, Rect::new(-200.0, 100.0, 200.0, 100.0));
    assert!(clamped.is_within(monitor));
}

#[test]
fn clamp_rect_is_total_for_non_finite_input() {
    let clamped = clamp_rect(
        Rect::new(f32::NAN, f32::INFINITY, f32::NAN, -5.0),
        Viewport::size(640.0, 480.0),
    );
    assert!(clamped.is_within(Viewport::size(640.0, 480.0)));
    assert!(clamped.width.is_finite() && clamped.height.is_finite());
}

#[test]
fn hidden_tab_state_survives_save_and_restore() {
    // Completion pin: hidden tab internal state must come back intact.
    let mut ws = sample_workspace();
    ws.set_hidden("browser", true).unwrap();
    {
        let state = ws.panel_state_mut("browser").unwrap();
        state.scroll_offset = 128.0;
        state.focus_target = Some("filter_field".to_string());
        state
            .values
            .insert("query".to_string(), "drums".to_string());
    }
    let saved = ws.save();
    let restored = Workspace::restore(&saved, Viewport::size(1024.0, 768.0));

    assert!(restored.is_hidden("browser"));
    assert!(matches!(
        restored.panel("browser").unwrap().placement,
        PanelPlacement::Hidden { .. }
    ));
    let state = restored.get_hidden_state("browser").unwrap();
    assert!(state.hidden);
    assert_eq!(state.scroll_offset, 128.0);
    assert_eq!(state.focus_target.as_deref(), Some("filter_field"));
    assert_eq!(state.values.get("query").map(String::as_str), Some("drums"));
    // The stashed pre-hidden placement is preserved and clamped as well.
    let previous = state.restore_placement.as_ref().unwrap();
    assert!(matches!(previous, PanelPlacement::Tab { .. }));
    assert!(previous.rect().is_within(Viewport::size(1024.0, 768.0)));
}

#[test]
fn unhiding_restores_previous_placement_and_clears_hidden_flag() {
    let mut ws = sample_workspace();
    let original = ws.panel("mixer").unwrap().placement.clone();
    ws.set_hidden("mixer", true).unwrap();
    assert!(ws.is_hidden("mixer"));
    ws.set_hidden("mixer", false).unwrap();

    assert!(!ws.is_hidden("mixer"));
    assert_eq!(ws.panel("mixer").unwrap().placement, original);
    let state = ws.get_hidden_state("mixer").unwrap();
    assert!(!state.hidden);
    assert!(state.restore_placement.is_none());
}

#[test]
fn narrow_viewport_tabifies_auxiliary_panels_but_keeps_primary_content() {
    let saved = sample_workspace().save();
    let policy = LayoutPolicy {
        tabify_below_width: 1000.0,
        ..LayoutPolicy::default()
    };

    let narrow = Workspace::restore_with_policy(&saved, Viewport::size(800.0, 600.0), &policy);
    assert!(matches!(
        narrow.panel("mixer").unwrap().placement,
        PanelPlacement::Tab { ref group, .. } if group == "auxiliary"
    ));
    assert!(matches!(
        narrow.panel("browser").unwrap().placement,
        PanelPlacement::Tab { .. }
    ));
    assert!(matches!(
        narrow.panel("timeline").unwrap().placement,
        PanelPlacement::Dock { .. }
    ));

    // Same policy, wide viewport: floating panel must stay floating.
    let wide = Workspace::restore_with_policy(&saved, Viewport::size(1920.0, 1080.0), &policy);
    assert!(matches!(
        wide.panel("mixer").unwrap().placement,
        PanelPlacement::Float { .. }
    ));
}

#[test]
fn hidden_panel_is_never_tabified_on_a_narrow_viewport() {
    let mut ws = sample_workspace();
    ws.set_hidden("mixer", true).unwrap();
    let saved = ws.save();
    let policy = LayoutPolicy {
        tabify_below_width: 1000.0,
        ..LayoutPolicy::default()
    };
    let restored =
        Workspace::restore_with_policy(&saved, Viewport::size(480.0, 320.0), &policy);
    assert!(matches!(
        restored.panel("mixer").unwrap().placement,
        PanelPlacement::Hidden { .. }
    ));
    // ... but its stashed placement is still clamped/tabified for unhide.
    let previous = restored
        .get_hidden_state("mixer")
        .unwrap()
        .restore_placement
        .as_ref()
        .unwrap();
    assert!(previous.rect().is_within(Viewport::size(480.0, 320.0)));
}

#[test]
fn snapshot_is_a_detached_copy_of_the_live_workspace() {
    let mut ws = sample_workspace();
    let saved = ws.save();
    ws.add_panel(
        "later",
        PanelPlacement::Float {
            rect: Rect::new(10.0, 10.0, 100.0, 100.0),
        },
        PanelRole::Auxiliary,
    )
    .unwrap();
    assert_eq!(saved.name, "arrange");
    assert!(!saved.panels.contains_key("later"));
    assert_eq!(saved.panels.len(), 3);
}

#[test]
fn snapshot_round_trips_through_serde() {
    let mut ws = sample_workspace();
    ws.set_hidden("browser", true).unwrap();
    let saved = ws.save();
    let json = serde_json::to_string(&saved).unwrap();
    let decoded: WorkspaceSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, saved);
    let restored = Workspace::restore(&decoded, Viewport::size(800.0, 600.0));
    assert!(restored.is_hidden("browser"));
}

#[test]
fn invalid_mutations_are_rejected_without_changing_the_workspace() {
    let mut ws = sample_workspace();
    assert_eq!(
        ws.add_panel(
            "timeline",
            PanelPlacement::Float {
                rect: Rect::new(0.0, 0.0, 1.0, 1.0),
            },
            PanelRole::Primary,
        ),
        Err(WorkspaceError::DuplicatePanel("timeline".to_string()))
    );
    assert_eq!(
        ws.add_panel(
            "",
            PanelPlacement::Float {
                rect: Rect::new(0.0, 0.0, 1.0, 1.0),
            },
            PanelRole::Primary,
        ),
        Err(WorkspaceError::EmptyName)
    );
    assert_eq!(
        ws.set_hidden("missing", true),
        Err(WorkspaceError::MissingPanel("missing".to_string()))
    );
    assert_eq!(ws.panel_names().count(), 3);
}
