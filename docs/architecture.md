# Ame UI architecture decisions

## Product direction: Ame is a GUI language

The user-facing product is the `.ame` GUI language, implemented by a native
renderer/input/layout runtime. `src/lang.rs` coordinates its frontend, with
parsing, expression evaluation/type checking, and lowering in separate modules;
the current documented subset is in [ame-language.md](ame-language.md). Apps
embed the UI runtime inside JavaScript, Java, Go, Rust, Python, C++, or another
host. Rust has a direct native embedding API; other hosts can use the versioned
C ABI for typed bindings/events or the JSON Lines bridge to a native Ame
window. The host owns application rules, persistence, services, and lifecycle;
Ame owns presentation, layout, input, and drawing. The current C ABI is an
early milestone contract and not yet a compatibility guarantee.

The versioned `ViewTree` below remains an internal/backend interchange format
for renderers and foreign hosts. It is not the `.ame` source language and does
not make JSON the primary embedding API. The existing Rust `view!` interface
continues to serve Rust-native applications and can evolve independently.

## Two workflows, one UI system

Ame should make the first useful screen fast to create, then let the same
project become production-grade without replacing its widgets or renderer.
The two workflows are:

- **Quick iteration:** edit `.ame`, see the screen quickly, use sensible
  defaults, and get focused compiler feedback. Rust `view!` remains available
  when a team wants native Rust callbacks, libraries, or a quick host-owned
  prototype.
- **Production hardening:** run stricter project checks for type correctness,
  layout constraints, accessibility metadata, localization coverage, and
  explicit host-service/action contracts before packaging.

These are workflows over the same `.ame` source, component vocabulary,
versioned tree, and rendering/runtime implementation. Development mode may
relax convenience requirements or show warnings, but it must not produce a
different tree meaning. Production checks turn unresolved warnings and missing
contracts into build failures. Moving a Rust-owned screen to `.ame` should be
incremental through `View::embedded_tree`/`AmeRuntime::embedded_view`; Rust keeps
ownership of the existing model and OS integrations while the UI panel moves.

Rust `view!` and `.ame` are two frontend choices, not two levels of widget
quality. The language is the cross-language source of truth; the Rust frontend
is the fast native escape hatch and migration bridge. The framework must not
maintain a separate “quick” renderer and “production” renderer, since that
would make prototypes behave differently after hardening.

## Shared view tree is the frontend contract

Every frontend lowers to the same versioned, declarative `ViewTree`. Rust's
`view!` macro and the `.ame` compiler are authoring frontends; other language
hosts consume that same tree and runtime contract. The JSON representation is defined by
[`schemas/ame-view-tree.schema.json`](../schemas/ame-view-tree.schema.json).
Asset requests and native file drag/drop events in JSON Lines use the separate
[`schemas/ame-host-protocol-v10.schema.json`](../schemas/ame-host-protocol-v10.schema.json)
contract.
The Rust `ViewTree`, `ViewNode`, `ViewKind`, `NodePath`, and `StableKey` types
are the current reference implementation of that contract.

The schema describes structure and display data. Executable callbacks are
intentionally excluded. Rust closures stay in the runtime-local registry and
are rebound when the tree is rebuilt. Schema v9 introduced optional `action_id`
references to buttons and change/submit action references to text fields. A host resolves
those names in its own language and receives `AmeEvent::ActionInvoked` with the
current target ID and a typed value (strings for text and optional button
payloads, booleans for checkboxes, numbers for sliders, and structured payload
plus position for drops). The JSON Lines ready record reports separate host
protocol and tree versions. This lets Rust, Python, Go, Java, JavaScript, Kotlin, Swift, and C++
frontends share the same declarative tree and event vocabulary without
serializing executable code. `id` is valid only for the current tree snapshot;
durable state continues to use `identity`. v5 added horizontal stacks, padded
cards, semantic title and caption text, and clipped scroll views.
JSON host adapters accept finite floats and `null` binding values; the `.ame`
declaration remains authoritative for numeric types and whether a binding is
optional. A safe integer token is normalized to `Float` when the declaration
expects `Float`, accommodating hosts whose JSON encoder cannot preserve `1.0`
as distinct from `1`. A null update to a non-optional binding is rejected by
the runtime.
v6 adds per-view fixed frames and configurable edge insets as generic layout
wrappers, available to every frontend through the shared tree.
v7 adds inline SVG markup with an explicit logical-pixel size. This keeps the
node usable from any frontend while excluding filesystem paths and callbacks from
the shared format. v10 adds a generic `Center` container that aligns child content
on both axes and fills the available parent space.
v11 adds a generic percentage `ProgressBar` node.
v12 adds a flexible `Spacer` node, a `MaxWidth` container, and configurable
stack gaps. `HStack` now uses leading alignment with a consistent default gap;
use `Spacer()` explicitly when groups should be separated across the available
width. `MaxWidth(896)` fills its parent up to a readable 896 logical-pixel
column and adapts to narrower windows. `VStack(spacing: 24)` and
`HStack(spacing: 8)` set per-layout gaps. Text can override its font size with
`Text("Section title").font_size(22)`; the selected size is preserved in the
shared tree, together with its body, title, or caption color role.
Buttons also expose `.small()` and `.large()` density modifiers. Their label
size, padding, height, and corner radius move together, so compact toolbars and
prominent actions can use the same generic control without app-specific drawing.
v13 added per-axis minimum and maximum dimensions through `LayoutLimits` and the
Rust `.layout_limits(...)` modifier, so any frontend can constrain a generic view
to fit compact windows or preserve a control's usable size.
v14 adds a controlled, named-action `Checkbox` usable from Rust and JSON frontends.
v15 adds `TextArea` with explicit visible height and named text change and submit
actions; v16 adds a serializable disabled-button state; v17 adds cross-axis
alignment through `View::align(CrossAlignment::{Start, Center, End, Stretch})`;
v18 adds a serializable disabled-checkbox state. v19 adds explicit `contain`,
`cover`, and `fill` image fitting to raster and SVG nodes. v20 adds opaque,
revisioned app-owned image references; the host resolves bytes through protocol
v3 while image decoding runs asynchronously in the renderer's worker path.
v21 adds Taffy's equal-fraction grid container with automatic rows and row-major
placement; `.ame`, Rust, and Python lower it to the same versioned tree node.
`MaxWidth` expands to available width up to its cap, and `Spacer` consumes spare
stack space for flexible layouts.
v27 adds named overlay dismissal through Escape and backdrop clicks.

v40 adds a layout-backed `Canvas` slot. v41 adds a wrapping flow container. The host's `App::draw_canvas` callback
receives its logical bounds during tree-order scene recording; the callback is
clipped to the slot and surrounding scroll clips. Rust hosts can draw vectors
or register same-device `Rgba8Unorm` textures through `CanvasContext`; Vello
copies registered textures GPU-to-GPU into its image atlas. Zero-copy sampling
and canvas-only frame scheduling remain future work. v39 adds selectable row
wrappers for compound Table rows; v38
adds selectable-button metadata and host-applied replace/toggle/range selection
intents; v37 adds ContextMenu wrappers with pointer-positioned menus and named
actions; v36 adds explicit GridSpan placement; v35 adds GridSpan nodes for
multi-track grid cells. v34 adds generic drag sources/drop targets with host
action callbacks. v33 adds a clipped horizontal scroll viewport with horizontal
wheel input. v32 adds a controlled two-child SplitPane with a draggable
proportional divider and numeric action values. v31 adds a controlled Select
node with stable option IDs and string action values. v30 adds total row count
and start index metadata so `.ame` virtual lists can lower only visible rows.
v29 adds theme-aware accent text roles. v28 added optional, language-neutral
accessibility metadata (`role`, `name`, and
`description`) to each node. Rust views can attach it with
`View::accessible(child, role, name)`; the wrapper preserves the child's visual
layout and routing identity. The desktop runtime exposes the current tree,
physical bounds, values, focus, and supported control actions through AccessKit.
Native screen-reader interaction still needs validation on each desktop OS, and
equivalent semantic builders for the other language SDKs remain outstanding.
`.ame`'s `Tree` control lowers a flat preorder record list into stable-keyed rows
made from existing padding and button nodes; disclosure/select actions send each
row's key as a string payload, keeping tree state owned by the host. Selectable
buttons also carry a group and stable key. Plain click requests replacement,
Command-click on macOS or Ctrl-click elsewhere requests a toggle, and Shift-click
requests range extension from the last anchor. The host applies these intents to
its complete collection, including rows outside a virtualized window.
v25 adds an optional string payload to named Button actions. v26 adds an overlay
node with a centered foreground and isolated input layer. `.ame` lowers `Tabs`
into ordinary button, stack, and keyed-page nodes; no language-specific closure
enters the shared tree.
Window sizes and resize events use logical pixels. During a live resize, redraw
requests are coalesced to roughly 60 FPS; the latest surface size is used for
each frame, and a final redraw is scheduled after a burst of resize events.

Single-line text fields handle the platform's standard copy/cut/paste modifier
and keep the OS clipboard adapter alive for the window lifetime. macOS uses
Command; Windows and Linux use Control. A failed clipboard operation is reported
as `AmeEvent::ClipboardFailed`; attempting to paste from an empty or non-text
clipboard is a no-op. These shortcuts are suppressed while IME composition is
active. This is runtime input behavior; the v20 tree carries the generic editor
node but not platform-specific clipboard objects.
The shared interaction layer obtains these conventions from
`platform::DesktopPlatform`: primary shortcuts use Command on macOS and Control
on Windows/Linux; word movement uses Option on macOS and Control on
Windows/Linux. Each policy is tested against all three platforms, independent
of the OS running the test. Plain-text paste, the delivered `.ame` flavor,
deliberately stays on the text path (passwords must not bypass the text
password guard); hosts that need richer content use `ame_ui::clipboard::Clipboard`
(`read_html` / `write_html`, macOS/Windows/Linux via platform `text/html`)
or the window's `ClipboardAccess` trait, which exposes `get_html` / `set_html`
through the same host seam (the default implementation returns an error for
hosts that do not implement it). The CI matrix also builds and runs the common test
suite on native macOS, Windows, and Linux runners.

Scroll feel follows the same policy boundary. `ScrollPhysics::current()` picks
the desktop profile, and `App::scroll_physics()` lets an app tune delta scale,
touchpad velocity blending, glide decay, stop threshold, and velocity cap. A
view tree stays identical across OSes; a host can still provide a tuned profile
or select `ScrollPhysics::for_platform(...)` when it intentionally wants a
different feel. Invalid values are normalized to bounded runtime ranges.

The tree uses tagged JSON objects rather than language-specific enums. Text is
UTF-8. `id` is an ephemeral, nonnegative safe JSON integer and must not be
persisted as state identity. `identity` is a structural path. Static children
use slot segments, keyed collection elements use typed key segments, and
conditional descendants include the active `then` or `else` branch segment.
Numeric collection keys are limited to the interoperable safe-integer range
(`-(2^53-1)` through `2^53-1`); use strings for larger identifiers. The Rust
builder rejects out-of-range numeric keys.

Before rendering, `ViewTree::validate` checks the supported version, safe and
unique routing IDs, unique structural paths, parent/child path construction,
container shape, and runtime-sensitive value ranges. Rust tree construction,
direct shared-tree apps, and JSON-host updates all pass through this check.
Serde also rejects unknown fields so a newer producer cannot silently send
fields that an older reader ignores.

SVG nodes carry inline markup, fixed logical-pixel size, and a fit mode. The desktop renderer
rasterizes at the current display scale and caches the resulting Vello image. SVG
markup is limited to 4 MiB, output dimensions to 4096 pixels per side / 16 MP, and
external file references inside the SVG are disabled. Embedded data images remain
available. Raster image nodes support PNG/JPEG/WebP data URIs. Decoding still
runs while recording the retained scene; app-managed asynchronous asset providers
and cache lifecycle are the next image milestone.

## Compatibility

`version` is the tree-format version, currently `80`. Versions 1 through 79 remain
available as historical schemas. A reader must reject an
unsupported version rather than silently guess. Adding a node kind, changing a
field's meaning, or changing identity construction requires a versioned schema
change. Compatible optional fields can be added only when old readers can safely
ignore them; each version rejects unknown fields to make mismatches explicit.
JSON is the initial interchange encoding. Other encodings, including
Protocol Buffers, may be added later only if they preserve the same semantics.

## State and identity lifetime

State stored under a `NodePath` belongs to the currently active tree. After a
successful rebuild, paths absent from that tree are pruned. Switching an `If`
branch removes the old branch's state; returning to it starts with fresh state.
Keys must be unique within each `ForEach`; duplicate keys are a tree-build
error, never a warning or fallback identity. `.ame` maps `ForEach` records to
these same keys, and its host event adapter includes the stable `NodePath` in
the pending `HostAction`. A host can therefore identify the row after a reorder
without treating the transient `ViewId` as durable. The C ABI JSON binding
setter accepts typed scalar or record-list values; record schema validation
happens before a binding is replaced. The runtime currently escalates a tree
build error to a fail-fast panic because there is no user-facing error surface
yet.

## Update pipeline and invalidation boundaries

The runtime treats four kinds of work as separate concerns:

1. **State notification** coalesces writes and schedules the UI thread. This is
   currently app-wide: a state write causes `App::view()` to be evaluated again.
2. **Tree reconciliation** compares old and new snapshots by `NodePath`. `ViewId`
   is transient and must never be used to match nodes across snapshots. The current
   `ViewTree::diff` reports insertions, removals, moves, and content updates. It is
   intentionally conservative: structural or content changes dirty both layout and
   paint. Runtime-local event callbacks are rebound from the new snapshot regardless
   of whether the declarative node changed.
3. **Layout invalidation** will track geometry inputs (constraints, text metrics,
   spacing, visibility, and child order) and propagate dirtiness to affected
   ancestors. The runtime now retains Taffy nodes by `NodePath`, updates only changed
   styles/child lists, and skips layout construction and computation when the tree,
   viewport, and scale factor are unchanged. Taffy's cached measurements remain
   available for changed layouts.
4. **Paint invalidation** will track visual inputs and reusable display resources.
   A geometry change invalidates paint for the affected region; a paint-only change
   should preserve layout. The widget renderer now retains its Vello scene and
   reuses it while tree content, viewport, scale, and theme are unchanged. Input and
   state events invalidate that cache. Vello still submits/renders the complete
   retained scene to the GPU; per-node paint updates and partial GPU rendering remain
   future work. App-provided custom vector drawing is recorded each frame
   separately; a layout-integrated external GPU canvas is not implemented yet.
   Its host/resource/composition contract is tracked in
   [custom-canvas.md](custom-canvas.md).
   Text shaping buffers and intrinsic measurement entries are retained only for
   strings present in the current tree, so replaced search terms and edited
   document snapshots do not accumulate across updates. The intrinsic text
   measurement cache also has an 8 MiB content budget, including transient
   cursor-measurement strings.

These boundaries are an implementation path, not a claim of fine-grained reactivity.
`view!` now captures `State::get()` reads made while each node expression is built;
each runtime node carries those `StateId`s, and `ViewTree::nodes_depending_on` can
resolve a set of changed states to affected nodes. These dependency IDs are runtime
metadata and are deliberately omitted from the shared JSON format. Reads performed
outside a `view!` node expression (for example, in a local variable prepared before
the macro) are not attributed to a node. State notifications still rebuild the app
snapshot. Dependency capture can identify affected nodes, but does not yet skip
unaffected view expressions. When a rebuilt tree is unchanged, the runtime reuses
the Taffy layout and retained built-in widget scene. When a tree changes, immutable
static branches can reuse their recorded scenes if identity, contents, layout origin
and size, theme, and scale still match. The branch cache is capped at 512 entries
and evicts least-recently-used scenes. The final Vello scene is still submitted as a
whole; dirty-region GPU presentation remains future work.

When a node disappears, identity-keyed view state and any future node-owned layout,
paint, text, or GPU resources must be pruned together. A diff across different tree
schema versions requires a full rebuild; snapshots from different versions must not
be incrementally reconciled.

## Cross-platform interaction feel

Ame owns widget drawing, layout, scroll physics, and input interpretation so it
can offer consistent behavior across operating systems. OS-specific feel is a
deliberate Ame-controlled profile or policy, not an accidental dependency on
native widgets. The initial text field routes winit text and IME
preedit/commit events, but has not yet been manually verified across operating
systems. Scroll physics, clipboard, accessibility, and platform lifecycle
remain separate design and implementation work.

## New pure module slices (REQ-552..576): decision cores, paint adapters, host seams

The most recent top-level additions extend the framework with headless
*decision/algorithm* cores, a few Vello paint adapters, and host-facing seams.
They are grouped below by what is actually implemented. In every case the
decision logic and unit pins exist; real OS/GPU/LSP protocol integration is an
explicit residual, not a claim of working wiring.

**(a) Pure decision/algorithm slices with unit pins.** `std`-safe, deterministic,
clock-free where timing matters, pinned by unit tests, with no widget, renderer,
`.ame` parser, OS, or GPU dependency:

- Layout/geometry: `src/grid_named.rs` (REQ-563, named grid areas that survive a resize),
  `src/variable_virtual.rs` (REQ-564, stable-key row virtualization and anchor preservation),
  `src/render/dirty_region.rs` (REQ-565, old/new-bounds dirty-rect union),
  `src/layout_direction_bridge.rs` (REQ-557, logical-to-physical RTL edges, magnetic snap, scrollbar side),
  `src/caret_scroll.rs` (REQ-573, stateless caret blink and stable-key scroll anchor).
- Value/state policy: `src/design_tokens.rs` (+ `src/design_tokens/tests.rs` pins, REQ-574, named tokens and non-opacity property transitions),
  `src/locale_negotiation.rs` (REQ-571, BCP-47 parsing, Accept-Language negotiation, catalog re-resolution),
  `src/dsl_runtime_parity.rs` (REQ-560, `.ame` wrapper declarations versus runtime capability over a `ViewTree`),
  `src/frame_animation_bridge.rs` (REQ-561, caller-supplied `FrameClock` sampling of NumberRoll/PressScale/ScrollProgress),
  `src/net_image_view.rs` (REQ-558, loader states projected to Placeholder/Loading/Ready/Failed plus a retry id),
  `src/render/hdr_integration.rs` (REQ-553, theme sRGB colors bound to HDR linear-light tone-mapping/composite).
- Diagnostics/CI: `src/visual_regression.rs` (REQ-575, stable `CaseDigest` and deterministic RGBA8 diff),
  `src/quality_gate.rs` (+ `src/quality_gate/tests.rs` pins, REQ-576, fuzz/coverage/bench regression decision).

**(b) Paint adapters wired into Vello `Scene`s.** Thin raster bridges under
`src/widgets/render/`; the headless measurement harness records a real Vello
scene offscreen, so each pixel difference is attributable to the declared spec:

- `src/widgets/render/gpu_effect_paint.rs` (REQ-552) — lowers `shader_effect`/`sdf`
  declarations into `GpuEffectKind` and paints them into a `Scene` (CPU raster
  uploaded as a texture; no real wgpu/WGSL shader module or `ViewKind` wiring).
- `src/widgets/render/reflow_paint.rs` (REQ-554) — converts `fluid_reflow`
  interpolated cluster positions into a paint-only Y delta for text leaves
  (layout is untouched; automatic paint-walk/clock wiring is residual).
- `src/widgets/render/shape_effects_paint.rs` (REQ-562) — one Vello adapter composing
  squircle smoothing, alpha-mask ramp, inner shadow, and path-morph trim behind a
  single declarative spec (no `lang::compile` or real `ViewKind` wiring).

**(c) Host-facing seams: pure cores, real OS/GPU/LSP integration still absent.**
These expose decisions a native or web host must apply, feeding its own events
and timestamps. The modules themselves are pure and pinned; do not read them as
working OS/GPU/LSP wiring:

- Windows and desktop OS state: `src/window/multi_window.rs` (REQ-566, create/close/re-parent/focus graph, no OS window),
  `src/window/cross_window_dnd.rs` (REQ-569, typed cross-window DnD session, no native drag image or clipboard),
  `src/window/dynamic_tray.rs` (REQ-570, tray spec and diff, host applies it to the native tray),
  `src/infra/os_feature_matrix.rs` (REQ-556, per-OS support table and safe fallbacks, host applies the fallback).
- Accessibility and input: `src/a11y_bridge.rs` (REQ-567, announcement policy, host maps it to AccessKit/DOM/AT),
  `src/runtime_input_bridge.rs` (REQ-555, deterministic adapter from pure input/undo/motion models to `AmeRuntime`).
- GPU/protocol measurement and language tooling: `src/render/gpu_profile.rs` (REQ-568, aggregates host-supplied GPU timestamp ticks, no query setup),
  `src/lsp_features.rs` (+ `lsp_features_more.rs`, REQ-572, completion/rename/incremental-sync semantics, no LSP transport).

The existing caveat still holds: even where a module records a Vello scene (b),
the final scene is submitted whole. Dirty-region GPU presentation (a) and real
GPU timestamp queries (c) remain decision logic only.

## Public Module Surface Classification (#589)

First non-breaking pass classifying the 164 `pub mod` exports in `src/lib.rs`. The 30 internal/utility/domain-specific modules carry `#[doc(hidden)]` so docs.rs focuses on the GUI framework surface without breaking downstream callers.

| Category | Count | Strategy | Modules |
| --- | ---: | --- | --- |
| Core UI API | 26 | Stable public surface | `app`, `asset`, `command`, `design_defaults`, `design_theme`, `design_tokens`, `docking`, `event`, `form`, `form_validation`, `input_shortcut`, `lang`, `lazy_list`, `navigation`, `popover`, `search`, `selection`, `state`, `table_reorder`, `task`, `theme`, `undo`, `view`, `widget_markers`, `widgets`, `workspace` |
| Embedding / host protocol | 27 | Public host/platform surface | `a11y_bridge`, `clipboard`, `core`, `cross_window_dnd`, `csd_window`, `deep_link`, `dynamic_tray`, `global_hotkey`, `haptics`, `host_contract`, `ime_bridge`, `locale_negotiation`, `mobile_ui`, `multi_window`, `native_embed`, `notification`, `os_feature_matrix`, `outbound_drag`, `overlay_passthrough`, `platform`, `platform_io`, `resident_lifecycle`, `runtime_input_bridge`, `tear_off`, `wasm_runner`, `wasm_time`, `window_lifecycle` |
| Graphics / text / layout primitives | 62 | Public primitives (sub-crate split candidates) | `alpha_mask`, `anim_foundation`, `animated_text`, `atlas_packer`, `bezier_path`, `bidi_selection`, `blue_noise`, `camera_2d`, `canvas`, `canvas_basis`, `caret_scroll`, `chart_scale`, `compute_fx`, `dirty_region`, `drag_release_spring`, `external_texture`, `fill_available`, `fluid_reflow`, `font`, `frame_animation_bridge`, `frosted_panel`, `gesture_scrub`, `grid_named`, `hdr_integration`, `hero_transition`, `icons`, `image`, `ink_canvas`, `input_consistency`, `interaction_feedback`, `layout`, `layout_direction_bridge`, `level_meter`, `liquid_glass`, `lottie`, `metaball`, `micro_interaction`, `numeric_control`, `offscreen_cache`, `page_transition`, `path_morph`, `perspective`, `ping_pong`, `popover_morph`, `render_memory`, `retained_tree`, `rich_text_html`, `rtl_layout`, `scroll_driven`, `sdf`, `shader_effect`, `shaping_cache`, `spatial_grid`, `styled_text`, `svg`, `tabular_align`, `text_engine`, `tile_cache`, `transition`, `variable_virtual`, `vector_pdf`, `virtual_grid` |
| Tooling / testing / diagnostics | 19 | Public tooling/test surface | `dsl_modules`, `dsl_runtime_parity`, `feature_presets`, `gpu_profile`, `hot_reload`, `inspect_hud`, `layout_quality`, `lsp_features`, `lsp_server`, `quality_gate`, `record_scenario`, `semantic_export`, `snapshot_policy`, `telemetry`, `testing`, `visual_gate`, `visual_regression`, `wgsl_check`, `wgsl_noise` |
| Internal / utility / domain-specific | 30 | `#[doc(hidden)]` (non-breaking first pass) | `audio_dsp`, `audio_viz`, `backup`, `cap_policy`, `crash_recovery`, `crdt_text`, `delta_patch`, `diff_update`, `expression_eval`, `filer_interactions`, `filer_model`, `filer_thumbnails`, `fuzzy_palette`, `graph_editor`, `graph_layout`, `incremental_lower`, `markdown_lite`, `memory_budget`, `midi_clock`, `net_image`, `net_image_view`, `persist`, `pkg_manager`, `rle_codec`, `router`, `slotted_component`, `state_snapshot`, `syntax_highlight`, `timeline_tracks`, `timer_wheel` |

## Source layout: domain modules (#3110)

The crate root (`src/lib.rs`) keeps every public module path stable. Modules are declared inside domain directories and re-exported from the crate root, so `ame_ui::<module>::…` and `crate::<module>::…` keep resolving:

- `src/render/` — pure render/GPU slices (`alpha_mask`, `atlas_packer`, `bezier_path`, `blue_noise`, `compute_fx`, `sdf`, `shader_effect`, `wgsl_noise`, `wgsl_check`, `offscreen_cache`/`offscreen_render`, `render_memory`, `tile_cache`, `dirty_region`, `hdr_integration`, `liquid_glass`, `metaball`, `path_morph`, `perspective`, `ping_pong`, `shaping_cache`, `vector_pdf`, `parley_raster`, `external_texture`, `gpu_profile`, `camera_2d`).
- `src/audio/` — `audio_dsp`, `audio_viz`, `level_meter`, `midi_clock`.
- `src/infra/` — shared infrastructure (`atomic_file`, `backup`, `crash_recovery`, `async_guard`, `cap_policy`, `memory_budget`, `telemetry`, `persist`, `snapshot_policy`, `pkg_manager`, `feature_presets`, `host_contract`, `os_feature_matrix`).
- `src/window/` — window/desktop state (`csd_window`, `window_lifecycle`, `workspace`, `deep_link`, `multi_window`, `cross_window_dnd`, `dynamic_tray`, `global_hotkey`, `haptics`, `auto_hide`, `clipboard`, `notification`, `outbound_drag`, `overlay_passthrough`, `overlay_transition`, `resident_lifecycle`, `system_appearance`, `tear_off`).

- `src/app/` — `canvas/` (`mod.rs` core canvas context, `cursor.rs`, `dispatch.rs`, `events.rs`, `gpu.rs`, `text.rs`, `vector_text.rs`) and `window_manager/` (`mod.rs`, `commands.rs`, `platform.rs`); `src/app.rs` re-exports the same public items.
- `src/web/` — `wasm_runner/` (`mod.rs` browser host, `web.rs`, `gpu.rs`), plus `dom_event_map`, `web_host_bridge`, and `wasm_time`.

### `src/window/` vs `src/platform/` ownership (#3288 prep)

`src/window/` holds host-facing, in-process window/desktop state that a host
drives from its event loop; `src/platform/` holds the OS-specific contract and
bridge types that are candidates for the `ameui-platform` crate split (#3288).
The four overlapping concepts split as follows:

| Concept | `src/window/` (host-facing state) | `src/platform/` (OS contract / bridge) |
| --- | --- | --- |
| Clipboard | `window::clipboard` — `Clipboard` text-clipboard wrapper over `arboard` (feature `clipboard`) | `platform::{rich_clipboard, clipboard_listener}` — rich payload validation and change-listener policy |
| Haptics | `window::haptics` — queued `HapticKind` events emitted by runtime interactions for hosts to map | `platform::haptics` (`src/platform/mobile/haptics.rs`) — mobile impact-style contract (`UIImpactFeedbackGenerator` / `performHapticFeedback`) |
| Notification | `window::notification` — in-app toast queue (priority, visibility limit, dedupe) | `platform::{local_notification, push_notifications, app_badge, share_sheet}` — OS notification/channel and badge contracts |
| System appearance | `window::system_appearance` — pure parser/resolver for portal settings, `XDG_CURRENT_DESKTOP`, `/etc/os-release` | `platform::system_accent` — OS accent-colour contract |

Module-level pins live next to their module as `<module>/tests.rs` (or `<module>_tests.rs` inside the domain directory) instead of loose `*_tests.rs` files at the crate root. The remaining crate-root modules (views, layout, DSL/lang, widgets, theme, canvas, form, etc.) stay where they are in this first pass; moving them follows the same pattern.
