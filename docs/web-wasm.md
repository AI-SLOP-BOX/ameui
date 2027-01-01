# Web (WASM) host

Ame UI ships a browser host in `src/wasm_runner.rs` that compiles `.ame`
sources with the shared compiler, records the widget scene through the shared
`WidgetRenderer`, and presents it with Vello over WebGPU. The browser glue is
built with `wasm-bindgen --target web`, so the host page imports plain ES
module bindings.

## Build the browser package

The wasm exports live in the `ame-ui` crate (`WebHost`, `js_canvas_size`,
`js_resize_canvas`, `compile_program`). Build them from an AmeUI checkout:

```sh
cargo build --locked --lib --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir web/pkg \
    target/wasm32-unknown-unknown/debug/ame_ui.wasm
python3 -m http.server -d web 8080
```

The repository's own host page is `web/index.html`; serve `web/` and open
<http://127.0.0.1:8080/>. `web/pkg/` is generated output and is not committed.

## Start a project

`amec new NAME --web` scaffolds a minimal browser project:

```text
NAME/
  ame.toml
  README.md
  web/index.html
  web/main.ame
```

The generated `web/index.html` loads `web/main.ame`, imports `./pkg/ame_ui.js`,
and wires the same DOM events as the repository host page. `--output DIR`
chooses the destination directory.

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

## Verification

- `cargo test --lib` runs `src/dom_event_map.rs` unit tests for IME, pointer
  cancel, focus, wheel, and drag/drop mapping plus `src/testing/web_host_test.rs` static
  pins for the host-page wiring.
- `python3 tools/webgpu_smoke.py` drives Chromium (or Firefox with `--gecko`)
  through WebGPU acquisition, pointer, keyboard, text input, IME commit,
  pointer cancel, blur, resize, and the page-level rAF redraw loop.
- `cargo test --test cli_e2e amec_new_web` checks the generated template.

## Current limits

- Rendering requires WebGPU (`BROWSER_WEBGPU`); browsers without it report an
  error from `init_webgpu` instead of falling back to Canvas 2D.
- File drag/drop carries browser file names only; a host that needs file bytes
  must read them in the page and send the content itself.
- The page is a single canvas host; multi-window apps and native menus remain
  desktop-only.
