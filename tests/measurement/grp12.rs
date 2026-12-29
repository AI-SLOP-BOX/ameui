use super::*;

struct ConcentricCardApp;

impl App for ConcentricCardApp {
    fn view(&mut self) -> View {
        // Parent declares an explicit radius 16 with 8px padding. The child
        // leaves its radius unset so REQ-440's concentric override applies;
        // REQ-657 separately pins that an explicit child radius is preserved.
        View::CardStyled {
            children: vec![View::CardStyled {
                children: vec![View::Text("inner".to_owned())],
                padding: None,
                spacing: None,
                hover_color: None,
                hover_border_color: None,
                hover_duration_ms: None,
                hover_easing: None,
                hover_elevation: None,
                hover_strength: None,
                hover_scale: None,
                background_color: None,
                border_color: None,
                radius: None,
                corner_radii: None,
                border: None,
                border_width: None,
                corner_smoothing: None,
                shadows: None,
            }],
            padding: Some(8),
            spacing: None,
            hover_color: None,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: None,
            hover_strength: None,
            hover_scale: None,
            background_color: None,
            border_color: None,
            radius: Some(16.0),
            corner_radii: None,
            border: None,
            border_width: None,
            corner_smoothing: None,
            shadows: None,
        }
    }
}

/// PIN (REQ-440): a child card nested inside a `radius:16 / padding:8` card is
/// actually painted with radius 8, i.e. `parent radius - parent padding`. This
/// goes through a real `UiTestHarness` paint and reads the radius recorded for
/// the painted card, so it fails if the concentric helper is never consulted
/// (child would keep 24) or is neutered to return the parent's radius (16).
#[test]
fn child_card_uses_concentric_radius() {
    let harness = UiTestHarness::new(
        ConcentricCardApp,
        Viewport {
            width: 240,
            height: 160,
        },
    )
    .expect("harness builds");

    let root = &harness.tree().root;
    assert!(
        matches!(root.kind, ViewKind::CardStyled { .. }),
        "root must be the parent card"
    );
    assert_eq!(
        root.children.len(),
        1,
        "parent card must have exactly one child"
    );
    let parent_id = root.id;
    let inner_id = root.children[0].id;
    assert!(
        matches!(root.children[0].kind, ViewKind::CardStyled { .. }),
        "child must be a card"
    );

    // The parent is unconstrained by any ancestor, so it keeps its explicit 16.
    assert_eq!(harness.painted_card_radius(parent_id), Some(16.0));

    // The discriminating assertion: 16 - 8 = 8, not the parent's 16.
    assert_eq!(
        harness.painted_card_radius(inner_id),
        Some(8.0),
        "nested child must be painted with the concentric radius"
    );
}
