use ame_ui::{
    app::{self, App, Viewport, kurbo::Circle, peniko::{Color, Fill}},
    event::{AmeEvent, PointerButton},
    layout::{AlignItems, FlexStyle, JustifyContent, LayoutSize, LayoutTree, length},
    view::ViewTree,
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

    fn view(&mut self) -> ame_ui::view::View {
        ame_ui::view! {
            VStack {
                Text("Hello, Ame!")
                Button("クリック")
            }
        }
    }

    fn draw(&mut self, scene: &mut vello::Scene, viewport: Viewport, _tree: &ViewTree) {
        let color = if self.selected {
            Color::from_rgb8(255, 142, 92)
        } else {
            Color::from_rgb8(110, 183, 255)
        };
        let mut layout = LayoutTree::new();
        let circle = layout
            .new_leaf(FlexStyle {
                size: LayoutSize {
                    width: length(144.0),
                    height: length(144.0),
                },
                ..Default::default()
            })
            .expect("circle layout node should be valid");
        let root = layout
            .new_with_children(
                FlexStyle {
                    size: LayoutSize {
                        width: length(viewport.width as f32),
                        height: length(viewport.height as f32),
                    },
                    align_items: AlignItems::CENTER,
                    justify_content: JustifyContent::CENTER,
                    ..Default::default()
                },
                &[circle],
            )
            .expect("root layout node should be valid");
        layout
            .compute(root, viewport.width as f32, viewport.height as f32)
            .expect("demo layout should compute");
        let circle_layout = layout.layout(circle).expect("circle should have a layout");

        scene.fill(
            Fill::NonZero,
            ame_ui::app::kurbo::Affine::IDENTITY,
            color,
            None,
            &Circle::new(
                (
                    f64::from(circle_layout.location.x + circle_layout.size.width / 2.0),
                    f64::from(circle_layout.location.y + circle_layout.size.height / 2.0),
                ),
                72.0,
            ),
        );
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run(DemoApp { selected: false })
}

