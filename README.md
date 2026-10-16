# Ame UI

A cross-platform UI framework foundation written in Rust. The sample is a small
Todo app rendered with `winit`, `Vello`, `wgpu`, Taffy, and cosmic-text.

The project direction and versioned cross-language tree contract are recorded
in [docs/architecture.md](docs/architecture.md). The current JSON Schema is
[`schemas/ame-view-tree-v2.schema.json`](schemas/ame-view-tree-v2.schema.json).

## Run

```sh
cargo run
```

Implement `ame_ui::app::App` to receive `AmeEvent` values and add vector shapes to
each `vello::Scene`. Use `ame_ui::layout::LayoutTree` to calculate Flexbox node
positions and sizes. The Todo sample supports adding and deleting items, direct
keyboard input, Japanese IME preedit/commit, cursor movement, and text selection.

The `App::view` method can return a declarative tree using `ame_ui::view!` and
attach native Rust actions without writing IDs:

```rust
fn view(&mut self) -> ame_ui::view::View {
    let draft = self.draft.clone();
    let draft_for_input = draft.clone();
    ame_ui::view! {
        VStack {
            TextField(draft.get(), "Task name")
                .on_change(move |value| draft_for_input.set(value))
        }
    }
}
```

The runtime builds a versioned, serializable `ViewTree` from `view()` on each
redraw, lays out `VStack` children with Taffy, and draws `Text`, `TextField`, and
`Button` using cosmic-text and Vello. Rust callbacks live in a separate
runtime-local action registry and are replaced when the next view is built. Clicking a button invokes
its callback and sends `AmeEvent::ButtonClicked(ViewId)` to `on_event`. Text
changes send `AmeEvent::TextFieldChanged(ViewId, String)`. These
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

This is a small working prototype, not yet a complete UI framework. Input
normalization and single-line text editing are early implementations. Text
selection by mouse and keyboard is available; clipboard shortcuts, caret
blinking, scrolling inside long fields, accessibility, and full platform input
validation remain future work. Layout sizing, scroll containers, and mobile
lifecycle handling are also still to come.
