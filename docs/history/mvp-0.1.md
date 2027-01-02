# Ame UI Desktop MVP 0.1

## Product outcome

A developer can build a useful native desktop application with Ame UI, without
Todo-specific framework code. A Rust `view!` frontend and a versioned JSON
frontend use the same native layout, input, state, and rendering runtime.

This MVP establishes a dependable desktop and language-neutral foundation. It
does not claim every language has a polished SDK or that every OS interaction
is already identical.

## Acceptance criteria

1. **Reusable authoring:** A separate non-Todo Rust example builds an interactive
   form/dashboard using only public Ame UI APIs. The Todo app remains an ordinary
   consumer example, not a source of framework behavior.
2. **Shared tree:** The current `ViewTree` serializes and deserializes against the
   current JSON Schema; unsupported versions fail explicitly. Named button and
   text-field actions survive JSON and are emitted as stable `AmeEvent` action
   names, with closures kept out of the tree.
3. **Usable desktop primitives:** Stacks, spacing, frames, max-width, padding,
   spacers, clipping, nested vertical scrolling, text, buttons, single-line text
   fields with single-line horizontal scrolling, SVG, raster images, and semantic
   themes work through the same runtime.
4. **Window and input behavior:** Logical-pixel resizing keeps layout and hit
   testing aligned; compact windows can reach overflowing content; keyboard
   focus, selection, submit, and Japanese IME commit do not lose or corrupt text.
5. **Evidence:** Unit/integration checks cover the tree contract, identity,
   layout coordinates, scroll range, input/action routing, and resize sizing.
   The library and both examples compile on macOS, Windows, and Linux targets.
   The two examples are visually opened at compact and ordinary desktop sizes.

## Deliberately after this MVP

Polished Python/Go/C++ SDKs, an `.ui` authoring language, mobile lifecycle,
accessibility APIs, clipboard and multiline editing, virtual lists, GPU texture
embedding, OS-specific motion profiles, and a stable 1.0 compatibility promise
remain follow-up work. The JSON contract and named-action boundary must remain
usable by those frontends.

## Completion ledger

| Criterion | Status | Evidence |
| --- | --- | --- |
| Reusable authoring | Implemented, not interactively reviewed | `examples/control_center.rs` compiles as a non-Todo public API consumer on macOS, Linux, and Windows targets. |
| Shared tree | Incomplete | v13 schema round-trip, action lookup, and serialized press/change/submit events (including Japanese text) are tested through the same helper used by the window runtime. The Python-generated six-node v13 tree is checked against the Rust host's headless deserializer/version path; live window interaction and response updates still need an end-to-end pass. |
| Desktop primitives | Incomplete | Renderer implementations, SVG/image support, and parent-constrained text reflow are present; the full primitive set has not had acceptance-level visual and interaction review. |
| Window and input | Incomplete | Physical-to-logical resize/pointer conversion at 1.5x, 2x, and below 1x, sub-1x raster scale, Japanese IME preedit/commit translation and submit suppression during composition, grapheme-safe selection/editing and end-of-text cursor handling, control-character filtering, clipped single-line horizontal scrolling, nested scroll range, wheel movement with post-scroll hit testing, and pointer focus/Tab order are unit-tested; live OS IME and resize behavior still need manual validation. |
| Evidence | Incomplete | 27 unit tests and `cargo check --all-targets` pass on aarch64 macOS; the Python-generated v13 tree is accepted by the headless Rust host. Earlier cross-target checks passed for x86_64 Linux and x86_64 Windows MSVC before this layout-constraint change. Native runtime checks on Linux/Windows and compact-window visual reviews remain. |
