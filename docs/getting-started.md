# Getting Started with AmeUI

A short, practical entry point for developers picking up AmeUI for the first
time. For the full language reference, see [docs/ame-language.md](ame-language.md);
for the 1.0 product boundary, see [docs/mvp-1.0.md](mvp-1.0.md).

## 1. Prerequisites

- Rust **1.90+** (`edition = "2024"`, see `Cargo.toml`).
- On Linux, `winit` builds with X11 and Wayland backends (`x11`, `wayland`,
  `wayland-dlopen`, `wayland-csd-adwaita`).

## 2. First commands (`.ame` compiler & headless checks)

Check an example `.ame` source and dump its lowered `ViewTree`:

```sh
cargo run --bin amec -- check examples/host_bound_counter.ame
cargo run --bin amec -- tree examples/host_bound_counter.ame
```

Run headless layout measurement (checks overflow/clip assertions and can emit
JSON reports):

```sh
cargo run --bin amec -- measure examples/slider_style.ame --assert-a11y-complete
cargo run --bin amec -- measure examples/table_column_widths.ame --sweep-scroll --assert-no-jitter
```

Other starter `.ame` examples you can inspect with `amec check`:

- `examples/ame_capabilities.ame`
- `examples/ame_keyed_catalog.ame`
- `examples/workspace_catalog.ame`
- `examples/localized_settings.ame`
- `examples/file_drop_zone.ame`
- `examples/overlay_dialog.ame`
- `examples/ame_expressions.ame`
- `examples/raster_studio.ame`

> **Note:** The `.ame` counter sample itself is headless and does not open a
> native window. To see a Rust host shell embedding a `.ame` view in a window,
> run:
>
> ```sh
> cargo run --example rust_ame_hybrid
> ```

## 3. Editor setup (LSP + syntax highlighting)

AmeUI ships a stdio LSP server built into `amec`:

```sh
cargo build --release --bin amec
# binary: target/release/amec
```

Run it as `amec lsp --stdio`. Ready-to-copy snippets for Zed, VS Code/Cursor,
Neovim (`nvim-lspconfig`), Helix, and Emacs (`eglot`) live in
[editors/README.md](../editors/README.md), with TextMate syntax highlighting at
`editors/syntaxes/ame.tmLanguage.json`.

## 4. Embedding paths

- **Rust API**: compile `.ame` sources with `ame_ui::lang::compile` and embed
  `runtime.embedded_view().expect("valid Ame view")` inside an existing `View`
  tree, forwarding `AmeEvent::ActionInvoked.action_id` to
  `runtime.invoke_action(...)`.
- **C / C++ ABI**: see `include/ame_ui.h` and `sh tests/embedding/run_cpp_smoke.sh`.
- **Other hosts**: JSON Lines adapters live in `go/`, `java/`, `javascript/`,
  `kotlin/`, `python/`, `ruby/`, `swift/`, and `zig/`. They exchange versioned
  trees against `schemas/ame-view-tree.schema.json`. The C ABI and host
  protocol are early integration contracts, not stable compatibility promises.

## 5. Cargo features

`Cargo.toml` defines three flat presets over the core runtime:

| Preset | Features |
|---|---|
| `minimal` | `aot-runtime` |
| `desktop` | `aot-runtime`, `compiler`, `svg`, `clipboard`, `tray`, `ffi` |
| `studio` (default) | `aot-runtime`, `compiler`, `watch`, `svg`, `clipboard`, `tray`, `ffi`, `motion-fx` |

See `src/infra/feature_presets.rs` for the preset-to-dependency model. `compiler`,
`watch`, `svg`, `clipboard`, `tray`, and `motion-fx` wire optional dependencies or
crate features (`tray` also gates the tray/menu module paths, and `watch` gates the
file-watcher path in `src/lang.rs`). `aot-runtime` gates the AOT module
(`src/lang/aot`) and its re-exports, and `ffi` gates the C ABI module
(`src/lang/ffi`). `muda` is an optional macOS/Windows dependency; on Linux `tray`
resolves to `tray-icon`'s ksni backend. Binary/wasm size measurement is still in
progress.

## 6. Verification & gates

- Full example, wasm, adapter-version, and integration-test gate:
  `bash scripts/check_examples.sh`
- Full acceptance checklist: `ACCEPTANCE.md` and `bash scripts/acceptance.sh`
- Known current issues and workarounds: [docs/troubleshooting.md](troubleshooting.md)
