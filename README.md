# Ame UI

A small cross-platform window and rendering foundation written in Rust. The first
milestone opens a native window with `winit` and paints its contents through
`Vello` and `wgpu`.

## Run

```sh
cargo run
```

## Source layout

- `src/core/window.rs` owns the winit event loop, window, and render surface.
- `src/core/engine.rs` owns the Vello scene and renders it into the surface.
- `src/event.rs` translates supported winit window and input events into `AmeEvent`.
- `src/lib.rs` exposes the core modules; `src/main.rs` starts the application.

This is a rendering foundation, not yet a complete UI framework. Input
normalization, layout, text, widgets, and mobile lifecycle handling remain
future work.
