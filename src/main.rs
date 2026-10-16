use ame_ui::{
    app::{self, App, Viewport, kurbo::Circle, peniko::{Color, Fill}},
    event::{AmeEvent, PointerButton},
};

struct DemoApp {
    selected: bool,
}

impl App for DemoApp {
    fn on_event(&mut self, event: &AmeEvent) {
        if matches!(event, AmeEvent::PointerDown { button: PointerButton::Primary, .. }) {
            self.selected = !self.selected;
        }
    }

    fn draw(&mut self, scene: &mut vello::Scene, viewport: Viewport) {
        let color = if self.selected {
            Color::from_rgb8(255, 142, 92)
        } else {
            Color::from_rgb8(110, 183, 255)
        };
        scene.fill(
            Fill::NonZero,
            ame_ui::app::kurbo::Affine::IDENTITY,
            color,
            None,
            &Circle::new((f64::from(viewport.width) / 2.0, f64::from(viewport.height) / 2.0), 72.0),
        );
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run(DemoApp { selected: false })
}

