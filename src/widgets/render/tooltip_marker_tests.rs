//! REQ-560/audit pin: a `.tooltip()` marker's real `ViewKind::Tooltip` child
//! is the hover target, and a shown hover paints the shared tooltip bubble.

use super::*;
use crate::view::View;

fn tooltip_tree() -> crate::view::ViewTree {
    let tooltip = View::Tooltip {
        text: "Help text".to_owned(),
        shortcut: Some("Ctrl+H".to_owned()),
        delay_ms: Some(250),
        child: Box::new(View::Button(crate::view::ButtonView::new("Target"))),
    };
    View::accessible(
        tooltip.cursor(crate::dsl_runtime_parity::TOOLTIP_MARKER),
        crate::view::AccessibilityRole::Status,
        "tooltip text=Help text shortcut=Ctrl+H delay_ms=250",
    )
    .build()
    .expect("tooltip tree builds")
    .tree
}

fn tooltip_id(node: &crate::view::ViewNode) -> Option<crate::view::ViewId> {
    if matches!(node.kind, ViewKind::Tooltip { .. }) {
        return Some(node.id);
    }
    node.children.iter().find_map(tooltip_id)
}

#[test]
fn marker_hover_target_paints_the_shared_tooltip_bubble() {
    let tree = tooltip_tree();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let viewport = crate::app::Viewport {
        width: 480,
        height: 200,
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
        .expect("frame draws");
    let (marker_name, marker_x, marker_y, marker_w, marker_h, identity, delay) = {
        let marker = renderer
            .cursor_bounds
            .iter()
            .find(|bounds| bounds.tooltip.is_some())
            .expect("tooltip marker recorded bounds");
        let tooltip = marker.tooltip.as_ref().expect("marker tooltip payload");
        (
            marker.name.clone(),
            marker.x,
            marker.y,
            marker.width,
            marker.height,
            tooltip.identity.clone(),
            tooltip.delay_ms,
        )
    };
    assert_eq!(marker_name, crate::dsl_runtime_parity::TOOLTIP_MARKER);
    assert_eq!(delay, Some(250));

    // Hover on the marker's bounds must target the real Tooltip node,
    // whose identity the paint path compares against the machine.
    let x = f64::from(marker_x + marker_w * 0.5);
    let y = f64::from(marker_y + marker_h * 0.5);
    assert!(renderer.update_hover(x, y), "hover state changes");
    assert_eq!(
        renderer.machines.hover.hovering_target(),
        Some(&identity),
        "marker routes hover to the real tooltip node"
    );

    renderer.machines.hover = crate::hover_machine::HoverMachine::Shown { target: identity };
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("hovered frame draws");
    let rect = renderer
        .painted_tooltip_rect()
        .expect("bubble rect retained");
    assert_eq!(
        renderer.tooltip_shown_target(),
        tooltip_id(&tree.root),
        "marker identity resolves to the real tooltip node"
    );
    assert!(rect[0] >= 4.0 && rect[1] >= 4.0);
    assert!(rect[2] <= viewport.width as f32 - 4.0);
    assert!(rect[3] <= viewport.height as f32 - 4.0);
    assert!(
        !scene.encoding().draw_tags.is_empty(),
        "bubble emitted real paint ops"
    );
}
