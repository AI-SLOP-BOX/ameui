# Ame UI 1.0 implementation status

This is an implementation inventory for the single practical product target in
[Ame UI 1.0](mvp-1.0.md). Earlier `mvp-0.x` documents record development
snapshots; they are not separate product goals or a substitute finish line.

## 1.0 Scope (A-10) — per-area classification

The review asked to mark each area as **1.0 mandatory**, **post-1.0**, or **out-of-scope**, instead
of every row reading as an equally-open obligation. Classification by the
[1.0 Release Scope](#10-release-scope--commitments) tiers:

| Area | Scope | What blocks 1.0 |
| --- | --- | --- |
| Reactive updates | **Mandatory** | Incremental dependency lowering (REQ-231/205) — a perf optimization, not a correctness blocker |
| GPU and custom drawing | **Mandatory** for `Canvas` slots; **partial post-1.0** | Incremental scene submission (`REQ-205`); zero-copy textures stay post-1.0 |
| Layout and resizing | **Mandatory** | Named placement + baseline alignment (open work, not a release blocker) |
| Scrolling | **Mandatory** (clip, overscan, virtual lists); **post-1.0** for variable height rows; **excluded**: touch feel tuning | Device-tuned touch physics; scroll anchoring |
| Text input and IME | **Mandatory** | Real OS/keyboard-layout integration testing, broader shortcut policy |
| Headless UI testing | **Mandatory** | Visual-regression coverage |
| Pointer and touch events | **Mandatory** core; host-agnostic file drops shipped | Native gesture feel, cross-window drags |
| SVG and images | **Mandatory** | Nothing in-scope |
| Styling and themes | **Mandatory** | General property transitions beyond opacity remain post-1.0 |
| Advanced widgets | **Mandatory** | Variable-height lists excluded (post-1.0); cross-window drops post-1.0 |
| OS integration | **Mandatory** (window loop, IME, clipboard, menus, tray, file drop, screen-reader) | AUR/publishing/AAB; Linux GTK menu attachment; safe-area autodetect host work |
| Internationalization | **Mandatory** (catalog + fallback + plural) | RTL layout direction explicitly post-1.0; locale negotiation |
| DSL and languages | **Mandatory** | Named multi-slot components deferred; full frontend conformance |
| API compatibility | **Mandatory** | Frozen at pre-1.0; adapters v77 current |
| Accessibility | **Mandatory** | Per-OS native screen-reader validation is the last open item (REQ-238 class) |
| Performance | **Mandatory core**; **post-1.0** for dirty-region submission and hardware baselines | Quiet-machine end-to-end measurements |
| Security and distribution | **Mandatory** | Release pipeline attestation exists for CI artifacts; public release needs an owner decision |

Governing rule applied by this table: an area is **not** a blocker for shipping
1.0 if every MUST it owns has shipped and has tests; anything explicitly listed
post-1.0 or excluded is not promised to a 1.0 embedder. The sections below now
read against this classification instead of treating all sixteen rows as equally
open obligations.

Since the **2026-11-22 implementation sweep** (see below), most previously
"open work" items have a pure, pinned **decision/algorithm layer** with tests —
deterministic policies and models, not real integrations. In every row the
remaining work is the **real host / OS / GPU / LSP wiring**. Nothing in this
document claims real GPU shader compilation, real OS window/tray/hotkey
registration, a real LSP protocol server, or real multi-OS screen-reader
verification; those are explicitly residual.

## 1.0 Release Scope & Commitments

To prevent scope creep and guarantee predictability across embedding applications (such as Kagari VFX and desktop tools), features are classified into three explicit tiers:

| Tier | Definition | Scope Items |
|---|---|---|
| **1.0 Mandatory (Hard Requirements)** | Guaranteed and verified with automated test suites before 1.0 release | • Deterministic reactive view tree diffing and retained render cache (`tests/retained_layout_alias.rs::removing_flattened_grid_items_keeps_shared_layout_nodes_valid`)<br>• `.ame` presentation syntax with `tone`, `size`, and `disabled` on buttons (`lang::tests::button_tone_and_density_are_part_of_the_ame_presentation_language`)<br>• Accurate binding diagnostics with exact declaration line tracking (`lang::tests::binding_type_mismatch_diagnostics_report_exact_declaration_line`, `lang::tests::type_errors_have_source_locations_and_do_not_partially_run`)<br>• Taffy-based flex/grid layout with responsive viewport resizing (`widgets::tests::horizontal_columns_shrink_to_the_desktop_viewport_without_changing_row_height`, `tests/control_center_layout.rs`)<br>• Stable host action dispatching and typed binding synchronization (`ame_language::ame_controls_emit_typed_host_events_and_render_current_bindings`, `ame_language::host_owns_business_logic_through_bindings_and_named_actions`)<br>• Caching & fast-path identity comparison for high-frequency host state updates (`lang::tests::set_binding_fast_path_accepts_identical_values_and_still_rejects_bad_types`)<br>• IME preedit & commit handling with selection preservation (`widgets::tests::ime_preedit_is_composed_without_changing_committed_text`) |
| **Post-1.0 Roadmap (Planned Evolutions)** | Explicitly deferred to 1.x releases; not a blocker for 1.0 stability | • Variable-height virtualization for non-uniform items<br>• Dirty-region partial GPU presentation submission<br>• Multi-window desktop application hosting<br>• Advanced Right-to-Left (RTL) bidirectional text layout<br>• Operating-system screen-reader voice accessibility hardware bridges<br>• `Divider` and `Switch` landed 2026-11-13/14 (`.ame` `Divider`, Rust `view! { Switch(...) }`, `SwitchView`); historical roadmap claims were corrected here |
| **Experimental / Out-of-Scope** | Prototyping stubs; not considered part of 1.0 stable API surface | • Zero-copy external hardware video decode surfaces<br>• Direct browser WebAssembly host bindings |

Where a post-1.0 or open-work item now has a pinned pure layer (see the
2026-11-22 sweep), that pin is decision logic only — it is not the real feature
and does not move the item into 1.0.

| Area | Status | Present implementation | Still missing |
| --- | --- | --- | --- |
| Reactive updates | Partial | `State<T>` invalidates the app; `view!` captures node-local state reads; trees diff by `NodePath`; unchanged layout and widget scenes are retained. | `App::view()` still rebuilds the full tree. A changed node still causes the complete widget scene to be recorded and submitted to the GPU. |
| GPU and custom drawing | Partial | Vello renders standard widgets; v40 `Canvas` slots call a clipped host `App::draw_canvas` hook in tree order. Rust hosts can register same-device `Rgba8Unorm` textures through `CanvasContext`; Vello copies them GPU-to-GPU into its image atlas. Hosts can route normalized mouse/touch input with app-level capture and opt into periodic canvas frames that reuse the last UI tree/layout. Frame metrics separate host Canvas callback CPU time and referenced texture size; `examples/bench_canvas.rs` compares static and per-frame-updated textures offscreen. | Zero-copy texture sampling, canvas-only scene submission, GPU timestamp profiling, OS-level pointer capture, keyboard routing, video integration, and higher-level GPU resource lifecycle helpers. |
| Layout and resizing | Partial | Taffy Flexbox and Grid with equal fractional columns, automatic rows, bounded GridSpan cells, and v41 Wrap flow rows; v42 selectable plain-text labels; stacks, padding, frames, per-axis limits, cross-axis alignment, `.ame` `Align(start|center|end|stretch)`, `MaxWidth`, `Spacer`, clipping, logical viewport sizing, retained nodes, and constrained text reflow; container shrink follows the parent main axis, and padding wrappers stretch children on the cross axis. `App::viewport_insets()` supplies logical safe-area/keyboard occlusion padding to the root layout; when the host reports a viewport or inset change, a focused editor is scrolled into view and receives a follow-up frame. Native inset discovery and keyboard-frame updates remain host-provided. Native surface reconfiguration and redraws are coalesced to about 60 FPS, with an offscreen frame benchmark. | Grid named placement, baseline alignment, richer intrinsic sizing, reusable viewport breakpoints in the language/runtime, automatic iOS/Android inset discovery, multi-monitor DPI validation. |
| Scrolling | Partial | Vertical and horizontal clipped scroll views plus stable-keyed fixed-row `VirtualList`; vertical scroll views support a changed-Int one-shot offset command (`-1` means current bottom) and follow-new-content while the user remains pinned to bottom. Wheel/touchpad input supports precise-pixel momentum and nested edge handoff; touch drags estimate release velocity and continue with frame-rate-independent decay, using a longer shared mobile profile on iOS and Android. Dragging beyond a scroll edge applies a bounded rubber-band displacement and a critically damped return spring; virtual-list indexing and scrollbars stay on the clamped logical offset. Primary-finger drags scroll overflowing viewports after an 8 logical-pixel gesture threshold, and keyboard focus can scroll into view. Pointer DnD can auto-scroll at viewport edges. Virtual lists lay out and paint only visible rows plus overscan. | Device-tuned touch feel, scroll anchoring, and variable-height virtualization. |
| Text input and IME | Partial | Single-line fields and multiline `TextArea` with wrapped cosmic-text hit testing, grapheme-safe selection/caret, Japanese IME preedit/commit, Tab focus, submit, platform-mapped clipboard shortcuts, and bounded/coalesced undo/redo. External controlled-value replacement resets stale composition and history. | Native IME/clipboard runtime verification on each OS, blinking caret, and broader shortcut policy. |
| Headless UI testing | Partial | `UiTestHarness` builds and lays out a Rust `App` without a native window or GPU surface; it supports button clicks, Tab focus, Enter activation, committed text insertion, slider drags, Rust callbacks, host action events, rebuilds for state inspection, accessibility actions (Click, Focus, SetValue, Increment, Decrement) over the painted AccessKit tree, hit testing and painted-node bounds (`painted_nodes()`), and notification-center pill clicks mirroring the desktop pointer-pump precedence. Headless measurement (`amec measure`) covers layout overflow, text clipping, motion budgets, and settled-frame assertions; `amec svg` exports a painted-nodes vector snapshot. CI runs the full `--lib` and `--examples` suites plus the host smoke tests on Linux. | Winit-independent IME simulation, image/AssetImage visual regression coverage, and IME/drag/drop assertion helpers. |
| Pointer and touch events | Partial | Mouse move/click, hover/focus, wheel and keyboard input; `.ame` supports app-wide exact-chord shortcuts with platform `Primary` mapping and suppresses them during text/IME input; normalized Shift/Control/Alt/Super state is available to local action expressions; sliders and split panes support pointer drags; `.ame` DragSource/DropTarget support same-window mouse and keyboard reorder with before/inside/after targeting, insertion cues, a payload-labeled floating ghost, pointer edge auto-scroll, keyboard viewport scrolling scoped to the active target's nearest vertical viewport, and adjacent target traversal at true viewport boundaries. ContextMenu and selectable Table rows support pointer interaction; host selection intents cover replace/toggle/range. Native file enter/exit/drop events carry a lossy UTF-8 path and optional logical pointer coordinates; host protocol v8 reports lifecycle, primary-touch phases, and pinch/pan/rotation gestures. iOS enables winit gesture recognizers; Android derives two-finger gestures from touch points and cancels the first-finger widget capture when a second finger starts. The first active touch drives single-finger controls, and a touch beginning in a scrollable viewport becomes a scroll gesture after its movement threshold. | Safe-area/keyboard dimensions still require a platform host to supply insets; device-specific native gesture feel, OS-level pointer capture, raw per-finger host events, complete propagation/cancellation model, and cross-window Ame-to-Ame drops. |
| SVG and images | Partial | Inline SVG and raster data URI nodes plus v20 opaque revisioned app-owned assets; host protocol v4 request/response schema; async worker decode with keyed asset-ready notifications; changed asset leaf and ancestor scenes rebuild while unrelated leaf scenes and interaction metadata are retained; 64 MiB/24-entry renderer cache; Python gallery and offscreen Vello preview; real Python-to-Rust headless round-trip verified under MVP 0.6. | Native runtime gallery round-trip, sustained cache/load stress, and broader decode API. |
| Styling and themes | Partial | Semantic light/dark palettes, app-provided color themes, Ame button tone/density, body-text sizing, `.secondary()` and theme-aware `.accent()` text roles, built-in hover/focus/pressed/disabled states for buttons and checkboxes, `.ame` Card/Surface hover fill, strength, scale, outline color, per-surface duration/easing, and elevation controls, timed easing for controlled SplitPane ratios, and Rust/`.ame` animated subtree opacity. | General property transitions beyond opacity, reusable design tokens, broader per-widget style overrides, public interaction-state styling API. |
| Advanced widgets | Partial | Text and selectable read-only labels, buttons with string action payloads, fields including `.ame FormField`, controlled checked/unchecked/mixed checkboxes, sliders, compact Rust and `.ame` DragValue controls combining numeric text entry with pointer scrubbing, controlled `.ame` Select menus, `.ame` Tabs, a host-controlled `.ame` Tree with stable-keyed virtualized rows, `.ame` Table with explicit/flexible columns, fixed header, virtualized rows, host-mediated sort actions, horizontal scroll synchronization, and frozen columns; `.ame` ForEach supports optional fixed-row windowing, and same-window `.ame` DragSource/DropTarget actions support pointer/keyboard reordering, pointer edge auto-scroll, keyboard viewport scrolling scoped to the active target's nearest vertical viewport, adjacent-target traversal at true viewport boundaries, and a payload-labeled floating ghost; native OS file drops are routed into DropTarget actions; stacks, equal-column Taffy Grid with multi-track `GridSpan` cells, draggable controlled SplitPane, binding-controlled `.ame MultiSplit` composition over existing constrained SplitPane nodes, vertical and horizontal clipped scroll viewports, stable-keyed fixed-row virtual lists, cards, frames, and modal overlays. `.ame` VirtualList, windowed ForEach, Tree, and Table materialize only their requested visible rows plus overscan; `.ame Table` permits up to 64 columns. ViewTree v34 carries drag/drop contracts; v33 carries horizontal scroll geometry and platform-normalized wheel input. | Cross-window Ame-to-Ame drops, source-subtree snapshot previews, inactive-page state retention, Grid named placement, variable-height lists, Dedicated Table model/accessibility semantics, popovers, and native tree accessibility semantics.
  Direct `selection:` binding and host-visible drag-resize (`AmeEvent::TableColumnWidthChanged`, `column_widths: List<Record>` override) landed 2026-11-14. Column resize events are consumed by hosts rather than applied live by the renderer (same contract as SplitPane changes). |
| OS integration | Partial | winit desktop window/input/event loop, platform IME path, native text clipboard adapter, centralized shortcut conventions, per-OS scroll profiles exposed through `App::scroll_physics()`, lifecycle/touch host events, desktop AccessKit screen-reader tree/actions, native OS file-drop events routed into declarative `DropTarget`s, native menu groups declared in `.ame` or Rust and dispatched to local/host actions on macOS and Windows, plus static Rust system-tray icons/menus with restore and close-to-tray behavior on macOS, Windows, and KSNI-capable Linux desktops; Android NativeActivity hosts can pass winit's `AndroidApp` through `app::run_android` or `AmeRuntime::run_android`, and `amec new NAME --android` generates an Android Studio starter with a checksum-pinned Gradle Wrapper and a `preBuild` task that invokes `cargo-ndk` for arm64 and x86_64; library cross-checks cover Apple Silicon macOS, Android, and iOS, and desktop Windows/Linux cross-checks are also covered by CI. | **Deferred beyond bounded 1.0 MVP:** Play signing and AAB publishing, multi-window creation/lifecycle and parent-modal relationships, dynamic tray updates and `.ame` tray declarations. Remaining platform work: Android Studio/Gradle sync and real-device launch validation, Linux GTK menu attachment for the current winit window backend, native menu accelerator integration, native device validation, safe-area/software-keyboard integration, mobile lifecycle-driven suspend/resume behavior, desktop interaction/IME/clipboard/scroll-feel/screen-reader validation, notifications, system theme and live DPI changes. `.ame` menu labels are fixed at window creation and do not relocalize live. |
| Internationalization | Partial | `.ame` can declare a keyed translation catalog tied to a String locale binding; `{t.key}` works in labels, placeholders, options, table headings, and context menus, interpolates scalar state values, and falls back per key to the declared locale. Resolution happens before the shared tree, so all hosts render the same strings without a new wire type. | Locale negotiation, RTL layout direction, controlled font fallback, and OS locale discovery. Plural-aware formatting landed 2026-11-14 (`plural { one: ...; other: ...; }` catalog entries, `{t.key[count]}` placeholder, CLDR root rule with `fr` 0/1 and CJK-`other` overrides). |
| DSL and languages | Partial | `.ame` parses typed bindings/actions, components with a default child slot, keyed lists, layout and controls; local action blocks can inspect normalized Shift/Control/Alt/Super state; `amec fmt`, watched native preview, aggregated source diagnostics with name/type hints, and an early `amec-lsp` with live diagnostics, keyword/widget completion, basic hover, and top-level definition jumps. Rust/C++/Python/Go/Java/JavaScript share the tree contract; CI runs Go, Java, and JavaScript host smoke examples against the native runtime. | Named/multiple component slots, contextual completion, accurate symbol/scoped definition resolution, rename, incremental document sync, broader style/layout authoring, and full frontend conformance. |
| API compatibility | Partial | Versioned schemas v1-v77, explicit version rejection, and the [pre-1.0 compatibility policy](schema-compatibility.md): v77 is current while earlier trees are historical and unsupported. v77 adds the additive `animated_visibility` container (REQ-357 per-node exit retention). v76 adds the additive `keep_alive` container (REQ-234 Tabs screen-state retention) and `text_field.debounce_ms?`; v74 added the optional `reading_order` accessibility slot; v73 adds the `ledger` kind (Backup / Saved-search dedicated panes). v72 adds `spring_physics` spring easing to the animation contract (velocity-carrying for explicit tweens); v71 adds `HorizontalVirtualList` (windowed horizontal list, fixed item width); v70 adds `RelativeWidth` (proportional width with optional pixel bounds); v69 adds per-surface hover elevation; v64 adds hover duration/easing; v63 adds styled-card hover outline color; v62 adds `hover_scale`; v61 adds automatic overlay scroll height; v60 adds relative-height constraints; v59 adds horizontal viewport IDs and SyncScroll; v58 adds adaptive responsive branches. Host protocol v9 carries the versioned tree without changing event payloads. Typed actions and bindings; shared layout containers; optional accessibility metadata; Rust/C ABI/Python/Go/Java/JavaScript adapters use the JSON Lines contract. CI includes Go/Java/JavaScript host smoke examples and C++ embedding smoke on Windows, macOS, and Linux. | Freeze the contract before 1.0, implement/document migrations if released versions need them, and expand cross-frontend conformance coverage beyond the current smoke examples. |
| Accessibility | Partial | v28 nodes carry cross-language role, name, and description metadata; Rust views expose `View::accessible(...)`; the desktop runtime maps tree roles, labels, values, bounds, focus requests, and common control actions through AccessKit. | Native screen-reader interaction validation on each desktop OS, SDK parity for semantic metadata, table/tree semantics, full text-selection/focus synchronization, keyboard coverage, contrast checks, and reduced-motion behavior. |
| Performance | Partial | Retained Taffy nodes, unchanged full-scene reuse, and bounded reuse of unchanged static leaf and container-branch scenes across unrelated tree changes; static branch caching excludes interactive/scrolling subtrees, caps each branch at 128 nodes and the LRU scene cache at 512 entries. `.ame` VirtualList, windowed ForEach, and Tree lower, transport, lay out, and paint only visible rows plus overscan; Tree visibility/key discovery and root-scope ForEach filtering/sort order are cached by the source collection and external filter dependencies, so unrelated state changes do not invalidate those scans. Windowed ForEach scans the source on first render or when its collection/filter dependencies change; unwindowed ForEach still lowers every selected row. Both borrow source records instead of cloning each record and field into temporary maps. Replacing a host collection still requires a full validation pass, but schema and keyed-list checks now share that pass. `App::on_frame_metrics` reports presented-frame FPS, interval, tree-build/UI-record/GPU-submit time, node count, and a 16.67 ms slow-frame flag; `amec preview --metrics` draws a non-interactive HUD and prints those measurements every 30 presented frames; `amec preview --inspect` outlines visible node bounds and shows hovered node geometry and identity. The HUD requests one startup follow-up paint, then updates only on normal redraws. `examples/bench_catalog.rs` measures typed binding updates, shared-tree rebuilds, layout/scene work, and GPU completion for 20/500/2,000-row versions of the actual `.ame` workspace screen at compact and desktop widths. Text caches are pruned when tree strings change; measurement entries have an 8 MiB budget. | Record post-branch-cache hardware baselines, true dirty-region rendering/presentation, sustained-memory and idle-power measurements, and native resize profiling. |
| Security and distribution | Early foundation | RustSec, bans, licenses, and source policies run through cargo-deny; weekly Cargo and Actions Dependabot updates; Rust 1.90 MSRV is declared and checked; CI emits a CycloneDX SBOM and, on public pushes, signed CLI provenance/SBOM attestations; a private vulnerability-reporting policy and Rust/SVG fuzz targets are documented. CI config includes Windows C++ embedding smoke and Linux Go/Java/JavaScript host smoke steps. | Run fuzzers continuously, set coverage baselines, automate a stable-hardware benchmark regression check, inventory future third-party assets before adding them, confirm hosted cross-platform smoke results, and attest actual release artifacts once a release pipeline exists. |

## Current limits

The current project is a desktop prototype. Retained layout and scene reuse reduce
repeated CPU work for unchanged frames, while changed trees rebuild layout. A
fixed-row `VirtualList` limits renderer layout and painting to the visible
window plus configurable overscan. `.ame` `VirtualList` now lowers only the
requested window. It validates every record and stable key when the host
replaces a bound collection (and for initial values), then skips that validation
while rebuilding frames. Root-scope `.ame ForEach` caches its filtered/sorted
index list until the collection or an external filter dependency changes; a
cold scan or changed dependency still scales with the full collection, while a
warm windowed render lowers only visible rows. Unwindowed ForEach still lowers
every selected row. The offscreen catalog benchmark alternates 600×440 and
980×680 viewports. The table below is retained only as a historical record: it
came from three measured frames per size before the latest dependency-scoped
cache, while other large Rust builds were consuming this machine. It is not a
current baseline or an acceptance target:

| Rows | Tree build + validation | Layout + scene | GPU completion | Whole frame |
| ---: | ---: | ---: | ---: | ---: |
| 20 | 3.7–8 ms | 18–34 ms | 9–29 ms | 32–70 ms |
| 500 | 63–300 ms | 23–90 ms | 11–27 ms | 108–449 ms |
| 2,000 | 243–1,426 ms | 60–201 ms | 9–84 ms | 312–1,686 ms |

These historical measurements are diagnostic only. The pre-virtualization run
measured 7,669 ms for layout/scene at 2,000 rows; the virtualized runs measured
60–201 ms under variable machine load. Local `View::build()` now uses a
single-pass generated-tree invariant check that skips re-hashing IDs and
reconstructing paths already guaranteed by the builder; full public validation
of received trees remains strict. A quiet-machine, longer-sample benchmark is
still needed before performance claims can serve as acceptance evidence. This
does not establish native drag-resize feel, sustained-memory behavior, or runtime
behavior on other operating systems.

The benchmark now defaults to 30 measured frames after 10 warmups (it accepts
10–200 measured frames). A fresh release-mode diagnostic run on Apple M4 / macOS
27.0.1 used 10 measured frames and 10 warmups. Its p50 values were:

| Source rows | Tree build | Layout + scene | GPU completion | Total |
| ---: | ---: | ---: | ---: | ---: |
| 20 | 0.12 ms | 0.82 ms | 2.58 ms | 3.41 ms |
| 500 | 0.12 ms | 0.81 ms | 1.41 ms | 2.33 ms |
| 2,000 | 0.11 ms | 0.79 ms | 1.50 ms | 2.29 ms |

For the separate root-scope windowed ForEach lowering measurement, the 2,000
row cold filter rescan was 0.25 ms p50 (0.27 ms max), and a warm render after an
unrelated update was 0.02 ms p50. These measurements use the virtualized
workspace screen and do not represent building an unwindowed 2,000-node tree.
They are encouraging current-machine diagnostics, not release guarantees:
GPU completion is offscreen, and this benchmark does not measure native
presentation, resize, sustained memory, or other operating systems. The earlier
three-frame sample remains only a smoke observation.

Work proceeds by completing end-to-end slices of the 1.0 product: `.ame` source
to shared tree, shared tree to host bindings/actions, then the same screen through
native runtime on all three desktop systems. Each slice should be exercised in
the general proof application so language, layout, rendering, and embedding
quality improve together. API and schema compatibility are considered throughout.

## Sequencing: close layout/rendering gaps before adding language

The language frontend is much larger than the layout core (the October 2026
review measured roughly 11,900 lines of language frontend against ~230 lines
of layout wrapper). Every new `.ame` construct adds lowering, validation, and
paint work somewhere in that asymmetry. Until the layout/rendering gaps below
are closed, changes to the layout core take priority over additions to the
`.ame` syntax — new constructs must justify that their lowering lands on an
existing, proven primitive instead of widening the language first.

The layout/rendering gaps to close before further language extensions:

1. Grid named placement — pinned decision layer exists (`grid_named.rs`);
   `.ame` declaration lowering and View/paint wiring are still pending.
2. Baseline alignment — a pinned interpolation layer exists (`baseline.rs`,
   `fluid_reflow.rs`, `req442_baseline_tnum` pins); automatic paint-walk
   integration is still pending.
3. Reusable viewport breakpoints in the `.ame` runtime (the v58 `adaptive`
   branches and `AdaptiveGrid` exist; named, reusable breakpoints do not).
4. Dirty-region partial GPU presentation submission — geometry/policy pins
   exist (`dirty_region.rs`); real wgpu scissor/submission is still pending.
5. Variable-height virtualization — pinned model exists (`variable_virtual.rs`);
   renderer/ViewTree and `.ame` wiring are still pending.

Only after (1)-(3) are properly wired should new surface syntax be proposed;
any proposal must name the layout primitive it lowers onto. The 2026-11-22
implementation sweep added the pure decision layers above, but did not close
the real-wiring part of these gaps.
