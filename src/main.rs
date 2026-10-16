use ame_ui::{
    app::{self, App, State},
    event::AmeEvent,
};

struct DemoApp {
    count: State<u32>,
}

impl App for DemoApp {
    fn on_event(&mut self, _event: &AmeEvent) {}

    fn view(&mut self) -> ame_ui::view::View {
        let count = self.count.clone();
        ame_ui::view! {
            VStack {
                Text(format!("カウント: {}", self.count.get()))
                Button("増やす").on_press(move |_| {
                    count.set(count.get() + 1);
                })
            }
        }
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run_with(|context| DemoApp {
        count: context.state(0),
    })
}
