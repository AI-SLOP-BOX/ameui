use std::{cell::Cell, rc::Rc};

use ame_ui::{
    app::{self, App},
    event::AmeEvent,
};

struct DemoApp {
    count: Rc<Cell<u32>>,
}

impl App for DemoApp {
    fn on_event(&mut self, _event: &AmeEvent) {}

    fn view(&mut self) -> ame_ui::view::View {
        let count = Rc::clone(&self.count);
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
    app::run(DemoApp {
        count: Rc::new(Cell::new(0)),
    })
}
