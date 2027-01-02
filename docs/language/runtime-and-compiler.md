# Runtime, host protocol, and compiler pipeline

Part of the [Ame language reference](../ame-language.md).

- The native host can compile and run a source file directly with
  `json_host --ame path/to/app.ame`. Hosts send
  `{"type":"set_binding","name":"query","value":"..."}` to update a
  declared binding. Values are JSON strings, booleans, safe integers, finite
  floats, `null`, arrays, or records; `null` is accepted only where the
  `.ame` declaration expects an optional value, and the declaration remains
  authoritative for the expected type and record shape. Since JavaScript has
  one number type, a safe integer JSON token is accepted and converted for a
  declared `Float` binding. A successful update returns `binding_updated` and
  rebuilds the shared tree. Invalid names or types return an `error` record
  without changing the current UI. `set_theme` and revisioned asset responses
  work in this mode as well. Host protocol v10 additionally accepts an optional
`"accent": "#RRGGBB"` on `set_theme`, which applies the same derived accent
ramp as the `.ame` theme block without replacing the whole palette.

- The compiler reports source path, line, and column. It rejects unknown names,
  duplicate state/action names, invalid widget nesting, and unsupported syntax.
- General-purpose computation stays in the host language when embedding is
  used. The `.ame` subset owns presentation, interactive state, and UI actions;
  C++ and Rust hosts can supply application services through the public runtime
  boundary.

## Backup / version history primitives

`ame_ui::backup::BackupHistory` is the framework ledger for snapshots and restore
points: `BackupTrigger` (`manual` / `auto_save` / `scheduled` / `pre_restore`),
`BackupState` (`pending` → `verifying` → `completed` / `failed`), bounded FIFO
retention with a byte budget (in-flight entries are never evicted,
`prune_to_budget` returns the evicted entries so hosts can reclaim their
backing stores), and `latest_successful` for the restore target of last resort.
Hosts usually drive it through the `App` trait:
`AmeRuntime::record_backup` / `complete_backup` (optionally with
`set_backup_failure_notify(true)` so failures propose an error toast), then
`backup_history()` / `latest_backup()` / `backup_counts()` for the badge/rows.

The recommended restore flow — a **pre-restore safety copy** — is
ability-verified in [`examples/backup_restore_runtime.rs`](../../examples/backup_restore_runtime.rs)
(screen: `examples/backup_restore_runtime.ame`): the screen lists snapshots from
host-owned rows (record + state), a row's `Restore` button dispatches the shared
host action with the row key in the event path; the host resolves the key,
takes a `pre-restore` snapshot (`Trigger::PreRestore`) of the target's current
state, and only then performs its own restore. Completed-only restore targets,
in-flight rows are rejected; failure proposal through `AmeEvent` opt-in.
Rust tests (`cargo test --example backup_restore_runtime`) exercise the full
flow, including through `App::on_event` with the real painted tree.

## Compiler pipeline

`.ame` source -> lexer/parser -> typed Ame program -> stateful runtime -> shared
`ViewTree` -> Ame's existing Taffy/Vello desktop backend. Rust receives a safe
native API. C++ receives the same operations through an early C ABI and header;
the ABI is not yet a compatibility guarantee.
Neither host needs to hand-author node IDs, structural paths, or JSON.
Sources over 16 KiB are parsed on a bounded 8 MiB worker stack so large editor
workspaces also compile when an embedding host calls Ame from a small worker
thread. Smaller snippets stay on the calling thread.

## Try the current implementation

```sh
cargo run -p amec -- new MyApp --android
cargo run -p amec -- check examples/host_bound_counter.ame
cargo run -p amec -- tree examples/host_bound_counter.ame
cargo run -p amec -- check examples/ame_capabilities.ame
cargo run -p amec -- check examples/ame_keyed_catalog.ame
cargo run --example rust_ame_hybrid
```

`amec-lsp` speaks the Language Server Protocol over stdio: publish-on-type
diagnostics, widget catalogue completion, hover, go-to-definition, the
document symbol outline, component rename (declaration plus every call
site), and whole-document formatting. Point any LSP client at
`target/debug/amec-lsp` with `.ame` files to get editor integration:

```sh
cargo build -p amec --bin amec
# or the standalone wrapper:
cargo build --bin amec-lsp
```
The minimal VS Code/Cursor extension in `editors/vscode/` starts
`amec lsp --stdio` automatically; set `ame.amecPath` when `amec` is not on
`PATH`. See [`../editors/README.md`](../../editors/README.md) for the other
editors.

`amec new NAME --android` creates an Android Studio NativeActivity project.
Use `--output DIR` to choose another destination. The Rust crate uses the Ame
UI source checkout from which `amec` was built, so change its path dependency
before moving the generated project to a different machine. Android SDK/NDK,
Rust Android targets, and `cargo-ndk` are required; Gradle itself is downloaded
by the checked-in Wrapper. Play signing and AAB publishing are not generated
yet. See [`android.md`](../android.md).

`amec new NAME --web` creates a browser starter with `web/index.html` and
`web/main.ame`. It wires pointer, wheel, keyboard, IME composition, clipboard,
and drag/drop DOM events into the wasm `WebHost` and repaints on
`requestAnimationFrame`. See [`web-wasm.md`](../web-wasm.md) for build steps and
the Playwright smoke test.

For a native visual preview of a source file, run
`cargo run -p amec -- preview path/to/app.ame`. Add `--watch` to recompile
on save and update the open window without restarting it. A failed compile is
shown in the terminal while the last valid preview remains on screen. The
watcher listens for native filesystem notifications on the source directory
and coalesces rapid save events before recompiling. It does not poll the file;
filesystems that do not deliver notifications may need a future polling
fallback. A failed compile leaves the last successful UI running and reports
the diagnostic in the terminal. Add `--metrics` to show an in-window HUD and
print frame timing and accounted cache usage every 30 presented frames; it
combines with `--watch`. The HUD and `FrameMetrics` break down tree build,
widget recording, Canvas host callback, and Vello render/submit/present CPU wall
time. They also report Canvas texture draw calls and referenced source bytes
(an estimate, not atlas-copy traffic), plus text, decoded image/SVG, and
app-asset cache bytes, cache entries, retained scenes, and text buffer count.
GPU execution time is not currently measured with timestamp queries. Cache bytes exclude allocator overhead, GPU
driver allocations, and text buffer contents, so they are cache diagnostics
rather than total process memory. The
HUD requests one follow-up paint at startup to replace its waiting label, then
updates only when the app is otherwise redrawn.
Add `--inspect` to outline the computed bounds of visible view nodes. Hover a
node or a row in the View Tree panel to highlight it and read its kind, display
label, logical x/y position, width, height, declared layout constraints where
available, effective scroll clip rectangle, structural identity path, and any
accessibility role/name/description attached to the node. Click a View Tree row
to pin the selection; use Up/Down to move the selection and Escape to unpin it.
The selected node is lightly tinted; a teal outline marks its effective clip
when scrolling clips part of it. Scroll the panel to browse longer trees.
Inspector mode disables retained scene
reuse so the debug outlines reflect the current layout; it can be combined
with `--watch` and `--metrics`.
`amec preview --layout-motion` enables the layout-motion interpolation opt-in
(`set_layout_motion_interpolation`) for this preview run: descendant layout
moves of nodes with matching stable identities retarget into a 200 ms ease-out
cubic tween instead of jumping (width/height changes still snap; positions
only; respects reduced motion; existing `accessibility { layout_motion: true }`
the same gate can be declared in the app source).
`amec run path/to/app.ame` remains the non-watching launch command.

Format a source file in place with `cargo run -p amec -- fmt path/to/app.ame`.
Use `--check` to report formatting drift without changing the file. The current
formatter normalizes indentation and surrounding whitespace while preserving
the source's declarations and string contents.

Compile errors include the source line and a caret. When semantic errors occur
in separate UI branches or action assignments, the compiler reports up to 32
independent problems in one pass so they can be fixed together.

An early Language Server Protocol server is available as
`cargo run --bin amec-lsp`. Point an editor's `.ame` language-server command at
that executable. It publishes diagnostics while a document is open and offers
keyword/widget completion, basic hover help, and jumps to top-level state,
binding, action, component, and record declarations. It currently syncs whole
document contents and does not yet provide semantic completion or rename.

The first two commands are headless. The hybrid example opens the native
desktop window when you choose to run it. Rust hosts can call
`ame_ui::lang::compile`, inspect `states()`, dispatch
actions with `invoke_action`, and obtain `view_tree()` without touching JSON.
For incremental adoption, `AmeRuntime::embedded_view()` returns a tree that can
be mixed directly into an ordinary Rust `View`; the Rust app keeps its existing
window, toolbar, model, and services while one screen or panel moves to `.ame`.
The host routes `AmeEvent::ActionInvoked` by action name to its own application
logic, then updates a binding with `set_binding`. `take_pending_event` exposes
typed named events and their stable target `NodePath`; C hosts can set scalar or
record-list bindings through `ame_runtime_set_binding_json`. In this mode the Rust host's window
settings take precedence over the embedded source's top-level window
declaration.
C++ hosts include `include/ame_ui.h`; strings returned by the C ABI are owned
and released with `ame_string_free`, and runtime handles with
`ame_runtime_free`. The C ABI is an early integration contract, not yet a
compatibility guarantee. C++ can inspect and update typed Int/Bool/String and
`List<Record>` JSON bindings, dispatch and poll named actions, inspect the selected light/dark theme
and window settings through
the direct API; the view tree remains available as versioned JSON for hosts
that render it with another backend. Java, JavaScript, Go, Python, Kotlin, and Swift can bind
through the C ABI or the existing versioned host protocol. The Go, Java, JavaScript, Kotlin, and
Swift adapters include program-mode startup and typed binding updates;
Python exposes the same update record through `JsonHost.send_binding`.

- `ViewTree` v22 adds a fixed-row-height `VirtualList`; the renderer computes a stable-keyed visible window with configurable overscan.
- `.ame` `VirtualList` lowering now emits only the requested visible rows and overscan. ViewTree v30 carries `total_count`, `start_index`, and an instance-specific source identifier, so separate lists over the same binding keep independent scroll windows while preserving the full content height.
- ViewTree v50 adds a composited opacity wrapper with optional easing, available through Rust and `.ame`. v49 adds ZStack layering and edge-positioned overlays; v48 adds optional SplitPane ratio animation timing/easing. ViewTree v47 adds optional delayed button tooltips. ViewTree v46 adds the checkbox mixed state for aggregate selection. ViewTree v45 carries vertical `ScrollView` follow-bottom state and one-shot offset requests. Component `slot` content is expanded before ViewTree serialization, preserving caller bindings and structural identity without adding a wire node.
