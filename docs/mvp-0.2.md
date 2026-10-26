# Ame UI Desktop App Kit MVP 0.2

## Product outcome

A developer can build a small, polished native desktop tool with reusable Ame UI
primitives. Rust `view!` and a non-Rust JSON producer render through the same
window, layout, input, and drawing runtime. The deliverable is a general settings
and activity dashboard, not a framework feature hidden in a Todo example.

This is a finishable desktop milestone, not a claim of identical native behavior
on every OS or a finished SDK for every language. The Linux and Windows target
builds plus the JSON protocol are required; live platform acceptance is recorded
separately from compilation evidence.

## Acceptance criteria

1. **Reusable controls:** text, semantic buttons, single-line fields, checkboxes,
   progress, images/SVG, cards, stacks, scrolling, spacing, and per-axis layout
   limits are available through public Rust APIs and the versioned shared tree.
2. **Complete interaction path:** buttons, field change/submit, and checkbox
   changes carry stable named action IDs through Rust and JSON. Pointer, focus,
   Tab, Enter/Space activation, and Japanese IME composition have explicit tests.
3. **Generic reference app:** a non-Todo control-center example uses the public
   API for settings, selection, search, and recent activity; the UI and state
   logic stay in the example rather than the framework.
4. **Cross-language host:** a Python producer emits the current tree, the Rust
   host accepts it, renders it in the same runtime, receives stdin updates, and
   writes named events to stdout. Invalid versions and malformed updates are
   rejected without terminating the running UI.
5. **Responsive layout:** compact and ordinary viewport tests cover text reflow,
   minimum/maximum constraints, scroll reachability, and hit testing at the
   resulting coordinates. Resize work is coalesced and measured with a repeatable
   benchmark or profiling note.
6. **Visual system:** semantic light/dark themes and interaction states produce a
   coherent desktop interface. Reviewable screenshots are captured at compact
   and ordinary sizes without changing the user's active desktop/window state.
7. **Release evidence:** unit/protocol checks pass; library and examples compile
   for macOS, Linux, and Windows targets. The native app launches and can be
   exercised on the available host. Missing external OS runtime evidence is
   named explicitly rather than inferred from cross-compilation.

## Explicitly after 0.2

Mobile, accessibility tree/actions, clipboard, multiline editing, undo/redo,
virtual lists, drag/drop, GPU texture embedding, async asset providers, `.ui`,
and polished Python/Go/C++ SDKs remain separate milestones. The JSON tree and
action protocol must remain sufficient foundations for those frontends.

## Completion ledger

| Criterion | Status | Evidence |
| --- | --- | --- |
| Reusable controls | In progress | v14 checkbox representation, themed renderer, Rust callback builder, image/SVG, layout limits, and Control Center example are implemented; full visual acceptance remains. |
| Complete interaction path | In progress | Checkbox pointer/focus geometry, Tab order, Space/Enter activation, repeat suppression, IME guard, Rust state callback, and serialized named action have unit coverage. Native keyboard input and IME coexistence still need runtime verification. |
| Generic reference app | In progress | Public API example now has seven stateful settings across General, Appearance, and Shortcuts; search filters labels/descriptions, section buttons change the result set, and Dark appearance switches the semantic palette. Tests cover filtering, section selection, theme changes, and compact scrolling; native interaction pass remains. |
| Cross-language host | In progress | Python emits an eight-node v14 tree including Checkbox; Rust headless host accepts it. Action value encoding is unit-tested. The shared tree rejects unsafe IDs, duplicate identities, malformed parent paths, invalid runtime values, and unknown fields; a headless Python-to-Rust stream test verifies recovery after malformed JSON and unsupported versions; native-window updates still need a live runtime pass. |
| Responsive layout | In progress | Layout constraints, text reflow, root scroll resizing, compact Control Center reachability, coordinate checks, and 60 FPS resize coalescing are implemented. Live resizing uses the newest surface size for each frame. The offscreen resize benchmark rebuilds and validates the example tree each frame; latest 120 samples reported 0.50 ms p50 / 0.52 ms p95 for view construction+validation, 1.86 ms p50 / 1.90 ms p95 for layout+scene, 4.19 ms p50 / 4.71 ms p95 for Vello+GPU wait, and 6.49 ms p50 / 6.87 ms p95 total. Compact native resize behavior remains unverified. |
| Visual system | In progress | Actual Vello offscreen screenshots for 560×420, 840×620, scrolled compact, light hover, and dark focused Save button are generated at `target/ame-ui-previews/`; layout and dark theme are visually reviewed. A full visual acceptance pass remains. |
| Release evidence | In progress | `cargo test --all-targets` passes; `cargo check --all-targets` succeeds for aarch64 macOS, x86_64 Linux, and Windows MSVC. Python v18 tree and mixed-validity stream pass Rust headless validation. A GitHub Actions matrix is configured, with its first hosted run pending. Native window interaction on this host and runtime validation on Linux/Windows remain separate evidence. |
