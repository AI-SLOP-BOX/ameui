use ame_ui::view;

fn main() {
    let _view = view! {
        VStack {
            DropTarget(action: "accept_item") {
                DragSource("layer-42", action: "begin_drag") {
                    Text("Layer 42")
                }
            }
        }
    };
}
