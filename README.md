# Ame UI

A small cross-platform window and rendering foundation written in Rust. The first
milestone opens a native window with `winit` and paints its contents through
`Vello` and `wgpu`.

## Run

```sh
cargo run
```

Implement `ame_ui::app::App` to receive `AmeEvent` values and add vector shapes to
each `vello::Scene`. Use `ame_ui::layout::LayoutTree` to calculate Flexbox node
positions and sizes. The example window centers a circle with Flexbox and changes
its color when the primary pointer button is pressed.

The `App::view` method can return a declarative tree using `ame_ui::view!`:

```rust
fn view(&mut self) -> ame_ui::view::View {
    ame_ui::view! {
    VStack {
        Text("Hello, Ame!")
        Button("クリック")
    }
    }
}
```

The runtime builds a typed tree from `view()` on each redraw, lays out `VStack`
children with Taffy, and draws `Text` and `Button` using cosmic-text and Vello.
Clicking a button sends `AmeEvent::ButtonClicked(ViewId)` to `on_event`. The
built-in widgets are an initial implementation; persistent state across changing
tree structure and richer styling are still future work.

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
