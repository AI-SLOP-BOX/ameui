use ame_ui::view;

fn main() {
    let _view = view! {
        VStack {
            Grid(columns: 3, spacing: 12) {
                GridSpan(column: 1, row: 1, columns: 2, rows: 1) {
                    Card { Text("Wide workspace") }
                }
                Text("Inspector")
                GridSpan(column: 3, row: 2, columns: 1, rows: 2) {
                    Text("Tall tools")
                }
            }
            Wrap(item_spacing: 8, line_spacing: 10) {
                Text("Motion")
                Text("Compositing")
                Text("Export")
            }
        }
    };
}
