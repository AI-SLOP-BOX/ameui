//! Ame UI's platform and rendering foundation.

pub mod audio;
pub mod infra;
pub mod render;
pub mod window;
pub mod web;
pub use web::{web_host_bridge, wasm_time};
#[doc(hidden)]
pub mod unstable;
#[allow(unused_imports)]
pub(crate) use unstable::popover;
#[allow(unused_imports)]
pub(crate) use unstable::spatial_grid;
#[allow(unused_imports)]
pub(crate) use unstable::text_engine;

// REQ-567 pure OS screen-reader bridge: role/name/value nodes plus a live
// policy and a coalescing `announce` decision that stops identical repeats
// from being re-announced. No native a11y/OS wiring here.
#[doc(hidden)]
pub mod a11y_bridge;
// REQ-457: text-decoration descriptors and shared paint math. Declared at the
// crate root so the pure CPU path and the GPU decoration pass share one type.
#[path = "widgets/render/text_decoration.rs"]
pub(crate) mod text_decoration;
#[path = "text_style.rs"]
pub(crate) mod text_style;
// REQ-443 pure rectangular gradient alpha-mask profile (edges/fade -> per-pixel
// alpha). The renderer adapter lives in widgets/render/mask_apply.rs.
pub use render::alpha_mask;
// REQ-538 unified animation foundation: one duration/easing config shared by
// hover/press/select/focus, reduced-motion policy that jumps to target while
// keeping state distinguishable, and velocity-preserving retarget continuity.
// Pure core + pins today; event/paint/DSL wiring pending.
pub(crate) use unstable::anim_foundation;
// REQ-438 pure numeric-roll + per-character stagger timing slices. Renderer,
// font-feature and DSL wiring is still pending; tests consume the schedules.
pub mod animated_text;
pub mod app;
pub mod asset;
pub(crate) use infra::async_guard;
pub use infra::backup;
pub use window::auto_hide;
// REQ-444 pure deterministic ordered/blue-noise dither matrix + channel helper.
// The renderer-side gradient-buffer adapter lives in widgets/render/dither.rs;
// gradient paint call sites stay opt-in (strength 0 is an exact identity).
pub use render::blue_noise;
pub(crate) use unstable::bottom_sheet;
// REQ-055/REQ-049〜057 residual: pure logical<->visual BiDi caret boundary map
// and selection fold/caret positions for mixed-direction runs. No widget/paint
// wiring here; hosts feed shaped runs in and map their boundaries through it.
pub mod canvas;
// REQ-542 pure editing-canvas foundation: linear/log/time/beat coordinate
// spaces, anchor-preserving zoom/pan, screen<->value round-trips, visible-range
// item culling, screen-space hit testing and a synchronized ruler. No paint /
// widget / `.ame` wiring; the pure API and its pins are consumed today.
#[doc(hidden)]
pub mod canvas_basis;
// REQ-573 pure caret-blink + scroll-anchor foundation: a stateless, clock-driven
// blink phase (period/duty) and a key-based row anchor that preserves the
// viewport top across insertions above it. No winit/ScrollView/paint wiring;
// only the pure API and its pins are consumed today.
#[doc(hidden)]
pub(crate) use unstable::caret_scroll;
// REQ-239 pure generic chart-scale foundation: linear/log/time/category axis
// semantics, 1/2/5 "nice" ticks, value<->normalized round-trips and multi-series
// bounds. No paint / widget / `.ame` wiring; hosts feed values in and read
// normalized positions and tick values back out.
#[doc(hidden)]
// REQ-172..184 pure DSL foundation: canonical module paths + import graph with
// cycle rejection, typed composite component args with defaults, action
// signatures/control descriptors and text templates with escaped delimiters.
// No `.ame` parser/build wiring; only the pure API and its pins are consumed.
pub(crate) use unstable::dsl_modules;
// REQ-560 pure parity model: maps the `.ame` FocusScope / Transformable /
// Tooltip wrapper declarations onto the view-tree capabilities their lowering
// emits, with a read-only query over `ViewTree`. Marker lowering uses the
// constants from this module.
pub mod dsl_runtime_parity;
// REQ-570 pure dynamic-tray model: declarative TraySpec/TrayItem, an exact
// TrayDiff (added/removed/changed + icon/tooltip/visibility), and an idempotent
// sync. No .ame parser or real OS tray wiring here; hosts apply the diff.
pub use window::dynamic_tray;
// REQ-545: generic typed-port graph model with connect validation.
#[doc(hidden)]
// REQ-500 centralized default safety caps for untrusted input (paste length,
// ForEach expansion, SVG raster dimensions). Pure helpers + pinned defaults.
pub use infra::cap_policy;
pub use window::clipboard;
// REQ-515 pure crash recovery screen model: actions + diagnostic log + backup
// restore reference. `select_restore_target` is currently exercised by this
// module's own pins; it is not yet called from `backup.rs` / app startup.
pub use infra::crash_recovery;
// REQ-569 pure cross-window Ame-to-Ame drag-and-drop core: typed payload,
// drag ghost, target switching and one cancel/commit path that restores the
// source snapshot on every non-delivery. No OS/winit/paint wiring; hosts drive
// the pure API and its discriminating pins today.
pub use window::cross_window_dnd;
// REQ-529 pure CSD window model: drag-area hit regions whose left press yields a
// DragIntent (window drag / control / none), plus a validated
// corner-radius/shadow spec with the rounded-corner cutout folded into hit
// testing. No winit / Wayland / Vello paint or `.ame` DSL wiring here.
pub use window::csd_window;
// REQ-361 algorithm slice lives under src/core/color.rs; registered here so
// only lib.rs needs touching for module wiring (GPU call sites come later).
#[path = "core/color.rs"]
pub(crate) mod color;
// REQ-447 pure OKLCH palette harmony + scrollbar fade policy live under
// src/core/oklch.rs; exposed publicly so hosts can call `harmonize`/`contrast_ratio`
// (theme and ScrollView paint wiring is still pending).
pub mod command;
pub mod core;
// REQ-510 pure single-instance + deep-link IPC: URL scheme validation/payload
// parsing and a mock first/second-launch broker that forwards the URL event to
// the primary handler without starting a second process. Real OS IPC and
// window-fronting wiring are pending.
pub use window::deep_link;
// Raycast-grade visual theme presets: one declarative `DesignTheme` folds a
// dark translucent palette, radii, shadow, glass blur and density into a fully
// sanitized, serializable token set. Pure slice: no paint/View/DSL wiring.
pub(crate) use unstable::design_defaults;
pub mod design_theme;
// REQ-574 pure reusable design tokens + general property transitions: named
// Color/f32 tokens with live inheritance/alias resolution and time-based
// interpolation of colour, number and per-corner radius (not just opacity).
// No widget / paint / `.ame` wiring; the pure API and its pins are consumed today.
pub(crate) use unstable::design_tokens;
// REQ-565 pure dirty-region partial-presentation policy: coalesced rectangles of
// pixels changed between frames, so only touched areas are resubmitted. No GPU /
// surface / texture wiring here; the pure API and its pins are consumed today.
pub use render::dirty_region;
// REQ-231/232 pure dependency-aware invalidation, search debounce and stable-key
// list diff primitives. Hosts feed in dependency maps / key sequences; no
// ViewTree, lowering or timer wiring here (see module docs).
#[doc(hidden)]
pub(crate) use unstable::diff_update;
pub mod docking;
// REQ-385: DOM event mapping is consumed by the wasm browser runner; on native
// targets only its unit tests exercise it, so silence dead_code there.
#[cfg_attr(not(target_arch = "wasm32"), allow(unused_imports))]
pub(crate) use web::dom_event_map;
pub(crate) mod drag_machine;
// REQ-259 pure underdamped spring for the GPU drag-release stretch: release
// velocity seeds the motion, which overshoots the rest target and settles.
// Host event / paint / DSL wiring is still pending; tests consume this slice.
pub(crate) use unstable::deck_switcher;
pub mod event;
pub(crate) mod exit_retention_machine;
pub(crate) use unstable::input_shortcut;
// REQ-505 pure modular Cargo feature/preset resolver + dependency-delta estimate.
// The Cargo.toml features are declared with empty activation today (no module
// is gated yet); the resolver pins the intended feature/dependency partition.
pub use infra::feature_presets;
// REQ-532 pure filer interactions: right-click context menu placed at pointer
// coords with edge flip/clamp, a semi-transparent drag ghost with a count badge,
// and a scroll-driven sticky backdrop-blur header policy. No View/event/paint or
// `.ame` wiring here; only the pure API and its discriminating pins are present.
#[doc(hidden)]
#[doc(hidden)]
pub mod filer_model;
#[doc(hidden)]
pub mod filer_thumbnails;
// REQ-541 pure fill-available/flex sizing: parent-leftover distribution with
// min/max bounds and priority, plus a fixed-header + scroll boundary model.
// Taffy / View / `.ame` DSL wiring is still pending; only the pure API and its
// resize / DPI pins are consumed today.
// REQ-360 pure fluid-text-reflow slice: stable (run, index, text) cluster
// identity + key-based old->new matching + interpolated paint positions. The
// paint pass / layout-clock wiring is pending; only the pure API and its pins
// are consumed today.
pub mod fluid_reflow;
// REQ-561 pure frame-sampling bridge: a caller-supplied millisecond clock turns
// NumberRoll / PressScale / ScrollProgress specs into concrete painted values.
// Renderer/Vello paint wiring is pending; the measurement pin consumes it today.
pub mod feel_modifiers;
pub mod font;
pub mod form;
pub(crate) use unstable::form_validation;
pub mod frame_animation_bridge;
// REQ-514 declarative input validation: pure rule engine + linked error text.
// Runtime submit-guard API lives in `lang::ame_runtime::form_guard`; `.ame`
// source-level `validate:` declarations are still pending (see module docs).
// REQ-539 theme-aware frosted-glass Surface: one unified config folds blur +
// translucent fill + radius + border + highlight into a single surface spec,
// with a readable opaque fallback on paths without blur/translucency. Pure
// slice; Vello paint / `View` variant / `.ame` DSL wiring is still pending.
pub mod frosted_panel;
// REQ-435 pure interactive gesture scrubbing: 1:1 drag-distance -> progress map
// + threshold/velocity release decision (`ScrubState`). Widget/event/spring
// wiring is pending; the pure mapping and decision are consumed by the pins.
pub(crate) use unstable::gesture_scrub;
// REQ-518 pure global-hotkey matcher + minimal-build budget guard. No real OS
// hotkey registration or measurement is performed here; hosts feed OS callbacks
// and CI measurements into the pure APIs (only tests exercise them today).
pub use window::global_hotkey;
// REQ-568 pure GPU timestamp profiling: raw per-pass timings in a frame-metrics
// aggregate (total/worst/over-budget) with a budget guard and pins. No real
// wgpu query pool or renderer wiring here; hosts feed raw ticks in.
pub use render::gpu_profile;
// REQ-563 pure named-grid placement: named row/col tracks build named areas
// that may span several cells, widgets are assigned to areas by name, and
// `resolve_bounds` recomputes pixel rects for any viewport so the assignment
// survives a resize. No `.ame` parser / View / paint wiring here; only the pure
// API and its pins are consumed today.
pub(crate) use unstable::grid_named;
pub use window::haptics;
// REQ-363 pure hero/matched-element transition: shared-id source/destination
// matching, one lift of the subtree into a flight layer, continuous rect/radius/
// colour interpolation across clip/z-order and atomic ownership handoff with
// cancel/reverse. Paint / hit-test / a11y wiring is pending; only the pure API
// and its pins are consumed today.
pub(crate) use unstable::hero_transition;
// REQ-361 pure HDR/EDR wide-range color slice: linear `HdrColor`, monotonic
// finite-safe `ToneMapper`, local glow/bloom accumulation, cursor-driven
// specular highlight and an `HdrSupport` SDR fallback. GPU surface
// negotiation / compositing and real-device color management are pending.
// REQ-553 pure HDR/color-management integration: `CompositeProfile` folds
// HdrSupport + semantic palette mode into `resolve_palette` (wide-range on HDR,
// valid tone-mapped SDR fallback otherwise) and `composite_frame` delegates the
// composite path to hdr.rs. No GPU/widget/DSL wiring here.
pub use render::hdr_integration;
// REQ-219〜230 pure host-contract model: version-window negotiation plus
// capability flags (baseline v3 -> docking v10) with explicit rejection
// reasons. No JSON Lines / OS wiring here; live host verification remains.
pub use infra::host_contract;
// REQ-448 pure spacing/frame-timing HUD metadata builder. Inspector/CLI wiring
// consumes this module; metadata is absent unless inspect mode is enabled.
pub mod inspect_hud;
// REQ-501 state-preserving hot reload: pure keep/reset transfer policy plus an
// `AmeRuntime::reload_preserving_state` swap API (bindings carry active tabs,
// scroll offsets and in-progress text across a recompile). The pure policy and
// the method are pinned here; no host file-watch path calls the method yet.
pub mod hot_reload;
pub(crate) mod hover_machine;
pub mod icons;
pub(crate) use unstable::image;
// REQ-511 pure Web-wasm32 × desktop IME bridge: compositionstart/update/end ->
// committed text + caret, finite-safe candidate rect from caret geometry.
// DOM/JS and desktop host wiring is still pending; the pure core + its pins
// are consumed here today.
pub mod ime_bridge;
pub(crate) mod ime_composition_machine;
// REQ-205〜218 pure incremental lowering: dependency-driven rebuild planning
// (only dependent view subtrees; unrelated changes yield an empty plan) plus
// an LCS-minimal, ordered edit script for applying view-tree diffs. No view /
// renderer / I/O wiring here; hosts feed recorded deps and binding deltas in.
#[doc(hidden)]
// REQ-519 pure GoodNotes-style ink canvas: stable-id vector strokes, continuous
// input with duplicate-sample coalescing, anchor-preserving infinite zoom/pan,
// resident-page virtualization and cross-page undo/redo. No pointer/paint/DSL
// wiring here; hosts feed events into the pure model and pin its fingerprint.
pub mod ink_canvas;
// REQ-550 pure input-consistency slice: captured drag begin/update/commit/cancel
// (Escape / outside-window cancel), typed cross-window D&D payloads, modifier
// fine-tune policy and one-undo-per-drag snapshots that preserve selection and
// scroll. No winit event/paint/ghost wiring here; hosts feed OS callbacks in.
pub(crate) use unstable::input_consistency;
// REQ-555 pure host adapter: connects DragUndoManager / UnifiedMotion /
// key_sequence to AmeRuntime binding writes and action dispatch. Returns an
// explicit RuntimeEffect log; AmeRuntime internals are untouched.
// REQ-530 pure interaction feedback: hover wash (white @ 0.04), press scale
// (0.96) and a caller-clock-driven selection-highlight pill that follows its
// target through a ~0.08 s critically damped spring. No View/event/paint wiring;
// only the pure API and its exact-value + settling pins are consumed today.
pub(crate) mod interaction_fsm;
pub mod lang;
pub mod layout;
// REQ-557 pure layout-direction bridge: binds rtl_layout direction to painted
// Rect bounds for physical edges/alignment/hit-test, reuses magnetic_snap for
// snapping a dragged point into an element's edge in the same space, and picks
// the physical edge for the theme-aware scrollbar. No View/paint wiring here.
pub(crate) use unstable::layout_direction_bridge;
pub mod lazy_list;
// REQ-561: pure visual-balance diagnostics (edge hugging, empty space,
// off-centre controls) consumed by headless measurement and `amec measure`.
pub mod layout_quality;
// REQ-543 pure generic level meter: multi-channel state (level/peak/hold/
// overload), scale ticks, orientation and a layout-invariant `geometry()` so a
// value update is paint-only. No Vello paint, `View` variant or `.ame` DSL.
pub use audio::level_meter;
// REQ-364 pure SDF liquid glass: normal-driven backdrop refraction with
// chromatic aberration and a bezel/roughness profile. GPU texture sampling,
// the refraction pass and DSL/Vello wiring remain pending in the renderer.
pub use render::liquid_glass;
// REQ-439 opt-in lightweight vector-animation core: minimal Lottie JSON parse
// + linear keyframe interpolation for position/opacity/scale/colour, with frame
// clamping. No Vello paint, `View` variant or `.ame` DSL wiring yet.
pub(crate) use unstable::lottie;
// REQ-571 pure locale negotiation: canonical `Locale` parsing (BCP-47 + OS
// spellings), Accept-Language quality ordering, exact/prefix/default
// negotiation, OS-candidate discovery and live catalog re-resolution on switch.
// No env/OS/.ame/View wiring here; hosts feed values into the pure APIs.
pub(crate) use unstable::locale_negotiation;
// REQ-572 pure LSP feature slice: context-aware completion candidates,
// whole-reference rename plans and versioned incremental document sync. No
// JSON-RPC / capability / transport wiring here; hosts feed positions and
// change events into these pure APIs (the `amec-lsp` binary is untouched).
pub(crate) use unstable::lsp_features;
pub mod lsp_server;
// REQ-430 pure interactive micro-interaction math: eased press-scale transform
// + pointer-as-light-source glow (2-D distance + radial falloff, finite-safe).
// Modifier DSL / event / paint wiring is pending; the pins consume this today.
pub mod micro_interaction;
// REQ-507 pure byte-budget LRU shared by the raster/SVG caches.
pub use infra::memory_budget;
// REQ-455 opt-in rubber/morphing metaball container: inverse-square scalar
// field + iso-contour grid classification + 4-connected region counting. Pure
// algorithm slice; widget/renderer/DSL wiring and GPU smooth union pending.
pub use render::metaball;
// REQ-516 opt-in network-image loader: pure mock-fetch + two-tier LRU cache
// with placeholder/ready state and request cancellation. No real network.
// REQ-566 pure multi-window graph: stable ids, Normal/Modal/Popup kinds and
// create/close(cascade)/reparent(cycle-rejecting)/focus with modal owner-block
// and focus restoration. No winit/OS window, `.ame` DSL or paint wiring here;
// only the pure graph and its discriminating pins are consumed today.
pub use window::multi_window;
pub mod navigation;
#[doc(hidden)]
pub(crate) use unstable::net_image;
// REQ-558 View-facing projection of net_image loader states: placeholder /
// loading / ready / failed+retry with a pure bridge and transition pins. No
// real View variant, Vello paint or DSL wiring here yet.
#[doc(hidden)]
// REQ-544 pure shared numeric value model (linear/log/curve scales, units,
// precision, format/parse, fine-tune/reset). Widget/DSL wiring is pending;
// only the pure API and its pins are consumed today.
pub use window::notification;
pub(crate) use unstable::numeric_control;
pub mod nudge;
// REQ-386 pure GPU offscreen-cache composition policy for immutable subtrees:
// stable SubtreeKey fingerprints, a byte-capped LRU OffscreenCache with
// frame-based recency and hit/miss stats, and prefix invalidation. No wgpu /
// render-to-texture wiring here; only this pure policy and its pins exist today.
pub use render::offscreen_cache;
// REQ-504 pure outbound native file drag: file-path -> `text/uri-list` drag
// plan builder + host-facing backend trait with a recording mock. No OS calls.
// REQ-556 pure OS feature-support matrix: per-OS capability table (Linux menu
// gap, dynamic tray, deep links), named gap diagnostics and state-preserving
// fallbacks. No real menu/tray/URL-scheme OS wiring here.
pub use ameui_color::{color_quantize, color_wheel, hdr, oklch};
pub use ameui_motion::{
    easing_curves, motion, physics_2d, spring_retarget, spring_solver, tactile,
};
pub use ameui_resident as resident_bridge;
pub use infra::os_feature_matrix;
pub use window::outbound_drag;
pub use window::overlay_passthrough;
pub use window::overlay_transition;
// REQ-433 opt-in 3-D perspective math: perspective projection matrix, quad ->
// trapezoid corners and projective-inverse hit testing. Pure slice; Vello paint,
// widget/DSL and event wiring are pending. Registered here so only lib.rs needs
// touching for module wiring (tests consume the API today).
pub use render::perspective;
// REQ-431 pure context-preserving page/modal transition state machine. Both the
// outgoing and incoming pages stay active while progress is below 1.0; on
// completion only the target remains. View/render/DSL wiring is pending.
// REQ-432 pure vector-path morphing & TrimPath profile: arc-length resampling,
// point-wise linear interpolation and trim-window length computation. Vello
// path/paint and `.ame` DSL wiring is pending; tests consume the pure slice.
pub use render::path_morph;
// REQ-509 declarative state persistence: pure key/value store trait, in-memory
// mock store, safe corrupt->default restore policy and `persist(...)` DSL parse.
pub use infra::persist;
// REQ-434 pure two-slot ping-pong buffer state machine + finite-safe feedback
// accumulation. No GPU texture / `prev_frame` uniform / DSL wiring here; the
// index alternation and cross-frame feedback are pinned by the module's tests.
pub use render::ping_pong;
pub mod platform;
// REQ-559: pure, deterministic recording scenario model.
pub mod record_scenario;
// REQ-436 pure Dynamic-Island-style anchored-popover morph: five-component
// rect lerp (x/y/w/h/radius), eased/spring progress and expand/collapse state.
// View / paint / DSL wiring is pending; tests consume the pure slice today.
// REQ-502: shared async handshake for file pickers + clipboard on desktop/wasm.
// REQ-540 pure generic popover core: viewport edge flip/clamp placement
// (`place_popover`), dismissal reasons and a focus-restore `PopoverSession`.
// Real View/event/paint wiring and the open/close animation are pending; the
// pure API and its pins are consumed today.
pub(crate) mod press_machine;
// REQ-576 pure continuous-quality gate: a fuzz-target registry, a coverage
// baseline (percentage-point tolerance) and a hardware-bench regression check,
// folded into one pass/fail GateDecision. No fuzzer/coverage/bench/CI runner is
// invoked here; hosts feed numbers in. See docs/quality-gate.md for CI wiring.
pub mod quality_gate;
// REQ-507 renderer host API: inactive notification drops offscreen buffers.
pub use render::render_memory;
// REQ-517 pure tray-resident lifecycle: Active/Standby state machine + mock
// surface/texture/ViewTree-cache registry that really drops handles on standby
// and rebuilds an equivalent scene on show. No real winit/wgpu wiring yet.
pub use window::resident_lifecycle;
pub mod retained_tree;
// REQ-549 pure direction-adaptive layout: logical->physical edge resolution,
// arrow-key delta mirroring and direction-neutral icon pinning. Container,
// event-dispatch, scroll and paint wiring is pending; tests consume the pure API.
pub(crate) use unstable::rtl_layout;
// REQ-362 pure signed-distance-field shape booleans: circle/box primitives,
// union/subtract/intersect + polynomial smooth union, normals and AA coverage,
// and transform/clip composition. No GPU texture / WGSL paint / widget / DSL
// wiring; the CPU reference field and its discriminating pins are consumed here.
pub use render::sdf;
pub(crate) use unstable::search;
// REQ-019 pure shaping-cache slice: hashed `ShapeKey`, bounded LRU with
// hit/miss stats and a deterministic prewarm order. No renderer/GPU/async
// wiring here; hosts feed it their own shaped values.
pub use render::shaping_cache;
// REQ-428 pure scroll-driven animation slice: normalized ScrollView offset
// progress (ScrollProgress) + eased/clamped derived value (DrivenValue).
// The `.ame`/View modifier, ScrollView offset plumbing and paint binding are
// pending; only the pure API and its pins are consumed today.
pub mod scroll_driven;
pub(crate) use unstable::selection;
pub(crate) mod selection_machine;
// REQ-468 pure structured semantic-tree exporter; registered here so only
// lib.rs needs touching for module wiring (host `semantic_tree()` API / CLI
// option wiring is pending; tests consume the pure exporter today).
pub mod semantic_export;
// REQ-427 declarative custom WGSL shader spec + uniform bindings, lowered into
// a renderer-facing node with source/uniform names preserved. Pure slice: the
// `.ame` shader declaration, `View::ShaderEffect` variant and GPU paint pass
// are still pending (see module docs).
pub use render::shader_effect;
// REQ-461 two-stroke shortcut sequence matcher; registered here so only lib.rs
// needs touching for module wiring (key-dispatch / event_dispatch wiring and
// focus-scope gating pending; tests consume the pure matcher today).
pub(crate) mod shortcut_sequence;
// REQ-461 focus-scope-specific, time-bounded two-stroke matcher. Wired into
// `core::window::event_keys` key dispatch; the tests pin timeout, scope
// filtering and wrong-second-key cancellation.
pub(crate) mod key_sequence;
// REQ-547 pure reusable composite components with named required/optional
// slots: declaration, caller supply/validation, and resolve() that exposes the
// supplied content + a11y names to the caller. No `.ame` parser/DSL wiring; only
// the pure API and its pins are consumed today.
#[doc(hidden)]
pub(crate) use unstable::slotted_component;
// REQ-551 pure stable-snapshot identity + performance report: deterministic
// digests over scene parameters, digest diff helpers and a serializable
// frame-time/cache-hit record with budget checks. No real GPU capture or OS
// measurement here; hosts feed scene params and their own timings in.
pub use infra::snapshot_policy;
// REQ-426 velocity-preserving interruption for physical springs: a pure
// damped-spring state whose `retarget(target, stiffness, damping)` keeps the
// current velocity across an interruption. No view/layout wiring yet.
pub mod state;
pub mod svg;
pub use window::system_appearance;
pub(crate) use unstable::table_reorder;
// REQ-531 pure tabular-figures + cap-height vertical-centering slice: digit-width
// normalization / column format (`TabularText`) and metric-derived cap band +
// baseline delta (`VerticalAlign`). No renderer / font-backend / `.ame` wiring;
// hosts feed advances and metrics in, and the pins guard equal digit widths and
// aligned baselines today.
pub mod tabular_align;
pub mod task;
pub mod testing;
// REQ-506 pure single-backend text-shaping selection + deterministic mixed
// CJK/Latin runs/positions. Real dependency removal and renderer rewiring are
// still pending; only this pure profile and its pins are consumed today.
pub(crate) use render::parley_raster;
pub(crate) mod text_measure_gate;
pub mod theme;
// REQ-526 pure visible-range thumbnail cancellation decision helper. Applying
// it to real decode jobs is pending (AssetDecodePool has no cancel API).
pub(crate) mod thumbnail_scope;
// REQ-429 pure multi-phase enter/hold/exit transition timeline + stagger
// scheduler; the `.ame` DSL nodes and paint binding are pending, so only the
// pure API and its pins are consumed today.
pub(crate) use unstable::transition;
// REQ-526 pure type-ahead buffer + first-prefix-match helper; wired into
// selection keyboard dispatch by `widgets::focus::type_ahead`.
pub(crate) mod type_ahead;
// Atomic file replacement shared by state persistence and CLI tooling.
pub use infra::atomic_file;
pub mod undo;
// REQ-462 drag/scrub undo coalescing policy slice; registered here so only
// lib.rs needs touching for module wiring (undo-runtime/Slider wiring pending).
pub(crate) mod undo_coalesce;
// REQ-564 pure variable-height virtualization slice: stable-key `HeightCache`,
// visible-range-only `visible_rows` and `anchor_preservation` for scroll
// anchoring. No widget/paint/GPU/scroll-view/`.ame` wiring; hosts drive the pure
// API and its discriminating pins today.
// REQ-575 pure image/asset visual-regression foundation: stable case identity
// (name/size/theme digest) plus a tolerance-gated CPU RGBA comparison that
// reports changed pixels, max channel delta and a bounding box. No GPU capture,
// PNG baseline I/O or renderer wiring here; hosts feed RGBA bytes in.
pub mod view;
// Pure, deterministic design-quality gate: measures spacing-grid discipline,
// type hierarchy, accent restraint and real WCAG contrast over the resolved
// design-theme tokens. No paint/screenshot/clock/IO; hosts score their own UI.
pub mod visual_gate;
pub mod visual_regression;
#[cfg(target_arch = "wasm32")]
#[cfg(target_arch = "wasm32")]
pub use web::wasm_runner;
#[path = "testing/web_host_test.rs"]
#[cfg(test)]
mod web_host_test;
// REQ-427 check-time diagnostic slice: pure WGSL source validation for `.ame`
// shader declarations. Registered here so only lib.rs needs touching for module
// wiring (DSL declaration / `amec check` diagnostic wiring pending; the pure
// validator is consumed by the tests today).
pub use render::wgsl_check;
// REQ-453 opt-in WGSL procedural noise library: catalog + source emitter + CPU
// reference math. Pure slice; shader-declaration / feature-gate / GPU wiring is
// pending. Registered here so only lib.rs needs touching for module wiring.
pub use render::wgsl_noise;
// REQ-546 pure named-workspace save/restore: placements clamped into a new
// viewport after resolution/monitor changes, optional narrow-screen tabification
// and hidden-tab state preservation. No DockSpace/View/event/persistence wiring
// yet; only this pure API and its pins are consumed today.
pub mod widget_markers;
pub mod widgets;
pub use window::workspace;
// REQ-548 pure OS window/notification lifecycle: stable window ids with
// parent/child reparenting + focus/close cleanup, notification-action -> typed
// event mapping, a permission-denied in-app fallback that keeps the action, and
// declarative tray-state sync. No real OS window/notification/tray calls here.
pub use audio::audio_dsp;
pub use audio::audio_viz;
pub use render::atlas_packer;
pub use render::bezier_path;
pub use render::camera_2d;
pub use render::compute_fx;
#[doc(hidden)]
pub(crate) use unstable::crdt_text;
#[doc(hidden)]
pub(crate) use unstable::delta_patch;
#[doc(hidden)]
pub(crate) use unstable::expression_eval;
pub use render::external_texture;
#[doc(hidden)]
pub(crate) use unstable::fuzzy_palette;
#[doc(hidden)]
pub(crate) use unstable::graph_layout;
#[doc(hidden)]
pub(crate) use unstable::markdown_lite;
pub use audio::midi_clock;
pub use infra::pkg_manager;
#[doc(hidden)]
pub(crate) use unstable::rle_codec;
#[doc(hidden)]
#[doc(hidden)]
#[doc(hidden)]
pub(crate) use unstable::syntax_highlight;
pub use infra::telemetry;
pub use render::tile_cache;
pub use window::tear_off;
#[doc(hidden)]
pub(crate) use unstable::timeline_tracks;
#[doc(hidden)]
pub(crate) use unstable::timer_wheel;
pub use render::vector_pdf;
pub use window::window_lifecycle;

pub use ::image::RgbaImage;
pub use app::{
    AppEventSender, CacheMetrics, CanvasAccessibilityAction, CanvasAccessibilityItem, CanvasBounds,
    CanvasCaret, CanvasContext, CanvasGestureEvent, CanvasGestureKind, CanvasImeEvent,
    CanvasItemRole, CanvasKeyEvent, CanvasPointerEvent, CanvasPointerKind, CanvasPointerPhase,
    CanvasPointerSample, CanvasScrollEvent, CanvasTextAlign, CanvasTextStyle, CanvasTextVAlign,
    CanvasTexture, ChildViewBounds, EmbeddedChildView, FrameMetrics, NativeMenu, NativeMenuItem,
    PlatformWindowHandle, SystemTrayConfig, TaskbarProgressState, TextEditUndoAction,
    TextEditUndoRecord, TrayMenuItem, WindowGeometry, WindowIcon, WindowPlacement,
    WindowRuntimeConfig,
};
pub use clipboard::{Clipboard, ClipboardImage};
pub use event::{
    KeyModifiers, LockKeyState, Shortcut, StylusPointerPhase, current_lock_key_state,
    set_lock_key_state,
};
pub use font::{
    FontFaceSpec, FontHintingMode, FontProfile, FontRegistrationError, FontRegistry, FontScript,
    TextAaMode, font_hinting_mode, set_font_hinting_mode, set_text_aa_mode, text_aa_mode,
};
pub use input_shortcut::{InputShortcut, InputShortcutRegistry, InputTrigger, WheelDirection};
pub use overlay_passthrough::{OverlayHitRect, OverlayPassthroughController};
pub use platform::{
    DialogOutcome, FileDialogFilter, FileDialogHandle, MessageDialogButtons, MessageDialogLevel,
    NativeFileDialog, NativeMessageDialog, PlatformDialogHandler, clear_platform_dialog_handler,
    set_platform_dialog_handler,
};
pub use resident_bridge::{
    BridgeError, CapturedDisplay, NoopResidentSystemBackend, OcrTextBlock, ResidentSystemBackend,
    ScreenRect, resolve_popup_anchor,
};
pub use theme::Theme;
pub use view::{
    AnimationSpec, AppHeroLauncher, Breadcrumb, BreadcrumbItem, ButtonPressHandling, Easing,
    HeroAction, HeroLink, MenuBar, MenuBarItem, MenuBarMenu, OpacityView, ScrollbarVisibility,
    TableColumn, TextContrast, TextOverflow, TextRole, TextWeight, TreeNode, TreeView, View,
};
pub use widgets::{
    effect_dispatch, render_canvas_offscreen, render_scene_offscreen, save_png_rgba,
};
/// Cursor types for `App::canvas_cursor`, re-exported so hosts do not need a
/// direct winit dependency just to name a cursor.
pub use winit::window::{CursorIcon, WindowButtons};


