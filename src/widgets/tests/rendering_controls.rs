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

#[test]
fn switch_toggle_animates_between_states_and_settles() {
    let start = std::time::Instant::now();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    let off_tree = View::Switch(crate::view::SwitchView::new("Enabled", false))
        .build()
        .expect("off switch builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &off_tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("off switch draws");
    assert!(!renderer.has_active_animations());

    let on_tree = View::Switch(crate::view::SwitchView::new("Enabled", true))
        .build()
        .expect("on switch builds")
        .tree;
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(60)));
    renderer
        .draw(
            &mut Scene::new(),
            &on_tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("mid switch draws");
    assert!(renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(220)));
    renderer
        .draw(
            &mut Scene::new(),
            &on_tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("settled switch draws");
    assert!(!renderer.has_active_animations());
}

#[test]
fn checkbox_toggle_animates_and_settles() {
    let start = std::time::Instant::now();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    let unchecked = View::Checkbox(CheckboxView::new("Agree", false))
        .build()
        .expect("unchecked builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &unchecked,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("unchecked draws");

    let checked = View::Checkbox(CheckboxView::new("Agree", true))
        .build()
        .expect("checked builds")
        .tree;
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(50)));
    renderer
        .draw(
            &mut Scene::new(),
            &checked,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("mid checkbox draws");
    assert!(renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(200)));
    renderer
        .draw(
            &mut Scene::new(),
            &checked,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("settled checkbox draws");
    assert!(!renderer.has_active_animations());
}

#[test]
fn button_hover_animates_and_respects_reduced_motion() {
    let start = std::time::Instant::now();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    let tree = View::Button(crate::view::ButtonView::new("Save"))
        .build()
        .expect("button builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("idle button draws");
    assert!(!renderer.has_active_animations());

    let btn = renderer.button_bounds[0].clone();
    assert!(renderer.update_hover(f64::from(btn.x + 8.0), f64::from(btn.y + 8.0)));
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(40)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("hovered button draws");
    assert!(renderer.has_active_animations());

    renderer.set_reduced_motion(true);
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("reduced motion button draws");
    assert!(!renderer.has_active_animations());
}

#[test]
fn slider_hover_animates_thumb_cue_and_settles() {
    let start = std::time::Instant::now();
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer.set_animation_time_override(Some(start));

    let tree = View::Slider(crate::view::SliderView::new(0.5, 0.0, 1.0))
        .build()
        .expect("slider builds")
        .tree;
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("idle slider draws");
    assert!(!renderer.has_active_animations());

    let sb = renderer.slider_bounds[0].clone();
    renderer.update_hover(f64::from(sb.x + 20.0), f64::from(sb.y + sb.height * 0.5));
    renderer.invalidate_paint_cache();
    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(40)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("hovered slider draws");
    assert!(renderer.has_active_animations());

    renderer.set_animation_time_override(Some(start + std::time::Duration::from_millis(200)));
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 360,
                height: 120,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("settled slider draws");
    assert!(!renderer.has_active_animations());
}
