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
        let rows = vec![(17_u32, "みかん"), (23_u32, "りんご")];
        ame_ui::view! {
            VStack {
                Text(format!("カウント: {}", self.count.get()))
                If(self.count.get() > 0) {
                    Text("条件が成立しています")
                } else {
                    Text("ボタンを押してください")
                }
                Button("増やす").on_press(move |_| {
                    count.set(count.get() + 1);
                })
                ForEach(rows, |row| row.0, |row| ame_ui::view! { Text(row.1) })
            }
        }
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run_with(|context| DemoApp {
        count: context.state(0),
    })
}
