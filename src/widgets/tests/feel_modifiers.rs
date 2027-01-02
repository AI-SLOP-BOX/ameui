//! Wiring pins for declarative feel modifiers (#3179, #3180, #3177).

use super::*;

fn draw(renderer: &mut WidgetRenderer, states: &mut ViewStateStore, tree: &ViewTree) {
    renderer
        .draw(
            &mut vello::Scene::new(),
            tree,
            crate::app::Viewport {
                width: 480,
                height: 240,
            },
            states,
            &Theme::light(),
            1.0,
        )
        .expect("tree paints");
}

#[test]
fn snap_to_others_modifier_enables_magnetic_snap_and_guides() {
    let tree = View::HStack(vec![
        View::Card(vec![View::Text("A".to_owned())]).frame(Some(100), Some(80)),
        View::Card(vec![View::Text("B".to_owned())]).frame(Some(100), Some(80)),
    ])
    .snap_to_others(8.0)
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    draw(&mut renderer, &mut states, &tree);

    assert_eq!(
        renderer.magnetic_snap_threshold(),
        Some(8.0),
        "the modifier configures the magnetic snap threshold"
    );
    let target = renderer.card_bounds[1].x;
    let (snapped_x, _, guides) = renderer.apply_magnetic_snap(target - 3.0, 40.0, false);
    assert_eq!(snapped_x, target, "near edge snaps exactly onto the card");
    assert!(
        !guides.is_empty(),
        "a guide segment is returned and recorded for paint"
    );
    assert_eq!(renderer.active_snap_guides().len(), guides.len());
    // Drawing again paints the guide overlay without panicking.
    draw(&mut renderer, &mut states, &tree);

    // Alt/Option bypass skips snapping and clears the guides.
    let (bypassed, _, bypass_guides) = renderer.apply_magnetic_snap(target - 3.0, 40.0, true);
    assert_eq!(bypassed, target - 3.0);
    assert!(bypass_guides.is_empty());
    assert!(renderer.active_snap_guides().is_empty());

    // Far from every edge never snaps.
    let (far_x, _, far_guides) = renderer.apply_magnetic_snap(-500.0, 40.0, false);
    assert_eq!(far_x, -500.0);
    assert!(far_guides.is_empty());
}

#[test]
fn marquee_modifier_drag_resolves_selection_and_cancel_discards() {
    let tree = View::VStack(
        ["alpha", "bravo", "charlie"]
            .into_iter()
            .map(|key| {
                View::selection_item(
                    View::Text(key.to_owned()).frame(Some(120), Some(20)),
                    "files",
                    key,
                    "files.select",
                    false,
                )
            })
            .collect(),
    )
    .frame(Some(200), Some(200))
    .marquee()
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    draw(&mut renderer, &mut states, &tree);
    assert!(
        renderer.marquee_surface_enabled(),
        "modifier enables marquee"
    );

    let targets = renderer.marquee_target_bounds();
    assert_eq!(targets.len(), 3, "three selectable rows");
    let first = targets[0].2;
    let last = targets[2].2;
    let start = (f64::from(first[0] + 2.0), f64::from(first[1] + 2.0));
    let end = (
        f64::from(first[0] + first[2] + 10.0),
        f64::from(last[1] + last[3] - 2.0),
    );
    assert!(renderer.begin_marquee_drag(start.0, start.1));
    assert!(renderer.update_marquee_drag(end.0, end.1));
    assert!(renderer.marquee_drag_rect().is_some());
    let actions = renderer.finish_marquee_drag(end.0, end.1);
    let keys: Vec<String> = actions
        .iter()
        .filter_map(|(_, value)| match value {
            crate::event::ActionValue::Selection { key, .. } => Some(key.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(keys, ["alpha", "bravo", "charlie"]);

    // Escape/cancel clears the rubber band without emitting selections.
    assert!(renderer.begin_marquee_drag(start.0, start.1));
    assert!(renderer.cancel_marquee_drag());
    assert!(renderer.marquee_drag_rect().is_none());
    assert!(renderer.finish_marquee_drag(end.0, end.1).is_empty());
}

#[test]
fn nudge_modifier_resolves_arrow_and_shift_deltas() {
    let tree = View::Button(crate::view::ButtonView::new("item").action_id("move_item"))
        .frame(Some(120), Some(32))
        .nudge(crate::nudge::NudgeSpec {
            step: 2.0,
            fine_step: 0.25,
            shift_multiplier: 5.0,
        })
        .build()
        .expect("tree builds")
        .tree;
    fn find_button(node: &crate::view::ViewNode) -> Option<crate::view::NodePath> {
        if matches!(node.kind, crate::view::ViewKind::Button { .. }) {
            return Some(node.identity.clone());
        }
        node.children.iter().find_map(find_button)
    }
    let button_identity = find_button(&tree.root).expect("button node exists");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    draw(&mut renderer, &mut states, &tree);
    renderer.focused_button = Some(button_identity);

    let (_, action, value) = renderer
        .nudge_focused_item("Named(ArrowRight)", false, false)
        .expect("nudge resolves for the focused item");
    assert_eq!(action, "move_item");
    assert_eq!(value, crate::event::ActionValue::Nudge { dx: 2.0, dy: 0.0 });

    let (_, _, shifted) = renderer
        .nudge_focused_item("Named(ArrowUp)", true, false)
        .expect("shift nudge resolves");
    assert_eq!(
        shifted,
        crate::event::ActionValue::Nudge { dx: 0.0, dy: -10.0 }
    );

    let (_, _, fine) = renderer
        .nudge_focused_item("Named(ArrowLeft)", false, true)
        .expect("fine nudge resolves");
    assert_eq!(
        fine,
        crate::event::ActionValue::Nudge { dx: -0.25, dy: 0.0 }
    );

    assert!(renderer.nudge_focused_item("KeyA", false, false).is_none());
}

#[test]
fn stagger_modifier_advances_children_in_sequence() {
    let tree = View::VStack(vec![
        View::Text("one".to_owned()),
        View::Text("two".to_owned()),
        View::Text("three".to_owned()),
    ])
    .frame(Some(160), Some(160))
    .stagger(100, 200, crate::feel_modifiers::StaggerEase::Linear, 12.0)
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let start = crate::wasm_time::Instant::now();
    renderer.set_animation_time_override(Some(start));
    draw(&mut renderer, &mut states, &tree);
    let at_start = renderer.last_stagger_progress().to_vec();
    assert_eq!(at_start, vec![0.0, 0.0, 0.0]);

    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_millis(150),
    ));
    draw(&mut renderer, &mut states, &tree);
    let midway = renderer.last_stagger_progress().to_vec();
    assert_eq!(midway.len(), 3);
    assert!((midway[0] - 0.75).abs() < 1e-3, "child 0 at 150/200: {midway:?}");
    assert!((midway[1] - 0.25).abs() < 1e-3, "child 1 at 50/200: {midway:?}");
    assert_eq!(midway[2], 0.0, "child 2 has not started yet");

    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_millis(600),
    ));
    draw(&mut renderer, &mut states, &tree);
    assert!(renderer
        .last_stagger_progress()
        .iter()
        .all(|p| (*p - 1.0).abs() < 1e-4));
}

#[test]
fn text_stagger_modifier_reveals_characters_over_time() {
    let tree = View::Text("hello".to_owned())
        .frame(Some(200), Some(40))
        .text_stagger(50, 100, 6.0)
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let start = crate::wasm_time::Instant::now();
    renderer.set_animation_time_override(Some(start));
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(renderer.last_text_stagger_revealed(), 0);

    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_millis(160),
    ));
    draw(&mut renderer, &mut states, &tree);
    let revealed = renderer.last_text_stagger_revealed();
    assert!(
        (2..5).contains(&revealed),
        "partial reveal expected at 160ms, got {revealed}"
    );

    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_millis(600),
    ));
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(renderer.last_text_stagger_revealed(), 5);
}

#[test]
fn rolling_number_paints_fixed_width_animated_number_frames() {
    let tree = View::Text("badge".to_owned())
        .rolling_number(42)
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let start = crate::wasm_time::Instant::now();
    renderer.set_animation_time_override(Some(start));
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(
        renderer.last_rolling_number_text(),
        Some("00.0"),
        "first frame is the padded start value"
    );

    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_secs(2),
    ));
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(
        renderer.last_rolling_number_text(),
        Some("42.0"),
        "settled roll shows the target value at fixed width"
    );
}

#[test]
fn stagger_keeps_requesting_frames_until_every_child_finishes() {
    let tree = View::VStack(vec![
        View::Text("one".to_owned()),
        View::Text("two".to_owned()),
        View::Text("three".to_owned()),
    ])
    .frame(Some(160), Some(160))
    .stagger(100, 200, crate::feel_modifiers::StaggerEase::Linear, 12.0)
    .build()
    .expect("tree builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let start = crate::wasm_time::Instant::now();
    renderer.set_animation_time_override(Some(start));
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(renderer.last_stagger_progress(), &[0.0, 0.0, 0.0]);
    assert!(
        renderer.has_active_animations(),
        "the first stagger frame must request follow-up frames or the children stay hidden"
    );
    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_millis(150),
    ));
    draw(&mut renderer, &mut states, &tree);
    assert!(renderer.has_active_animations());
    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_millis(600),
    ));
    draw(&mut renderer, &mut states, &tree);
    assert!(
        !renderer.has_active_animations(),
        "a settled stagger must stop requesting frames"
    );
}

#[test]
fn text_stagger_keeps_animating_while_last_character_fades_in() {
    let tree = View::Text("hello".to_owned())
        .frame(Some(200), Some(40))
        .text_stagger(50, 100, 6.0)
        .build()
        .expect("tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let start = crate::wasm_time::Instant::now();
    renderer.set_animation_time_override(Some(start));
    draw(&mut renderer, &mut states, &tree);
    assert!(renderer.has_active_animations());
    // 210ms: the last character started at 200ms and is only 10% faded in.
    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_millis(210),
    ));
    draw(&mut renderer, &mut states, &tree);
    assert_eq!(renderer.last_text_stagger_revealed(), 5);
    assert!(
        renderer.has_active_animations(),
        "a partially faded last character must keep the animation running"
    );
    renderer.set_animation_time_override(Some(
        start + std::time::Duration::from_millis(400),
    ));
    draw(&mut renderer, &mut states, &tree);
    assert!(!renderer.has_active_animations());
}
