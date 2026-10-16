use ame_ui::{
    app::{self, App},
    event::AmeEvent,
};

struct DemoApp {
    selected: bool,
}

impl App for DemoApp {
    fn on_event(&mut self, event: &AmeEvent) {
        if matches!(event, AmeEvent::ButtonClicked(_)) {
            self.selected = !self.selected;
        }
    }

    fn view(&mut self) -> ame_ui::view::View {
        ame_ui::view! {
            VStack {
                Text("Hello, Ame!")
                Button(if self.selected { "Clicked!" } else { "クリック" })
            }
        }
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run(DemoApp { selected: false })
}
