//! A migration example: keep a Rust-owned toolbar and move only one panel to
//! `.ame`. The Ame runtime remains embedded in the Rust app process.

use ame_ui::{
    app::{self, App, WindowConfig},
    event::AmeEvent,
    lang::{AmeRuntime, Value, compile},
    view::View,
};

struct HybridApp {
    counter: AmeRuntime,
}

impl App for HybridApp {
    fn window_config(&self) -> WindowConfig {
        // During gradual migration, the Rust host owns the native window.
        self.counter.window.clone()
    }

    fn view(&mut self) -> View {
        View::VStack(vec![
            View::Text("Rust-owned toolbar and app shell".to_owned()),
            self.counter
                .embedded_view()
                .expect("the checked Ame view remains valid"),
        ])
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked { action_id, .. } = event
            && action_id == "increment"
        {
            let Some(Value::Int(count)) = self.counter.state("count").cloned() else {
                return;
            };
            if let Err(error) = self
                .counter
                .set_binding("count", Value::Int(count.saturating_add(1)))
            {
                eprintln!("Ame binding update failed: {error}");
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let counter = compile(
        "host_bound_counter.ame",
        include_str!("host_bound_counter.ame"),
    )?;
    app::run(HybridApp { counter })?;
    Ok(())
}
