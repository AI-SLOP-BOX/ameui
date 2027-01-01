# Ame UI 1.0 — practical desktop UI language MVP

This is one product MVP: a developer can describe a useful desktop interface in
`.ame`, connect it to application logic in a chosen host language, and ship the
same interface on macOS, Windows, and Linux. It is intentionally broader than a
renderer demo. The host owns domain rules, persistence, networking, and services;
Ame owns the declarative UI language, layout, interaction contract, and native
desktop rendering runtime.

## Product promise

```text
host application (Rust, C++, Python, Go, Java, or JavaScript)
        │ typed values, actions, and assets
        ▼
.ame source ── compiler ── shared versioned ViewTree
                              │
                              ▼
              one Ame desktop runtime per target OS
```

Rust's `view!` and `.ame` are authoring frontends to the same `ViewTree` and
runtime. A Rust application can adopt Ame a screen at a time. Other languages
must not need a second layout engine or hand-maintained node IDs. `.ame` remains
a UI language: it may express presentation state and event names, but it does
not grow a general-purpose application VM.

## Included in the 1.0 acceptance

1. **Language and UI composition.** A documented, diagnosed `.ame` grammar for
   reusable components, typed host bindings/actions, templates, conditions,
   stable-key collections, stacks, grids, frames, padding, scroll regions,
   text, editable text, buttons, selection controls, images/SVG, themes, and
   component state styles. Rust `view!` can embed or replace a `.ame` subtree
   without changing renderer/runtime ownership.
2. **Host boundary.** One versioned tree/event/value/asset contract shared by
   Rust, C++, Python, Go, Java, and JavaScript. Each host has a small runnable
   example for loading or producing a UI, receiving typed actions, updating
   bindings, and handling errors. Language packages are adapters; they do not
   duplicate GUI engines. Host code owns app behavior.
3. **Desktop runtime.** Same source and shared behavior on macOS, Windows, and
   Linux. Logical-pixel layout, DPI changes, resize, text selection, clipboard,
   focus traversal, IME-safe editing, keyboard conventions, and scroll physics
   are explicit platform policies. Default scroll feel can vary by OS and be
   overridden by an app without forking its UI source.
4. **Useful proof application.** A polished general-purpose catalog/settings
   desktop app built with `.ame` UI and host-owned model logic. It demonstrates
   search, filters, editable details, responsive panels, empty/loading states,
   keyboard use, light/dark themes, and hundreds of rows. It is a framework
   proof, not a Todo-specific feature set.
5. **Performance and maintenance.** Coalesced state notifications, bounded
   layout/text/image caches, stable identities for conditional/keyed children,
   resize performance evidence, version/schema conformance fixtures, migration
   notes, and a macOS/Windows/Linux CI matrix.
6. **Localization.** `.ame` declares keyed locale catalogs with an explicit
   fallback; translated strings interpolate scalar state values, and hosts can
   change locale through the ordinary typed String binding contract. Plural
   formatting and RTL layout direction remain later-release work.
7. **Desktop shell integration.** Applications can declare OS-native menu
   items that dispatch named actions, install a static system-tray icon/menu,
   and receive native file drops through declarative `DropTarget` nodes while
   preserving host-owned path handling. `.ame` and Rust can declare native
   menu groups on macOS and Windows; Rust apps can restore the main window from
   a static tray menu and hide to the tray on close. Linux tray support uses
   KSNI and depends on the desktop shell. Multiple native windows, Linux menu
   attachment, menu accelerators, dynamic tray updates, and `.ame` tray
   declarations are outside this bounded MVP.

## Bounded MVP scope

The MVP is a practical cross-platform desktop UI foundation, not a complete
replacement for a host language or a full creative-suite widget catalog. The
following boundary keeps the 1.0 target finite:

| Capability raised during the MVP | 1.0 decision |
| --- | --- |
| Async work, network requests, and streaming | Host-owned. An action can start background work and publish progress/results through the existing typed state/binding update path. `.ame` does not own task scheduling or I/O. |
| Collection search, filtering, and sorting | Supported for `.ame` `ForEach` over record lists through `where`, `sort_by`, and `sort_order`; arbitrary computed collections remain host-owned. |
| Color picker and dynamic color construction | Deferred. Apps can use existing semantic themes and controls; a shared color-value/style contract needs a separate design. |
| Component child slots | Supported as one default `.ame` slot per component. Slot children retain caller binding scope and get normal structural identity; named/multiple slots remain deferred. |
| Programmatic vertical scrolling | Supported through a changed Int request binding (`-1` means bottom; non-negative means logical offset) and optional follow-bottom behavior. The runtime sticks to new content only while the prior position was already at bottom. |
| Infinite-scroll end notifications | Deferred. Virtualized lists and host-controlled paging are available; a stable end-reached trigger needs threshold, repeat, and content-growth semantics. |
| Multiple native windows and parent-modal lifecycle | Deferred beyond this bounded MVP. The runtime currently owns one window/session; a proper multi-window manager is a separate runtime milestone. |
| Dynamic tray menus and `.ame` tray declarations | Deferred. The Rust host API currently provides a static tray icon/menu and close-to-tray behavior. |

These decisions are deliberate scope boundaries, not claims that the features
are implemented. They can become separate goals when an application needs them.

## Bounded foundation checkpoint

This checkpoint closes before the complete 1.0 release target. It is complete
when the shared UI contract, Rust/`.ame` authoring paths, host adapters, desktop
runtime, native file drops/menus, and a usable static tray integration have
working vertical slices; remaining product gaps are recorded below rather than
being implied complete. Cross-compilation and CI checks do not count as native
interaction validation.

## 1.0 release exit criteria

- The documentation grammar and parser agree; examples compile with useful
  source locations for invalid programs.
- Every supported host's example completes a real tree/action/binding roundtrip
  against shared fixtures, and unsupported contract versions fail clearly.
- The proof app can be built and its main workflows checked without requiring
  the Ame contributor's shell, editor, or current checkout layout.
- CI builds and runs headless tests on all three desktop OSes. A native
  interaction checklist records actual resize, DPI, IME, focus, clipboard, and
  scrolling results per OS; cross-compilation alone does not count as UX proof.
- Performance checks use reproducible fixtures (small, 500-row, and 2,000-row
  trees) and report host-binding update, view-tree rebuild, layout/scene, and GPU
  completion costs. Run `cargo run --example bench_catalog -- 5` on a machine with
  a wgpu adapter; it measures the real `.ame` workspace screen at 600×440 and
  980×680 without opening a window. No arbitrary universal frame-time promise is
  made before hardware baselines exist.
- The published feature list separates implemented, CI-verified, and manually
  verified behavior. No capability is called complete based only on a type or
  schema existing.

## Explicitly out of scope for this first practical release

Mobile packaging and lifecycle, long-term stable ABI guarantees, zero-copy GPU
texture composition, video-specific playback integration, a full IDE docking
system, and complete native accessibility bridges are later releases. The APIs
and shared contract should leave room for them, but they do not block this
desktop MVP.

## Current progress (2026-10-18)

The repository has a Rust native runtime, a versioned shared tree, `.ame`
compiler, Rust/C ABI/Python integration paths, Go/Java/JavaScript JSON Lines
adapters, SVG and image support, and
macOS/Linux/Windows CI configuration. `.ame` now directly reaches multiline
text editing, scroll regions, spacers, and SVG in addition to text fields,
checkboxes, buttons, conditions, and host actions. Parameterized reusable
presentation components are now parsed, type-checked, and expanded through the
same view tree. Typed `List<Record>` bindings and `ForEach(..., key: field)` now
preserve each row's shared-tree identity through reorder; row action events carry
the structural target path, and the C ABI accepts record-list JSON updates.
The native process host now loads `.ame` directly and accepts typed binding
updates, validating values against source declarations before rebuilding the
same shared tree. Go, JavaScript, Java, Kotlin, Swift, and Python all pass the
roundtrip locally (Java example smoke is wired into CI; all six adapters sit at
ViewTree v80 / protocol v10).
`MaxWidth(n)` also exposes the runtime's shrinkable maximum-width constraint in
the source language, so responsive panels can share a content width without
hard-coding a narrow centered layout.
`.ame` buttons now accept semantic `tone` and `size` values that lower to the
same shared-tree theme roles used by Rust, making primary, secondary, and
destructive emphasis expressible in the language itself. `Text(..., size: n)`
adds explicit body-text hierarchy while retaining the shared text renderer and
theme semantics. Language version 0.9 adds `Align(start|center|end|stretch)`
over the existing shared alignment node, so component panes can declare
cross-axis placement in `.ame` without a renderer-specific extension.
Keyed `.ame` translation catalogs now resolve through the active String locale
binding before producing the shared tree, with per-key fallback and scalar
state interpolation. Plural rules and RTL direction remain open.
ViewTree v21 added Taffy Grid with equal fractional columns, automatic rows, and row-major placement. ViewTree v22 adds a stable-keyed fixed-row-height `VirtualList`; `.ame`, Rust, and Python frontends share its contract, and the renderer only lays out its visible rows plus overscan.
The fixed-row contract is explicit (`height`, `row_height`, `overscan`) and rejects missing or duplicate keys. A 100-row renderer regression confirms that scrolling replaces the active layout window while keeping only visible rows plus overscan laid out. Exploratory 20/500/2,000-row offscreen runs measured layout/scene p50 in the 18–34/23–90/60–201 ms ranges; full-frame cost remains dominated by O(n) shared-tree construction and validation (3.7–8/63–300/243–1,426 ms). These three-sample runs happened during competing Rust builds and are not stable performance claims. Virtualization is a renderer improvement, not the end of the performance work.
The first integrated product proof is now `examples/workspace_catalog.ame` plus
its Rust host: one screen uses typed host-owned data for a 600-item searchable
catalog, category filters, stable-key selection, editable detail text, setting
toggles, and host-selected light/dark themes. Its headless tests exercise the
same host actions and bindings as the native window. This is an integration
slice, not visual or cross-OS acceptance. The proof now uses one reusable
`.ame` component tree in both layouts and switches from side-by-side panes to
stacked panes below 760 logical pixels. Offscreen previews cover compact and
desktop widths; native resize feel and real desktop interaction still need
review.
`examples/ame_capabilities.ame` and `examples/ame_keyed_catalog.ame` exercise
these capabilities headlessly. The Java adapter is exercised in CI; the
complete proof app plus native interaction evidence across all three OSes
remain open. This document is the acceptance target, not a completion claim.

## 2026-11-22 foundation status

This note reconciles the scope tiers above with the 2026-11-22 implementation
sweep (REQ-552..562 integration slices and REQ-563..576 roadmap-discovered
foundations, alongside the earlier BiDi/RTL work under REQ-049..057/055). It is
a status clarification only: **no tier definition, 1.0 acceptance item, bounded
scope decision, or exit criterion in this document changes.** Nothing below is
promoted to "shipped," "1.0 Mandatory," or CI-verified native behavior by this
note.

Many items that the tiers above classify as **Post-1.0 Roadmap**, deferred, or
list as "still missing" now have a lightweight, pure foundation in the library.
These are decision-logic/contract modules with discriminating pins — verified by
unit tests, not live integrations. A pinned foundation leaves its item in its
original tier; it is not a shipped feature.

| Item (tier unchanged) | Foundation now present | Residual work — still pending |
| --- | --- | --- |
| Advanced RTL bidirectional text layout (**Post-1.0**) | `src/rtl_layout.rs` logical/physical edge mapping, `src/layout_direction_bridge.rs` (REQ-557) pure direction/edge/snap/scrollbar-side policy, plus BiDi selection foundations (REQ-049..057/055) | Real View/paint/hit-test dispatch wiring; OS keyboard/IME and screen-reader validation |
| Multi-window desktop hosting (**Post-1.0**; deferred in the bounded 1.0 MVP) | `src/window/multi_window.rs` pure window-model and lifecycle rules | Real OS window creation, parent-modal relationships, and per-window event routing |
| Variable-height virtualization (**Post-1.0**) | `src/variable_virtual.rs` pure measurement/anchoring policy | Real renderer, ViewTree contract, and `.ame` lowering wiring |
| Grid named placement (**Mandatory area, "still missing"**) | `src/grid_named.rs` pure named-area placement policy | Real Taffy grid wiring and `.ame`/Rust authoring |
| Reusable design tokens (**Mandatory area, "still missing"**) | `src/design_tokens.rs` token model resolved onto `Theme` through `App::design_token_set` / `WidgetRenderer::set_design_tokens` | `.ame` token declarations and broader per-widget paint coverage |
| LSP/editor features (**Mandatory area, "still missing"**) | `src/lsp_features.rs` and `src/lsp_features_more.rs` pure feature logic | Real LSP protocol/server wiring, incremental document sync, rename, and scoped symbol resolution |
| OS screen-reader accessibility bridges (**Post-1.0** / "still missing") | `src/a11y_bridge.rs` pure bridge contract | Real per-OS native screen-reader and hardware wiring |
| Other 2026-11-22 foundations (post-1.0 / deferred): dirty-region partial presentation, GPU profiling, cross-window DnD, dynamic tray, locale negotiation, caret blink/scroll anchoring, visual regression, continuous-fuzz/coverage/hardware-bench quality gate | `src/render/dirty_region.rs`, `src/render/gpu_profile.rs`, `src/window/cross_window_dnd.rs`, `src/window/dynamic_tray.rs`, `src/locale_negotiation.rs`, `src/caret_scroll.rs`, `src/visual_regression.rs`, `src/quality_gate.rs` and `docs/quality-gate.md` | Real GPU submission, OS tray/window/DnD plumbing, locale/LSP protocol wiring, and CI fuzz/coverage/bench harness wiring — `docs/quality-gate.md` explicitly describes intended wiring it does not implement |

Reading rule: a "pure, pinned foundation" means the contract and decision logic
plus tests exist. It does **not** mean an OS window was opened, a GPU surface
was painted, an LSP client exchanged protocol messages, or a screen reader was
driven. Real OS/GPU/LSP protocol wiring remains pending across these items.
Until that wiring lands and is verified per OS, each item stays in its existing
tier and the 1.0 release exit criteria above still apply unchanged. The
"Current progress (2026-10-18)" section remains the shipped baseline; this
sweep adds foundations, not acceptance evidence.
