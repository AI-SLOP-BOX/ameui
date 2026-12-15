use ame_ui::app::{
    App, CanvasBounds, CanvasContext, CanvasPointerEvent, CanvasPointerPhase, CanvasScrollEvent,
    Viewport,
};
use ame_ui::view::{View, ViewTree};

struct ResidentProbeDemo {
    scrubbed_x: f32,
    scroll_y: f32,
}

impl App for ResidentProbeDemo {
    fn view(&mut self) -> View {
        View::VStack(vec![
            View::Text(format!(
                "scrub_x={:.0},scroll_y={:.0}",
                self.scrubbed_x, self.scroll_y
            )),
            View::canvas("probe.timeline").frame(None, Some(120)),
        ])
        .padding(12)
    }

    fn draw_canvas(
        &mut self,
        canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: CanvasBounds,
        _context: &mut CanvasContext<'_>,
        _viewport: Viewport,
        _tree: &ViewTree,
    ) {
        if canvas_id == "probe.timeline" {
            let x = self.scrubbed_x.clamp(4.0, (bounds.width - 24.0).max(4.0));
            let rect = vello::kurbo::Rect::new(
                f64::from(bounds.x + x),
                f64::from(bounds.y + 12.0),
                f64::from(bounds.x + x + 20.0),
                f64::from(bounds.y + 100.0),
            );
            scene.fill(
                vello::peniko::Fill::NonZero,
                vello::kurbo::Affine::IDENTITY,
                vello::peniko::Color::from_rgba8(240, 90, 40, 255),
                None,
                &rect,
            );
        }
    }

    fn on_canvas_pointer_event(&mut self, canvas_id: &str, event: CanvasPointerEvent) -> bool {
        if canvas_id == "probe.timeline" {
            match event.phase {
                CanvasPointerPhase::Down | CanvasPointerPhase::Moved => {
                    self.scrubbed_x = event.x as f32;
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn on_canvas_scroll(&mut self, canvas_id: &str, event: CanvasScrollEvent) -> bool {
        if canvas_id == "probe.timeline" {
            self.scroll_y += (event.delta_y + event.delta_x) as f32;
            return true;
        }
        false
    }
}

fn main() -> Result<(), String> {
    let app = ResidentProbeDemo {
        scrubbed_x: 16.0,
        scroll_y: 0.0,
    };
    if ame_ui::testing::headless_probe_requested() {
        return ame_ui::testing::serve_headless_probe_stdio(app);
    }
    ame_ui::app::run(app).map_err(|err| err.to_string())
}
