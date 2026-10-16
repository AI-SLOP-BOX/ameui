# Ame UI

A small cross-platform window and rendering foundation written in Rust. The first
milestone opens a native window with `winit` and paints its contents through
`Vello` and `wgpu`.

The project direction and versioned cross-language tree contract are recorded
in [docs/architecture.md](docs/architecture.md). The current JSON Schema is
[`schemas/ame-view-tree-v1.schema.json`](schemas/ame-view-tree-v1.schema.json).

## Run

```sh
cargo run
```

Implement `ame_ui::app::App` to receive `AmeEvent` values and add vector shapes to
each `vello::Scene`. Use `ame_ui::layout::LayoutTree` to calculate Flexbox node
positions and sizes. The example window centers a circle with Flexbox and changes
its color when the primary pointer button is pressed.

The `App::view` method can return a declarative tree using `ame_ui::view!` and
attach native Rust actions without writing IDs:

```rust
fn view(&mut self) -> ame_ui::view::View {
    let count = self.count.clone();
    ame_ui::view! {
        VStack {
            Text(format!("Count: {}", self.count.get()))
            If(self.count.get() > 0) {
                Text("Count is positive")
            } else {
                Text("Press Add")
            }
            Button("Add").on_press(move |_| count.set(count.get() + 1))
        }
    }
}
```

The runtime builds a versioned, serializable `ViewTree` from `view()` on each
redraw, lays out `VStack` children with Taffy, and draws `Text` and `Button` using
cosmic-text and Vello. Rust callbacks live in a separate runtime-local action
registry and are replaced when the next view is built. Clicking a button invokes
its callback and sends `AmeEvent::ButtonClicked(ViewId)` to `on_event`. These
preorder IDs identify nodes only within the current tree; they are not state
identity keys. `NodePath` is the persistent identity: static `VStack` children
use structural slot segments, while dynamic collections use typed stable keys.
Use `ForEach(items, |item| item.id, |item| ...)` inside `view!`; duplicate keys
within one collection are rejected when the tree is built. `If(condition) { ... }
else { ... }` scopes descendants under a `Then` or `Else` path segment. The
`ViewStateStore` retains typed state by `NodePath`, and the runtime prunes paths
that leave the active tree. Apps can access it from `view_with_state` and
`draw_with_state`. A future `.ui` frontend can produce the same versioned tree
and bind its actions in the host language.

Create state through the context passed to `run_with`. `State::set` and
`State::update` send a coalesced event-loop notification when the value changes;
the next redraw calls `view_with_state()` again. Button hover is also held as
node-scoped state, so it follows the same invalidation path. This state API is
runtime-scoped and currently requires `Clone + PartialEq + Send` values.

## Source layout

- `src/core/window.rs` owns the winit event loop, window, and render surface.
- `src/core/engine.rs` owns the Vello scene and renders it into the surface.
- `src/event.rs` translates supported winit window and input events into `AmeEvent`.
- `src/app.rs` defines the public `App` trait and `run` entry point.
- `src/layout.rs` wraps Taffy's Flexbox tree and computed node geometry.
- `src/view.rs` defines the initial declarative view nodes and `view!` macro.
- `src/lib.rs` exposes the core modules; `src/main.rs` starts the application.

This is a rendering foundation, not yet a complete UI framework. Input
normalization, layout, text, widgets, and mobile lifecycle handling remain
future work.
