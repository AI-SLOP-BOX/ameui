#[path = "after_effects_studio.rs"]
mod after_effects_studio;
use ame_ui::app::{App, CanvasContext, StateContext, Viewport};
use ame_ui::event::AmeEvent;
use ame_ui::view::ViewId;
use ame_ui::widgets::WidgetRenderer;
use vello::{Scene, util::RenderContext};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = after_effects_studio::AfterEffectsStudio::new()?;
    app.on_event(&AmeEvent::ActionInvoked {
        target: ViewId(0),
        action_id: "open_project".to_owned(),
        value: None,
    });
    app.on_event(&AmeEvent::Resized { width: 1587, height: 1000 });
    let tree = app.shared_view_tree().unwrap();
    let theme = app.theme();
    let state_context = StateContext::default();
    let mut states = state_context.view_state_store();

    let mut context = RenderContext::new();
    let device_id = pollster::block_on(context.device(None)).unwrap();
    let handle = &context.devices[device_id];
    let mut engine = ame_ui::core::engine::Engine::new(&handle.device)?;

    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    let mut canvas_context = CanvasContext::new(&handle.device, &handle.queue, &mut engine);

    renderer.draw_with_canvas(
        &mut scene,
        &tree,
        Viewport { width: 1587, height: 1000 },
        &mut states,
        &theme,
        1.0,
        |canvas_id, scene, bounds| {
            println!("CANVAS DRAW INVOKED: id = {}, bounds = {:?}", canvas_id, bounds);
            app.draw_canvas(
                canvas_id,
                scene,
                bounds,
                &mut canvas_context,
                Viewport { width: 1587, height: 1000 },
                &tree,
            );
        },
    )?;
    Ok(())
}
