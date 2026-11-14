use super::*;
use crate::{
    app::Viewport,
    theme::Theme,
    view::{CheckboxView, RadioButtonView, SelectOption, SelectView, View},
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

#[test]
fn radio_button_records_ring_and_selected_dot() {
    let scene = render_control(View::RadioButton(RadioButtonView::new(
        "quality",
        "high",
        "High quality",
        true,
        "quality.changed",
    )));
    assert_color_fills_and_geometry(&scene, "selected radio button");
}

#[test]
fn radio_button_group_ignores_modifier_toggle_and_replaces_selection() {
    let tree = View::VStack(vec![
        View::radio_button("quality", "high", "High", true, "quality.changed"),
        View::radio_button("quality", "low", "Low", false, "quality.changed"),
    ])
    .build()
    .expect("radio group builds");
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../schemas/ame-view-tree.schema.json"))
            .expect("view tree schema parses");
    jsonschema::validator_for(&schema)
        .expect("view tree schema compiles")
        .validate(&serde_json::to_value(&tree.tree).expect("radio tree serializes"))
        .expect("radio button matches the tree protocol schema");

    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree.tree,
            Viewport {
                width: 320,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("radio group draws");
    let option = renderer
        .selection_bounds
        .iter()
        .find(|bounds| bounds.key == "low")
        .expect("radio option registers a selection target");
    let option_id = option.id;
    let point = (
        f64::from(option.x + option.width / 2.0),
        f64::from(option.y + option.height / 2.0),
    );
    let (target, value) = renderer
        .selection_action_at(
            point.0,
            point.1,
            primary_modifiers(),
            crate::platform::DesktopPlatform::current(),
        )
        .expect("radio option activates");
    assert_eq!(target, option_id);
    assert!(matches!(
        value,
        crate::event::ActionValue::Selection {
            group,
            key,
            mode: crate::event::SelectionMode::Replace,
            anchor_key: None,
        } if group == "quality" && key == "low"
    ));
}
