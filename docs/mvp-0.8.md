# Ame GUI Language MVP 0.8

## Outcome

Ame is a GUI language embedded by an application host. `.ame` owns screen
structure, layout, presentation state, and control events. The host owns domain
logic, persistence, networking, and application lifecycle. Ame does not require
apps to move their logic into Dart-like general-purpose code or into a VM.

One `.ame` source lowers to the shared `ViewTree` and uses the same native
desktop renderer on macOS, Windows, and Linux. Rust has a direct embedding API;
C/C++ can use the early C ABI; Python and other hosts can use the JSON Lines
process bridge. Foreign-language adapters do not change UI semantics.

## MVP 0.8 acceptance criteria

1. **Useful GUI source language:** typed host `bind` values and named `action`s;
   text, title, caption, stacks, cards, padding, buttons, text fields,
   checkboxes, and Bool conditionals; light/dark semantic themes; source-located
   diagnostics. Layout values use logical pixels and the same source works at
   compact and wide viewport sizes.
2. **Host boundary:** Rust and C++ can compile/load `.ame`, inspect the tree,
   update typed bindings, emit/receive typed UI events, and keep application
   behavior in their host language. Python can launch the JSON Lines native
   host and exchange versioned trees/events/assets. No host must author node IDs.
3. **Cross-desktop runtime:** Linux, macOS, and Windows CI build the native
   library and run the common test suite. Platform policy controls shortcut
   conventions and scroll physics. Apps can tune scroll scaling, velocity
   estimation, glide decay, stop threshold, and speed cap without forking the
   `.ame` source.
4. **Reference and docs:** a compact host-bound search/settings panel exercises
   layout, theme, text input, checkbox, conditional rendering, typed actions,
   and host-owned values. Grammar, embedding boundaries, compatibility limits,
   and unverified native behaviors are documented.
5. **Release gate:** language, Rust/C++ embedding, Python bridge, schema/protocol,
   formatting, and all three desktop target checks pass. Native IME, clipboard,
   and scroll feel are only called verified on systems where they have been
   interactively exercised.

## Non-goals for 0.8

- Mobile lifecycle and Android/iOS native windows.
- Dedicated Java, JavaScript, Go, or Python SDK packages. These can follow the
  C ABI/JSON Lines contract without changing `.ame`.
- User-defined components, loops/`ForEach`, imports, general computation,
  package manager, or a compatibility promise for the grammar/ABI.
- A complete design-token system, animation framework, accessibility tree, or
  native installer.
- Claiming identical native IME, clipboard, GPU, or scroll behavior without
  interactive checks on each OS.

## Completion checklist

| Area | State |
| --- | --- |
| `.ame` GUI grammar and typed validation | Complete: host bindings/actions, controls, `If/else`, `Card`, logical-pixel `Padding`, and light/dark palette selection; language tests pass. |
| Shared-tree lowering and Rust host boundary | Complete: host-owned typed values/events and Rust embedding are covered by integration tests and a runnable host example. |
| C++ typed values/actions and Python process bridge | Complete: C++ shared-library smoke test runs; Python JSON Lines protocol suite and real headless Rust-host round-trip pass. |
| Cross-OS policy and scroll tuning | Complete: platform shortcut profiles and tunable scroll physics exist; profile tests pass. Native feel is not claimed without device checks. |
| Three-OS CI and local target checks | Complete: CI matrix covers native macOS/Windows/Linux runners; `cargo check --all-targets` passes for Linux x86_64, macOS Apple Silicon, and Windows MSVC. Hosted CI execution still happens when the branch is pushed. |
| Compact reference UI and user-facing language docs | Complete: `examples/host_bound_controls.ame`, `examples/rust_ame_search.rs`, grammar, embedding guide, and roadmap are checked in. |
| Full regression/release gate | Complete locally: `cargo test --all-targets`, Python unit tests, C++ smoke, all three target checks, and formatting pass. Native IME/clipboard/scroll acceptance remains explicitly unverified where not exercised. |
