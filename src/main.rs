use ame_ui::{
    app::{self, App, State},
    event::AmeEvent,
};

struct TodoApp {
    draft: State<String>,
    todos: State<Vec<(u32, String)>>,
    next_id: State<u32>,
}

impl App for TodoApp {
    fn on_event(&mut self, _event: &AmeEvent) {}

    fn view(&mut self) -> ame_ui::view::View {
        let draft = self.draft.clone();
        let draft_for_field = draft.clone();
        let draft_for_add = draft.clone();
        let todos = self.todos.clone();
        let todos_for_add = todos.clone();
        let next_id = self.next_id.clone();
        let rows = self.todos.get();
        ame_ui::view! {
            VStack {
                Text("Ame Todo")
                TextField(self.draft.get(), "やることを入力").on_change(move |value| {
                    draft_for_field.set(value);
                })
                Button("追加").on_press(move |_| {
                    let title = draft_for_add.get();
                    let title = title.trim();
                    if title.is_empty() {
                        return;
                    }
                    let id = next_id.get();
                    todos_for_add.update(|items| items.push((id, title.to_owned())));
                    next_id.set(id + 1);
                    draft_for_add.set(String::new());
                })
                ForEach(rows, |todo| todo.0, |todo| {
                    let id = todo.0;
                    let title = todo.1;
                    let todos = todos.clone();
                    ame_ui::view! {
                        VStack {
                            Text(title)
                            Button("削除").on_press(move |_| {
                                todos.update(|items| items.retain(|(todo_id, _)| *todo_id != id));
                            })
                        }
                    }
                })
            }
        }
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run_with(|context| TodoApp {
        draft: context.state(String::new()),
        todos: context.state(Vec::new()),
        next_id: context.state(1),
    })
}
