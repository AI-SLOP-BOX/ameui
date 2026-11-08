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

/// A canvas dispatch that records how often each slot's host callback runs
/// and honors a controllable dirty flag.
struct CountingCanvasDispatch {
    draws: usize,
    dirty: bool,
    last_bounds: Option<crate::app::CanvasBounds>,
}

impl CountingCanvasDispatch {
    fn new(dirty: bool) -> Self {
        Self {
            draws: 0,
            dirty,
            last_bounds: None,
        }
    }
}

impl crate::app::CanvasSlotDispatch for CountingCanvasDispatch {
    fn draw(
        &mut self,
        _canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: crate::app::CanvasBounds,
    ) {
        self.draws += 1;
        self.last_bounds = Some(bounds);
        scene.fill(
            vello::kurbo::Fill::NonZero,
            vello::kurbo::Affine::IDENTITY,
            vello::peniko::Color::from_rgba8(200, 30, 30, 255),
            None,
            &vello::kurbo::Rect::new(0.0, 0.0, 40.0, 40.0),
        );
    }

    fn scene_dirty(&self, _canvas_id: &str) -> bool {
        self.dirty
    }
}

fn paint_canvas(
    renderer: &mut WidgetRenderer,
    dispatch: &mut CountingCanvasDispatch,
    viewport: Viewport,
) -> Scene {
    let tree = View::Canvas("scene".to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut scene = Scene::new();
    renderer
        .draw_with_assets_and_canvas(
            &mut scene,
            &tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
            false,
            &AssetStore::default(),
            &context,
            dispatch,
        )
        .expect("canvas scene records");
    scene
}

#[test]
fn clean_canvas_slots_replay_the_cached_scene_without_host_callbacks() {
    let viewport = Viewport {
        width: 300,
        height: 200,
    };
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvasDispatch::new(true);

    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(dispatch.draws, 1, "a dirty canvas records its host content");

    dispatch.dirty = false;
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(
        dispatch.draws, 1,
        "a clean canvas must not invoke the host callback again"
    );
    assert_eq!(
        renderer.canvas_scene_reuse_count(),
        1,
        "the reused slot must be reported for the frame metrics"
    );

    // A dirty flag flips the slot back to full recording.
    dispatch.dirty = true;
    paint_canvas(&mut renderer, &mut dispatch, viewport);
    assert_eq!(dispatch.draws, 2, "a dirty canvas records again");
}

#[test]
fn canvas_geometry_changes_force_a_re_record_even_when_clean() {
    let mut renderer = WidgetRenderer::new();
    let mut dispatch = CountingCanvasDispatch::new(true);

    let small = Viewport {
        width: 300,
        height: 200,
    };
    let large = Viewport {
        width: 500,
        height: 240,
    };
    paint_canvas(&mut renderer, &mut dispatch, small);
    dispatch.dirty = false;
    let bounds_after_first = dispatch.last_bounds;
    paint_canvas(&mut renderer, &mut dispatch, large);
    assert_eq!(
        dispatch.draws, 2,
        "moving or resizing the slot must re-record even when the host reports clean"
    );
    assert_ne!(
        dispatch.last_bounds, bounds_after_first,
        "the re-record must see the new slot geometry"
    );
}
