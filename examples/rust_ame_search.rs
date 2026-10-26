//! A Rust host that owns search behavior while `.ame` owns its controls/layout.

use ame_ui::{
    app::{self, App, WindowConfig},
    event::{ActionValue, AmeEvent},
    lang::{AmeRuntime, Value, compile},
    view::ViewTree,
};

struct SearchHost {
    ui: AmeRuntime,
    query: String,
    include_archived: bool,
}

impl App for SearchHost {
    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        Some(
            self.ui
                .view_tree()
                .expect("checked Ame source remains valid"),
        )
    }

    fn on_event(&mut self, event: &AmeEvent) {
        let AmeEvent::ActionInvoked {
            action_id, value, ..
        } = event
        else {
            return;
        };
        match (action_id.as_str(), value) {
            ("query_changed", Some(ActionValue::Text(query))) => {
                self.query.clone_from(query);
                self.ui
                    .set_binding("query", Value::String(query.clone()))
                    .expect("query binding is a String");
                println!("Host search query: {}", self.query);
            }
            ("archived_changed", Some(ActionValue::Checked(checked))) => {
                self.include_archived = *checked;
                self.ui
                    .set_binding("include_archived", Value::Bool(*checked))
                    .expect("archive binding is a Bool");
                println!("Include archived: {}", self.include_archived);
            }
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ui = compile(
        "host_bound_controls.ame",
        include_str!("host_bound_controls.ame"),
    )?;
    app::run(SearchHost {
        ui,
        query: String::new(),
        include_archived: false,
    })?;
    Ok(())
}
