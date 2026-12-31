use super::*;
use crate::design_tokens::{Color as TokenColor, PropertyValue, TokenSet, TransitionProperty};
use crate::transition::Ease;
use std::{cell::RefCell, rc::Rc};

fn card_tree() -> ViewTree {
    View::Card(vec![View::Text("Token card".to_owned())])
        .frame(Some(180), Some(80))
        .build()
        .expect("card tree builds")
        .tree
}

fn first_card_identity(node: &ViewNode) -> Option<crate::view::NodePath> {
    if matches!(node.kind, ViewKind::Card | ViewKind::CardStyled { .. }) {
        return Some(node.identity.clone());
    }
    node.children.iter().find_map(first_card_identity)
}

fn draw_card(
    renderer: &mut WidgetRenderer,
    tree: &ViewTree,
    states: &mut ViewStateStore,
    theme: &Theme,
) -> Scene {
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            tree,
            Viewport {
                width: 240,
                height: 140,
            },
            states,
            theme,
            1.0,
        )
        .expect("card draws");
    scene
}

#[test]
fn design_token_update_repaints_widget_output() {
    let tree = card_tree();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::light();
    let tokens = Rc::new(RefCell::new(TokenSet::new()));
    tokens
        .borrow_mut()
        .set_color("surface", TokenColor::new(1.0, 0.0, 0.0, 1.0))
        .set_number("panel_radius", 24.0);

    let mut renderer = WidgetRenderer::new();
    renderer.set_design_tokens(Some(Rc::clone(&tokens)));
    let first = draw_card(&mut renderer, &tree, &mut states, &theme);
    assert_eq!(
        renderer.last_painted_theme.expect("paint recorded").surface,
        TokenColor::new(1.0, 0.0, 0.0, 1.0).to_peniko(),
        "design token must reach the resolved paint theme"
    );
    assert_eq!(renderer.last_painted_theme.unwrap().panel_radius, 24.0);

    // Mutate the same shared token set in place: the next draw must resolve
    // the new values and invalidate the cached scene for affected widgets.
    tokens
        .borrow_mut()
        .set_color("surface", TokenColor::new(0.0, 0.0, 1.0, 1.0));
    let second = draw_card(&mut renderer, &tree, &mut states, &theme);
    assert_eq!(
        renderer.last_painted_theme.expect("paint recorded").surface,
        TokenColor::new(0.0, 0.0, 1.0, 1.0).to_peniko()
    );
    assert_ne!(
        first.encoding().draw_data,
        second.encoding().draw_data,
        "changing a design token must change recorded paint output"
    );

    // An app-supplied theme field not bound by a token keeps its value.
    let custom_theme = Theme::light().with_accent(crate::theme::Theme::dark().accent);
    let resolved = renderer.resolve_design_theme(&custom_theme);
    assert_eq!(
        resolved.accent, custom_theme.accent,
        "unbound theme override wins over tokens"
    );
}

#[test]
fn general_property_transition_drives_paint_and_invalidates_cache() {
    let tree = card_tree();
    let identity = first_card_identity(&tree.root).expect("card node present");
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let theme = Theme::light();
    let start = Instant::now();
    let red = TokenColor::new(1.0, 0.0, 0.0, 1.0);
    let blue = TokenColor::new(0.0, 0.0, 1.0, 1.0);

    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));
    // Seed the caches with a normal frame before starting the transition.
    let _ = draw_card(&mut renderer, &tree, &mut states, &theme);
    renderer.transition_property(
        &identity,
        TransitionProperty::FillColor,
        PropertyValue::Color(red),
        PropertyValue::Color(blue),
        200,
        Ease::Linear,
    );
    assert!(renderer.has_active_animations());

    let at_start = draw_card(&mut renderer, &tree, &mut states, &theme);
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(100)));
    assert_eq!(
        renderer.sample_property_transition(&identity, TransitionProperty::FillColor),
        Some(PropertyValue::Color(TokenColor::new(0.5, 0.0, 0.5, 1.0)))
    );
    let mid = draw_card(&mut renderer, &tree, &mut states, &theme);
    assert_ne!(
        at_start.encoding().draw_data,
        mid.encoding().draw_data,
        "mid-transition paint must interpolate to a new color"
    );
    assert!(renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(250)));
    let done = draw_card(&mut renderer, &tree, &mut states, &theme);
    assert_ne!(mid.encoding().draw_data, done.encoding().draw_data);
    assert!(!renderer.has_active_animations());
}

#[test]
fn interrupted_and_reversed_renderer_transitions_stay_continuous() {
    let identity = crate::view::NodePath::default();
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));
    let from = PropertyValue::Number(0.0);
    let to = PropertyValue::Number(100.0);

    renderer.transition_property(
        &identity,
        TransitionProperty::PositionX,
        from,
        to,
        200,
        Ease::Linear,
    );
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(100)));
    assert_eq!(
        renderer.sample_property_transition(&identity, TransitionProperty::PositionX),
        Some(PropertyValue::Number(50.0))
    );

    // Interrupt toward 0 (a reversal): the next sample starts from 50, not 100.
    renderer.transition_property(
        &identity,
        TransitionProperty::PositionX,
        from,
        from,
        100,
        Ease::Linear,
    );
    assert_eq!(
        renderer.sample_property_transition(&identity, TransitionProperty::PositionX),
        Some(PropertyValue::Number(50.0)),
        "retarget must not jump"
    );
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(150)));
    assert_eq!(
        renderer.sample_property_transition(&identity, TransitionProperty::PositionX),
        Some(PropertyValue::Number(25.0))
    );
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(200)));
    assert_eq!(
        renderer.sample_property_transition(&identity, TransitionProperty::PositionX),
        Some(PropertyValue::Number(0.0))
    );
    assert!(!renderer.has_active_animations());
}

#[test]
fn reduced_motion_snaps_property_transitions_and_clears_active_state() {
    let identity = crate::view::NodePath::default();
    let start = Instant::now();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    renderer.transition_property(
        &identity,
        TransitionProperty::PositionX,
        PropertyValue::Number(0.0),
        PropertyValue::Number(100.0),
        200,
        Ease::Linear,
    );
    assert!(renderer.has_active_animations());

    renderer.set_reduced_motion(true);
    assert!(
        !renderer.has_active_animations(),
        "turning on reduced motion must cancel in-flight transitions immediately"
    );

    renderer.transition_property(
        &identity,
        TransitionProperty::PositionX,
        PropertyValue::Number(0.0),
        PropertyValue::Number(100.0),
        200,
        Ease::Linear,
    );
    assert_eq!(
        renderer.sample_property_transition(&identity, TransitionProperty::PositionX),
        Some(PropertyValue::Number(100.0)),
        "reduced motion must jump straight to the destination"
    );
    assert!(!renderer.has_active_animations());
}
