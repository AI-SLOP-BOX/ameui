use super::*;
use crate::{
    app::Viewport,
    theme::Theme,
    view::{CheckboxView, SelectOption, SelectView, View},
};
use vello::low_level::vello_encoding::DrawTag;

fn render_control(view: View) -> Scene {
    let tree = view.build().expect("control tree builds").tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("control scene records");
    scene
}

fn assert_color_fills_and_geometry(scene: &Scene, control: &str) {
    let encoding = scene.encoding();
    assert!(
        encoding.draw_tags.contains(&DrawTag::COLOR),
        "{control} should record its colored fill/stroke commands"
    );
    assert!(
        !encoding.path_data.is_empty() && !encoding.path_tags.is_empty(),
        "{control} should record vector geometry, not only text or layout metadata"
    );
}

#[test]
fn checkbox_records_vector_box_and_checkmark_paint() {
    let scene = render_control(View::Checkbox(CheckboxView::new("Enabled", true)));
    assert_color_fills_and_geometry(&scene, "checked checkbox");
}

#[test]
fn switch_records_vector_track_and_knob_paint() {
    let scene = render_control(View::Switch(crate::view::SwitchView::new("Enabled", true)));
    assert_color_fills_and_geometry(&scene, "checked switch");
}

#[test]
fn unchecked_switch_records_vector_track_and_knob_paint() {
    let scene = render_control(View::Switch(crate::view::SwitchView::new("Enabled", false)));
    assert_color_fills_and_geometry(&scene, "unchecked switch");
}

#[test]
fn select_records_vector_surface_and_disclosure_arrow_paint() {
    let scene = render_control(View::Select(SelectView::new(
        "first",
        [SelectOption::new("first", "First option")],
    )));
    assert_color_fills_and_geometry(&scene, "select control");
}
