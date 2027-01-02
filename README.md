# AmeUI

<img src="assets/logo.svg" alt="AmeUI" width="72" align="right">

> **AmeUI — After the rain, a stronger UI.**
> 雨のあとに、より強いUIを。

Ame is becoming a cross-platform GUI programming language, with Rust as its
implementation and embedding layer. `amec` is the Ame Compiler: it checks, runs,
measures, and packages `.ame` sources. Authors can define apps in `.ame`; Rust
and C++ hosts can load that same source through the native runtime. The shared
`ViewTree` is a backend contract, not the language users write. The language
subset and current limits are documented in [docs/ame-language.md](docs/ame-language.md)
and its integrated desktop product finish line is [Ame UI 1.0](docs/mvp-1.0.md).

**Documentation entry point:** [docs/README.md](docs/README.md) routes every
guide through eight canonical topics — Quickstart, Architecture, Widget
Catalog, Layout & Motion, Canvas & Gestures, Testing with `amec`, Platform
Embedding, and Migration & Stability Policy ([docs/stability-policy.md](docs/stability-policy.md)).
Release notes live in [CHANGELOG.md](CHANGELOG.md).

The current `.ame` counter is headless and does not open a window:

```sh
cargo run -p amec -- check examples/host_bound_counter.ame
cargo run -p amec -- tree examples/host_bound_counter.ame
cargo run -p amec -- check examples/ame_capabilities.ame
cargo run -p amec -- check examples/ame_keyed_catalog.ame
cargo run -p amec -- check examples/workspace_catalog.ame
cargo run -p amec -- check examples/localized_settings.ame
cargo run -p amec -- check examples/file_drop_zone.ame
cargo run -p amec -- check examples/overlay_dialog.ame
cargo run -p amec -- check examples/ame_expressions.ame
cargo run -p amec -- check examples/raster_studio.ame
```

The same compiler/runtime is available as a Rust API (`ame_ui::lang::compile`)
and as a C ABI for C++ embedding. The header is [include/ame_ui.h](include/ame_ui.h);
on macOS/Linux, `sh tests/embedding/run_cpp_smoke.sh` builds the library and
runs a small C++ host that compiles the UI, receives named actions, updates
scalar and `List<Record>` bindings, and inspects the resulting tree. Go,
Java, JavaScript, Kotlin, and Swift use small JSON Lines adapters in `go/`,
`java/`, `javascript/`, `kotlin/`, and `swift/`; they exchange versioned
trees and runtime configuration with the same native renderer. The C ABI and
host protocol are early integration contracts, not stable compatibility
promises.

Rust apps can migrate one area at a time: keep their current `App`, native
window, data model, and `view!` content, then insert
`runtime.embedded_view().expect("valid Ame view")` into the Rust `View` tree. Route
`AmeEvent::ActionInvoked.action_id` to `runtime.invoke_action(...)`. Embedded
tree node IDs and structural identities are rebased when the mixed tree builds,
so they do not collide with neighboring Rust widgets. The Rust host owns the
window configuration during this mixed phase. The runnable composition sample
is `cargo run --example rust_ame_hybrid`; it keeps a Rust app shell and embeds
the counter panel from `examples/host_bound_counter.ame`. The host-bound
controls example is `cargo run --example rust_ame_search`; `.ame` owns the
search/settings panel while Rust receives typed events and owns its values.

A cross-platform desktop UI framework foundation written in Rust. Its Todo,
Control Center, and Notes examples are ordinary consumers of the same `winit`, `Vello`,
`wgpu`, Taffy, and Parley runtime.

The single product acceptance target is [Ame UI 1.0](docs/mvp-1.0.md): a
practical GUI language and shared native runtime for desktop applications.
Current implementation and remaining work are tracked in
[docs/roadmap-status.md](docs/roadmap-status.md); older 0.x documents are
historical implementation snapshots, not separate product finish lines.

The project direction and versioned cross-language tree contract are recorded
in [docs/architecture.md](docs/architecture.md). The current JSON Schema is
[`schemas/ame-view-tree.schema.json`](schemas/ame-view-tree.schema.json) (v80; versioned snapshots live in `schemas/ame-view-tree-v80.schema.json`).
JSON host asset responses use the separately versioned
[`schemas/ame-host-protocol-v10.schema.json`](schemas/ame-host-protocol-v10.schema.json).
Ame is intended to support fast iteration and production hardening over the
same `.ame` source and runtime. Rust `view!` remains the native rapid-prototype
and integration path; screens can move incrementally into `.ame` without
changing widget systems. See
[the workflow decision](docs/architecture.md#two-workflows-one-ui-system).
Desktop interaction defaults and the framework/app responsibility split are in
[docs/desktop-interaction.md](docs/desktop-interaction.md).

## Animation primitives

Every animation in Ame is one of three mechanisms: property tweens (opacity,
scale, frame size, split ratios), keyframed overrides on those tweens, or
`layout_motion` positional interpolation for reorders. Springs come in two
flavors — `spring(N)`, normalized to land exactly at `.animate(duration_ms:)`'s
deadline, and `spring_physics(stiffness, damping, mass_milli)`, which carries
position and velocity across mid-flight retargets. Stagger siblings with
`delay_ms`; collapsed under `accessibility { reduced_motion: true }`. Exit
presence is retained for 220 ms with `exit_retention: true`. Haptics are
host-side hooks and only fire on user-confirmed actions — see
[docs/motion.md](docs/motion.md) for the full rule set, reduced-motion semantics,
and haptic event contracts.

## Run

```sh
cargo run
```

## Flagship daily-use apps

The first-class example to judge Ame UI by is an ordinary consumer of the same
native runtime, with honest end-to-end tests:

- **`cargo run --example filer`** — Ame Filer, a real filesystem browser with
  search, sort, selection, breadcrumb navigation, thumbnails/preview, and
  copy/move/rename/delete actions. Its behavior is driven by real key events
  (no injected state) and covered by `scripts/e2e/filer_e2e.py`,
  `scripts/e2e/filer_visual_e2e.py` (real pixels), and `scripts/e2e/filer_actions_e2e.py`.

It uses the shared Linear-derived dark/light token ladder (modern azure
accent `#02A5E7` dark / `#0277B5` light), optical negative tracking, and the 153-glyph built-in icon set. Run it
on a desktop to inspect the native interface; on the Linux CI host it is
verified with `DISPLAY=:99`, `xdotool`, and ImageMagick frame diffs.

Declarative paint effects are reachable straight from `.ame`:
`examples/paint_effect.ame` requests liquid-glass refraction and a path morph
with `PaintEffect(kind: glass | morph, ...)` (or the `LiquidGlass` / `PathMorph`
aliases). The effects are collected from the built `ViewTree`, painted through
the real glass/morph adapters before the paint cache, and replay on cache hits;
`cargo run --example render_ame -- examples/paint_effect.ame out.png` renders the
review PNG. Hosts can also call `ameui::effect_dispatch` /
`WidgetRenderer::draw_with_effects` directly. See [DESIGN.md](DESIGN.md) for the
"no dead capability / no dishonest affordance" bar these follow.

The pixel-faithful macOS Control Center recreation is
`cargo run --example control_center_mac` — white circular icon chips with bold
blue/purple glyphs, bright hairline-outlined pills, real two-pass frosted glass,
and live sliders/toggles. `scripts/e2e/control_center_mac_e2e.py` verifies its real
pixels (white chips, blue pigment, hairlines, no orange, repaint on toggle),
and `scripts/e2e/standard_visual_e2e.py` guards the pure-default `Theme::default()`
look against orange regressions.

Run the general-purpose settings/search consumer separately with
`cargo run --example control_center`. It includes real section filtering,
controlled setting toggles, a light/dark appearance switch, and a scrollable
activity feed; its UI and sample state live entirely in the example.

The integrated `.ame` product example is `cargo run --example workspace_catalog`.
It uses one declarative screen with a Rust-owned 600-entry model, search,
category filters, stable-key selection, editable details, availability toggles,
and a host-controlled light/dark theme. Run it on your desktop to inspect the
native interface; its event and filtering behavior is covered headlessly by
`cargo test --example workspace_catalog`.

The raster-editor studio example is `cargo run --example raster_studio`.
It is intentionally a UI prototype: editor, export, and settings navigation,
editable text fields, a responsive compact layout, tool selection, and a custom
charcoal/blue theme are present; image editing and file export are not. Generate
small offscreen review images without opening a window with
`cargo run --example render_raster_studio -- target/ame-ui-raster-preview`.

The motion/VFX studio example is `cargo run --example motion_studio`.
It has Home, Editor and Export screens, with a project browser, composition and
timeline workspace, and a render-queue layout. Compact windows switch the home
projects to a thumbnail list and stack export controls vertically. Generate
offscreen previews of all three screens and compact sizes without opening a
window with
`cargo run --example render_motion_studio -- target/ame-ui-motion-preview`.

The native menu example is `cargo run --example native_menu`. It demonstrates
Rust `App::native_menus()` declarations and stable menu-action callbacks on
macOS and Windows. The current Linux winit backend cannot attach the GTK menu
bar, so this example reports that limitation instead of drawing a fake menu.
The corresponding language example can be syntax-checked with
`cargo run -p amec -- check examples/native_menu.ame` and uses `menu` blocks
to connect native commands to `.ame` actions.

The desktop system-tray example is `cargo run --example system_tray`. Rust apps
can provide an RGBA icon and menu through `App::system_tray()`, receive menu
callbacks, restore the main window from an icon click, and opt into close-to-tray
behavior. Linux uses the StatusNotifier/KStatusNotifierItem backend; visibility
depends on the desktop environment and its tray support. Tray configuration is
static for the lifetime of the app and is not yet expressible in `.ame`.

The Python-owned image provider example is `python3 examples/python_asset_gallery.py`
after building the shared native host with `cargo build --example json_host`.
It demonstrates revisioned SVG references, host-side bytes, and a recoverable
missing-image response without adding image-loading policy to Ame UI.

Run the text-centric Notes consumer with `cargo run --example notes`. It
supports creating, selecting, searching, editing, and deleting notes, with a
multiline editor and a light/dark theme switch. Notes live in memory for this
example; this is a framework reference app, not a persistence demo.

The sample desktop app supports adding and editing tasks, completion, search,
All/Active/Important/Completed filters, optional `YYYY-MM-DD` due dates,
importance flags, one-step undo for task changes, and local persistence. Existing
task files without the newer due-date and importance fields are still loaded.
Edits are saved asynchronously, coalescing rapid changes so typing does not wait
for a disk write.

## Development checks

The CI workflow is configured to run formatting, all unit/integration/example
targets, and platform-native checks on Linux, macOS, and Windows for every push
and pull request. In addition, the canonical `linux` remote runs a post-receive
hook (`cargo check` → `scripts/check_examples.sh` → Python unittest → `cargo test --lib`);
`UNIT TEST OK` on that hook is the current green signal for pushes to it. To run the local checks:

```sh
cargo fmt --all -- --check
cargo test --all-targets
cargo check --all-targets
```

### Current implementation status

The tracked backlog is empty: every row in `docs/history/リクエスト履歴.md` has been
retired. The library carries 1600+ unit tests and 100+ measurement pins; the
last recorded Linux signal was
`lib 1617 / measurement 109 / codegen_cli 18 + codegen_cli_extra 1 green、all-targets + wasm32 warning 0、800 行違反 0。`
(reproduce locally with the three commands above).

The `amec` CLI also exposes `schema` (self-describing widgets, arguments,
modifiers, and theme/accessibility keys), `semantic-tree`, `trace` (Chrome
Trace / Perfetto layout and paint events), `measure --list-targets`, and
`check --format json` for structured diagnostics; run `amec --help` for the
full surface.

The wasm browser host compiles for `wasm32-unknown-unknown`, records a Vello
scene (`paint_scene` through `WidgetRenderer::draw`), and presents through a
real WebGPU device in headless Chromium. The verification log records
`browser Compile -> WebGPU present now passes with no errors.`
(`実ブラウザ WebGPU present 検証 PASS`, backend `BrowserWebGpu`, surface
`480x240`; reproduction script `scripts/e2e/webgpu_smoke.py`). That proves the
compile → scene → WebGPU-present path, not full in-browser rendering: complete
widget/text painting, hit-testing, and the rAF loop are still unverified.

Many of the newer modules are pure, pinned foundations — decision logic and
contracts verified by tests rather than live integrations. Their real OS, GPU,
and LSP protocol wiring (plus the browser rAF loop noted above) remains
residual work.

Implement `ame_ui::app::App` to receive `AmeEvent` values and add vector shapes to
each `vello::Scene`. Use `ame_ui::layout::LayoutTree` to calculate Flexbox node
positions and sizes. The Todo sample supports adding, inline editing,
completing, searching, filtering, scrolling through, and deleting tasks,
including bulk deletion of completed tasks. Tasks persist between launches.
Text input supports Japanese IME preedit/commit, cursor movement, and selection.
Focused single-line fields also support the system text clipboard: Command+C/X/V
on macOS and Control+C/X/V on Windows/Linux. Clipboard failures are reported to
the application as `AmeEvent::ClipboardFailed`.
Rust hosts can also use [`ame_ui::clipboard::Clipboard`](src/window/clipboard.rs) to
read or write app-owned text payloads. `.ame` does not yet declare clipboard
commands; foreign-language hosts can use their platform clipboard API.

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

The same tree can include a controlled slider. Dragging or using arrow keys
emits a new value; the state update then rebuilds the tree with that value:

```rust
let intensity = self.intensity.clone();
ame_ui::view! {
    VStack {
        Slider(intensity.get(), 0.0, 1.0)
            .on_change(move |value| intensity.set(value))
    }
}
```

Rust hosts can build the same tab composition with a selected `String` and
named action. The tab ID arrives in `AmeEvent::ActionInvoked.value`; update the
selection state to switch pages:

```rust
use ame_ui::view::{TabPage, TabsView, View};

TabsView::new(self.section.get(), "section_changed")
    .page(TabPage::new("search", "Search", View::Text("Search page".into())))
    .page(TabPage::new("settings", "Settings", View::Text("Settings page".into())))
    .into_view()
    .expect("valid tab selection")
```

`App::window_config()` controls the initial native window title and size.
`App::on_frame_metrics()` receives FPS, frame interval, tree-build, UI-recording
and GPU-submit times, node count, and a slow-frame flag for each successfully
presented frame, so performance regressions can be measured without
app-specific timers.
`Card`, `Center`, `Title`, `Caption`, `frame`, and `padding` are framework components with
shared rendering and layout behavior, rather than Todo-specific drawing code.
Any view can be wrapped with `.frame(Some(width), Some(height))` or
`.padding_insets(EdgeInsets::vertical_horizontal(vertical, horizontal))`.
Use `Spacer()` inside a stack to separate groups and `MaxWidth(896) { ... }`
to build a centered, responsive desktop content column. Set intentional gaps
directly in the DSL with `VStack(spacing: 24) { ... }` or
`HStack(spacing: 8) { ... }`.
Set text size inline with `Text("Section title").font_size(22)`.
Buttons support `.small()` and `.large()` density modifiers; these adjust
their layout, label size, hit target, and corner radius together.
Built-in controls use semantic colors from `Theme::light()` by default; an app
can return `Theme::dark()` or a custom palette from `App::theme()`. Root content
now expands to the available desktop width up to a readable maximum.

The runtime builds a versioned, serializable `ViewTree` from `view()` on each
redraw, lays out `VStack`, `HStack`, padded `Card`, and clipped `ScrollView` containers with Taffy,
and draws semantic `Title`, `Text`, inline `Markdown`, `Caption`, validation-aware `TextField`, multiline `TextArea`, `Checkbox`, `Slider`, and `Button` nodes
using Parley and Vello. Rust callbacks live in a separate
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
that leave the active tree. `If(condition) { ... }` may omit `else` when the
false branch should be empty. Scroll views measure descendant layout bounds
for their content range while nested scroll views keep independent ranges.
Apps can access view state from `view_with_state` and
`draw_with_state`. A future `.ui` frontend can produce the same versioned tree
and bind its actions in the host language.

Use `View::overlay(base, foreground)` in Rust or `Overlay { base foreground }`
in `.ame` to place a centered foreground above a full-size base. Use
`View::overlay_with_dismissal(..., "close")` or
`Overlay(action: close) { ... }` to invoke a named action from backdrop clicks
and Escape. Only the foreground receives pointer and keyboard focus; the shared
shared tree carries this behavior to other frontends.

For language-neutral actions, set `.action_id("save_document")` on a button or
`.action_id("sync_changed")` on a `CheckboxView`, or set
`.change_action_id("query_changed")` / `.submit_action_id("search")` on a text
field. These names travel in the shared tree; the host receives
`AmeEvent::ActionInvoked { target, action_id, value }`. Text actions serialize
their value as a JSON string, checkbox actions as a JSON boolean, slider actions
as a JSON number, and buttons may include an explicit string payload. A Rust,
Python, Go, or C++ host can map the same action name to its own function. The
JSON Lines ready record reports separate host
protocol and tree versions. The native runtime
can render a shared `ViewTree` directly through `App::shared_view_tree`; the
`json_host` example streams versioned trees and named events over newline JSON.
Before rendering, the runtime checks tree versions, safe and unique node IDs,
structural paths, container shape, and supported value ranges. Unknown
serialized fields are rejected. Rust `view!` trees pass the same validation.
Build the native host once, then let Python launch that executable directly:

```sh
cargo build --example json_host
python3 examples/python_json_host.py
```

For CI or protocol debugging without creating a native window, run the same
host executable with `--headless`. It accepts the initial tree first, then
streams asset requests and offscreen Vello scene status as JSON Lines. A real
Python-to-Rust round-trip is covered by `cargo test --test python_host_e2e`.

`AME_UI_HOST` can point to a packaged host executable, and `AME_UI_PROFILE`
selects `release` instead of `debug`. The initial Python builders are in
`python/ame_ui`; install them for local development with
`python3 -m pip install -e python`. `vstack`,
`button`, `text_field`, `checkbox`, and `text_area` build nodes, while
`build_tree` assigns routing IDs and structural paths. Keyed `for_each` children
retain their identity when reordered. `JsonHost` manages the host process,
validates the ready handshake, sends trees, theme changes, and bounded asset
responses, and yields typed
JSONL event records; applications can keep their own process discovery and
model logic. `asset_image` adds an opaque ID and revision while the Python host
owns loading and bytes. Raster and SVG builders accept `fit="contain"` (default),
`fit="cover"`, or `fit="fill"`; Rust, Python, and other hosts serialize the same shared tree contract.
To check the generated tree without
opening a window, run:

```sh
python3 examples/python_json_host.py --emit-tree | cargo run --example json_host -- --validate-only
```

Run the Python frontend builder checks without opening a window:

```sh
python3 -B -m unittest discover -s python/tests -v
```

To exercise a sequence containing both valid and invalid updates without opening
a native window, run:

```sh
python3 examples/python_json_host.py --emit-test-stream | cargo run --example json_host -- --validate-stream
```

The stream validator reports each accepted or rejected line and continues after
invalid JSON or unsupported tree versions. The interactive host uses the same
tree parser and ignores invalid updates while its window remains open. A host
frontend may also send `{"type":"set_theme","theme":"dark"}` or the
corresponding `light` record; semantic appearance is runtime configuration,
so it does not add platform-specific fields to the shared tree. Protocol v10
also accepts an optional palette override,
`{"type":"set_theme","theme":"dark","accent":"#E98245"}`. The runtime derives
the hover / pressed / selection ramp from the accent exactly as it does for
`theme { accent: ... }` in `.ame`; a malformed `#RRGGBB` or an unknown field is
rejected without changing the current theme. All six host adapters expose the
accent as an optional argument on their theme API; omitting it preserves the
v9 wire shape and the runtime palette.

Run the Python-owned Notes reference app with the native Ame UI host using
`python3 examples/python_notes.py`. Its notes model stays in Python; keyed
`ForEach` rows keep their identity when the filtered list changes. Its toolbar
also switches the native host between the shared light and dark palettes.

To let Python own bindings for a screen declared directly in `.ame`, build the
native host once with `cargo build --example json_host`, then run
`python3 examples/python_ame_program.py`. It handles named text and checkbox
events and sends type-checked binding updates back to the Rust runtime.

Run the Go, Java, and JavaScript host adapter round-trip against the real native
runtime with `sh scripts/host_language_smoke.sh`. The script compiles
`examples/host_bound_controls.ame` directly in the native host. Each language
launches the same Rust runtime, validates its version handshake, updates typed
String and Bool bindings, receives update acknowledgements, checks a type error,
and changes the theme. The examples contain no renderer, layout engine, or
manual node-ID allocation. Python hosts can use `JsonHost.send_binding` with
the same protocol.

To render the Control Center through the actual Vello pipeline without creating
a window or changing the desktop, run:

```sh
cargo run --example render_control_center -- target/ame-ui-previews
```

This writes compact, desktop, and scrolled compact PNGs under the target folder.
It also writes light hover and dark focus states for the Save button. The images
are produced offscreen and do not open or resize a desktop window.

To render the Notes example at compact and desktop sizes in light and dark
themes, run:

```sh
cargo run --example render_notes -- target/ame-ui-notes-previews
```

This uses the same Vello renderer and writes three offscreen PNGs without
creating or resizing a desktop window.

To compare the three shared image fit modes through Vello, run:

```sh
cargo run --example render_image_fits -- target/ame-ui-image-fits.png
```

This writes a single 760×330 offscreen preview; it does not open a window.

To measure resize-frame work at compact, ordinary, and wide sizes, run:

```sh
cargo run --example bench_resize -- 120
```

The report separates view-tree construction/validation, layout/scene construction,
and Vello rendering/GPU completion. Timings depend on the machine and GPU; they
are a repeatable local comparison, not a cross-platform performance guarantee.

To profile the real `.ame` workspace screen with small, 500-row, and 2,000-row
catalogs at compact and desktop widths, run:

```sh
cargo run --example bench_catalog -- 5
```

This offscreen benchmark reports host-binding updates, shared-tree rebuilding,
Taffy layout/Vello scene construction, and GPU completion separately. It opens no
window. Large catalogs are not yet virtualized, so the current results guide
performance work rather than claim the 1.0 performance criterion.

Inline SVG markup is available in the shared tree and macro as
`Svg(include_str!("icon.svg"), 24, 24)`. The desktop renderer rasterizes it at
the current display scale and caches the resulting image; external file links
inside the SVG are disabled.

Embedded raster images are also available as
`Image("data:image/png;base64,...", 160, 100)`. PNG, JPEG, and WebP data URIs
are decoded and cached at the display scale. The framework does not perform
network or filesystem loading; applications can load assets through their own
platform or async layer and pass embedded data to the view.

Create state through the context passed to `run_with`. `State::set` and
`State::update` send a coalesced event-loop notification when the value changes;
the next redraw calls `view_with_state()` again. Button hover is also held as
node-scoped state, so it follows the same invalidation path. This state API is
runtime-scoped and currently requires `Clone + PartialEq + Send` values.

Tab and Shift+Tab move keyboard focus through enabled buttons, checkboxes, and
text fields in view order. Focused controls show a focus ring; Enter and Space
activate focused buttons and checkboxes and show their pressed appearance while
held. Space inserts a space in a focused text field. Enter in a text field
invokes its submit callback when no IME composition is active. Pointer activation occurs
when the pointer is released inside the original control.

## Source layout

- `src/lib.rs` exposes the core modules; the domain directories (`src/render/`,
  `src/window/`, `src/infra/`, `src/audio/`) are re-exported from the crate root,
  so `ame_ui::<module>::…` paths stay stable. `src/main.rs` starts the sample
  application.
- `src/app.rs` and `src/app/` define the public `App` trait, `run` entry points,
  Canvas integration, and the multi-window manager.
- `src/core/window.rs` and `src/core/window/` own the winit event loop, window,
  input dispatch, and render surface; `src/core/engine.rs` owns the Vello scene
  and renders it into the surface.
- `src/event.rs` defines the typed `AmeEvent` values; winit window and input
  events are translated into them in `src/core/window/`.
- `src/layout.rs` wraps Taffy's Flexbox/Grid tree and computed node geometry.
- `src/view.rs` and `src/view/` define the declarative view nodes, `view!` macro,
  and `ViewTree` validation.
- `src/widgets.rs` and `src/widgets/` hold the retained renderer and built-in
  widget layout and painting (node paint lives under `src/widgets/render/`).
- `src/lang.rs` and `src/lang/` hold the `.ame` parser, lowering, runtime, AOT,
  and C ABI.
- [docs/codebase-map.md](docs/codebase-map.md) is the full module map.

This is an early cross-platform framework. Its desktop window, layout,
scrolling, resizing, text editing, selection, and named-action paths are
implemented, and the library is cross-checked for Android and iOS. Primary
touch can activate controls and scroll overflowing viewports. Android derives
two-finger pinch, pan, and rotation events; iOS uses native gesture recognizers.
Hosts can provide safe-area and software-keyboard insets, and the runtime emits
resume/suspend events. Safe areas are discovered natively on iOS, Android, and
macOS, and the iOS/Android soft keyboard is discovered automatically where the
platform exposes it. A focused editor is scrolled back into view when an inset
or viewport-size change is reported. Device validation, keyboard avoidance
verification, device-specific gesture tuning, and state restoration remain
future work. Touch scrolling includes
inertial glide and elastic edge return. The desktop runtime exposes role, label,
value, bounds, focus, and common control actions to native screen readers
through AccessKit.

Generate an Android NativeActivity starter with `amec new MyApp --android`.
It includes an Android Studio project and a Gradle task that builds the Rust
library for arm64 and x86_64 through `cargo-ndk`; it still requires a local
Android SDK/NDK and does not configure Play signing. See
[the Android host guide](docs/android.md).

Generate a browser starter with `amec new MyApp --web`. It wires pointer,
wheel, keyboard, IME composition, clipboard, and drag/drop events into the
wasm `WebHost` and repaints on `requestAnimationFrame`. See
[the Web/WASM host guide](docs/web-wasm.md).

The crate is dual-licensed under MIT or Apache-2.0; authored `.ame` application
files retain their authors' licensing. See [the licensing notes](docs/licensing.md),
[the asset inventory](docs/assets.md), [dependency and build records](docs/supply-chain.md),
and the dependency policy in `deny.toml`.

## Linux CI

The Linux post-receive hook runs, in order: `cargo check` -> `sh scripts/check_examples.sh` -> `python3 -B -m unittest discover -s python/tests` -> `cargo test --lib`.
