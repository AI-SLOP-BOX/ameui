# Web (WASM) host integration

Ame UI ships a browser host in `src/wasm_runner.rs` that compiles `.ame`
sources with the shared compiler, records the widget scene through the shared
`WidgetRenderer`, and presents it with Vello over WebGPU. The browser glue is
built with `wasm-bindgen --target web`, so the host page imports plain ES module
bindings. See [`web-wasm.md`](web-wasm.md) for the full host API and DOM event
mapping.

## Starter project

`amec new NAME --web` scaffolds a minimal browser project:

```text
NAME/
  ame.toml
  README.md
  web/index.html
  web/main.ame
```

- `ame.toml` — language manifest.
- `web/main.ame` — the Ame program loaded by the host page.
- `web/index.html` — framework-free host page. It imports `./pkg/ame_ui.js`,
  the wasm-bindgen glue generated from the Ame UI crate, and wires pointer,
  wheel, keyboard, IME composition, clipboard, and drag/drop events.
- `README.md` — per-project build and serve instructions.

Use `--output DIR` to choose the destination directory. Unlike the Android and
iOS scaffolds, the web starter has no Rust crate of its own; it loads the wasm
package built from an Ame UI checkout. `amec new --web` does not require a
local Ame UI checkout to be present at runtime.

## Toolchain

Install the WebAssembly target and a `wasm-bindgen-cli` matching the
`wasm-bindgen` version pinned in `Cargo.lock`:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
```

Build the browser package from an Ame UI checkout:

```sh
cargo build --locked --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir web/pkg \
    target/wasm32-unknown-unknown/debug/ame_ui.wasm
```

`web/pkg/` is generated output and is not committed. When `amec new --web`
generates a project inside another checkout, rebuild `web/pkg` after pulling
Ame UI changes.

## Local development and serving

Serve the generated `web/` directory over HTTP (the ES module imports and wasm
fetch require `http://` or `https://`, not `file://`):

```sh
python3 -m http.server -d web 8080
```

Open <http://127.0.0.1:8080/> in a WebGPU-capable browser and press **Compile**.
Any static file server works; the page only needs `index.html`, `main.ame`, and
the generated `pkg/` directory.

## Browser requirements and smoke check

- Rendering requires WebGPU (`navigator.gpu`). Browsers without WebGPU report
  an error from `init_webgpu` instead of falling back to Canvas 2D; there is no
  WebGL render path in the current host.
- WebGPU generally requires a secure context: use `https://` in deployment or
  `localhost`/`127.0.0.1` for local development.
- `python3 tools/webgpu_smoke.py` drives Chromium (or Firefox with `--gecko`)
  headlessly through WebGPU acquisition, compilation, pointer, keyboard, text
  input, IME commit, pointer cancel, blur, resize, and the rAF redraw loop. It
  runs in CI as the `web-browser-smoke` job and requires `wasm-bindgen` matching
  `Cargo.lock`, Playwright, and Chromium.
- `cargo test --lib` covers the DOM event mapping and the static pins for the
  repository host page; `cargo test --test cli_e2e amec_new_web` checks the
  generated starter template.

## Current limits

- File drag/drop carries browser file names only; the browser does not expose
  local paths. A host that needs file bytes must read them in the page and send
  the content itself.
- File dialogs use the wasm platform dialog fallback (`web_sys` `<input
  type="file">` / download prompts) or a custom host handler registered with
  `set_platform_dialog_handler`; they cannot return arbitrary host filesystem
  paths the way desktop dialogs do.
- The page is a single canvas host; multi-window apps, native menus, and native
  tray integration remain desktop-only.
- Non-ASCII text rendering follows the same shared font pipeline as the native
  hosts; verify CJK glyphs in your target browser before shipping.

## Deployment notes

- Publish the generated `pkg/` directory alongside `index.html` and the
  compiled `.ame` source; set appropriate cache headers for the wasm binary.
- Serve over HTTPS so `navigator.gpu` is available.
- For packaged distributions, point the generated `README.md` and build scripts
  at a published `ame-ui` release rather than a local checkout.
