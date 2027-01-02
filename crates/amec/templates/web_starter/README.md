# AmeWebStarter web starter

This starter runs `web/main.ame` in the browser through the AmeUI wasm
`WebHost`. The host page wires pointer, wheel, keyboard, IME composition,
clipboard, and drag/drop events and repaints on `requestAnimationFrame`.

## Files

- `ame.toml` — language manifest.
- `web/main.ame` — the Ame program loaded by the host page.
- `web/index.html` — framework-free host page. It imports `./pkg/ame_ui.js`,
  the wasm-bindgen glue generated from the AmeUI crate.

## Build and run

The wasm exports (`WebHost`, `js_resize_canvas`) live in the AmeUI crate, so
build the package from an AmeUI checkout that has the `wasm32-unknown-unknown`
Rust target and `wasm-bindgen-cli` installed:

```sh
cargo build --locked --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir web/pkg \
    target/wasm32-unknown-unknown/debug/ame_ui.wasm
python3 -m http.server -d web 8080
```

Open <http://127.0.0.1:8080/> in a WebGPU-capable browser and press
**Compile**. `amec new NAME --web` generates this project pointing at the Ame
UI checkout it was built from; rebuild `web/pkg` from that checkout after
pulling changes, or switch to a published `ame-ui` package.

See `docs/web-wasm.md` in the AmeUI checkout for the full browser host notes,
supported DOM events, and the Playwright smoke test.
