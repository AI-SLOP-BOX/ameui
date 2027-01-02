# Web (WASM) host

Ame UI ships a browser host in `src/wasm_runner.rs` that compiles `.ame`
sources with the shared compiler, records the widget scene through the shared
`WidgetRenderer`, and presents it with Vello over WebGPU. The browser glue is
built with `wasm-bindgen --target web`, so the host page imports plain ES
module bindings.

## Build the browser package

The wasm exports live in the `ame-ui` crate (`WebHost`, `js_canvas_size`,
`js_resize_canvas`, `compile_program`). Install the WebAssembly target and a
`wasm-bindgen-cli` matching the `wasm-bindgen` version pinned in `Cargo.lock`
(0.2.130 today), then build from an AmeUI checkout:

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
cargo build --locked --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir web/pkg \
    target/wasm32-unknown-unknown/debug/ame_ui.wasm
python3 -m http.server -d web 8080
```

The repository's own host page is `web/index.html`; serve `web/` and open
<http://127.0.0.1:8080/>. `web/pkg/` is generated output and is not committed.
When `amec new --web` generates a project inside another checkout, rebuild
`web/pkg` after pulling Ame UI changes. The ES module imports and wasm fetch
require `http://` or `https://`, not `file://`; any static file server works.

## Start a project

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

`--output DIR` chooses the destination directory. Unlike the Android and iOS
scaffolds, the web starter has no Rust crate of its own; it loads the wasm
package built from an Ame UI checkout. `amec new --web` does not require a
local Ame UI checkout to be present at runtime.

## Browser events and host API

`WebHost` owns the compiled runtime, the retained `WidgetRenderer`, and the
DOM interaction state. Pointer, wheel, keyboard, IME, clipboard, and drag/drop
events route through the same hit-testing, focus, and action pipeline the
native window uses:

| DOM event | `WebHost` method | Notes |
| --- | --- | --- |
| `pointerdown` / `pointerup` / `pointermove` | `pointer(...)`, `pointer_move(x, y)` | Focus, buttons, and slider drags; `preventDefault()` when consumed |
| `pointercancel` | `pointer_cancel()` | Cancels active press/drag and releases at the last pointer |
| `wheel` | `wheel(dx, dy)` | Registered with `{ passive: false }` so a consumed scroll can block page scroll |
| `keydown` / `keyup` | `key_composed(...)` | Physical `code` shortcuts, Tab focus traversal, Enter/Space activation, text input |
| `beforeinput` | `text_input(text)` | Non-IME text insertion into the focused field |
| `compositionstart` / `compositionupdate` | `ime_preedit(text, start?, end?)` | Pre-edit text and optional cursor range |
| `compositionend` | `ime_commit(text)` | Commits pre-edit or inserts the composition text |
| `copy` / `cut` / `paste` | `clipboard_copy()`, `clipboard_cut()`, `clipboard_paste(text)` | Uses the DOM `clipboardData`, honoring the focused-field rules |
| `dragenter` / `dragover` / `dragleave` / `drop` | `file_drag_enter(path, x, y)`, `file_drag_exit()`, `file_drop(path, x, y)` | The browser exposes file names, not local paths |
| `blur` / `focus` | `blur()`, `focus()` | Cancels IME composition and pointer captures on blur, then emits `Focused(false/true)` |
| `resize` | `resize(canvas, logicalW, logicalH, dpr)` | Keeps CSS logical size separate from the physical backing buffer |

The host page keeps a dirty flag and schedules repaints with
`requestAnimationFrame` after any input event, so a burst of pointer moves,
composition updates, or resizes produces one frame per animation tick.

## Browser requirements

- Rendering requires WebGPU (`navigator.gpu`). Browsers without WebGPU report
  an error from `init_webgpu` instead of falling back to Canvas 2D; there is no
  WebGL render path in the current host.
- WebGPU generally requires a secure context: use `https://` in deployment or
  `localhost`/`127.0.0.1` for local development.

## Verification

- `cargo test --lib` runs `src/dom_event_map.rs` unit tests for IME, pointer
  cancel, focus, wheel, and drag/drop mapping plus `src/testing/web_host_test.rs`
  static pins for the host-page wiring.
- `python3 scripts/e2e/webgpu_smoke.py` drives Chromium (or Firefox with `--gecko`)
  headlessly through WebGPU acquisition, compilation, pointer, keyboard, text
  input, IME commit, pointer cancel, blur, resize, and the page-level rAF
  redraw loop. It runs in CI as the `web-browser-smoke` job and requires
  `wasm-bindgen` matching `Cargo.lock`, Playwright, and Chromium.
- `cargo test -p amec --test cli_e2e amec_new_web` checks the generated starter template.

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
