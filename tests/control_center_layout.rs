//! Public-API integration checks for the reusable Control Center consumer.

#![allow(dead_code)]

#[path = "../examples/control_center.rs"]
mod control_center;

use ame_ui::{
    app::{App, StateContext, Viewport},
    widgets::WidgetRenderer,
};

#[test]
fn compact_control_center_can_scroll_through_its_full_content() {
    let state = StateContext::default();
    let mut app = control_center::create_app(&state);
    let tree = app.view().build().expect("example tree builds").tree;
    let mut view_states = state.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut vello::Scene::new(),
            &tree,
            Viewport {
                width: 560,
                height: 420,
            },
            &mut view_states,
            &app.theme(),
            1.0,
        )
        .expect("compact example frame draws");

    assert!(renderer.scroll_at(280.0, 200.0, -1200.0));
}
