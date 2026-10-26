# Ame UI Desktop Editing Kit MVP 0.3

## Product outcome

A developer can build a text-centric desktop application with Ame UI: a native
Rust consumer and a JSON-driven host share the same multiline editor, layout,
theme, focus, and action behavior. A small Notes example demonstrates the public
framework API. This milestone extends the Desktop App Kit; it does not replace
or waive any acceptance criteria from [MVP 0.2](mvp-0.2.md).

## Acceptance criteria

1. **Multiline editing:** a controlled `TextArea` supports wrapped text, vertical
   scrolling, grapheme-safe caret and selection, keyboard navigation, Japanese
   IME preedit/commit, and resize without losing selection or composition.
2. **Editing commands:** focused text controls support copy, cut, paste, undo,
   and redo. Undo restores text and selection; consecutive typing is grouped
   into useful undo steps; a new edit clears the redo branch; history is bounded.
   Shortcut mapping follows the host platform (Command on macOS, Control on
   Windows/Linux), with IME composition taking precedence.
3. **Shared-host parity:** the versioned tree represents `TextArea` and stable
   named change/submit actions. Rust callbacks and the JSON host report the same
   values, and shared conformance fixtures cover valid and rejected updates.
4. **Reusable visual controls:** public layout and style APIs can express fill,
   alignment, spacing, and distinct hover/focus/pressed/disabled states without
   application-specific drawing. Theme changes update those states coherently.
5. **Reference application:** a small Notes app is built only from public Ame UI
   APIs. It can create, select, search, edit, and delete notes, and demonstrates
   multiline input, keyboard focus, clipboard/undo, responsive layout, and light
   and dark themes. Note-specific behavior stays in the example.
6. **Release evidence:** all inherited MVP 0.2 criteria remain satisfied;
   automated tests cover editor and protocol behavior; Linux, macOS, and Windows
   builds pass; native interaction is exercised on available hosts, and missing
   host evidence is called out explicitly. Offscreen screenshots cover compact
   and ordinary window sizes without manipulating the user's active desktop.

## Explicitly after 0.3

Mobile lifecycle, accessibility tree/actions, virtual lists, drag/drop, GPU
texture embedding, asynchronous asset providers, `.ui`, and polished Python/Go/
C++ SDKs remain later milestones. The JSON host must still be useful for a
non-Rust producer and preserve a stable, language-neutral action contract.

## Completion ledger

| Criterion | Status | Evidence |
| --- | --- | --- |
| Multiline editing | In progress | Versioned `TextArea` in the current v19 tree is available through Rust view construction and the macro, validates height limits, preserves line breaks, and uses cosmic-text layout for wrapped pointer hit testing, selection spans, caret, and IME positioning. IME enabled state is separated from active preedit; only an active composition suppresses editor shortcuts, and focus loss or IME disable cancels transient preedit without changing committed text or selection. Focus loss now also clears the runtime's IME-enabled flag until the OS enables it again on focus return. When a controlled value is replaced externally, editor state now moves to the new value and clears stale IME composition and undo history. Tests cover Japanese TextArea preedit positioning, selection replacement on commit, cancellation on both the renderer and app focus-loss path, undo restoration, and an offscreen width change while a Japanese composition and non-empty selection remain active. Its own wheel scroll is bounded, hands wheel input to an ancestor at its edge, renders only the viewport, and keeps the focused caret visible. Up/Down traverse visual wrapped rows while preserving the preferred x position; Home/End target visual wrapped-row edges and Control/Command+Home/End target document boundaries; horizontal movement stays grapheme-safe. Native IME/resize acceptance still needs runtime verification. |
| Editing commands | In progress | Single-line fields now have OS text clipboard copy/cut/paste, with Command shortcuts on macOS and Control shortcuts on Windows/Linux. Control+Arrow (Windows/Linux) and Option+Arrow (macOS) move by word; the same platform word modifier deletes a word. Command+Arrow moves to the logical line edge in multiline fields and the field edge in single-line inputs; Control/Command+Home/End still move to document boundaries. Cut only deletes after a successful clipboard write, and failures are application events. Undo/redo snapshots are bounded by 100 entries and 1 MiB per history stack, restore cursor/selection, group consecutive typing until navigation or 750 ms idle, and clear redo after a new edit. TextArea shares the editor selection and clipboard path. Fake-clipboard tests cover selection, copy, cut, paste, failed cuts, IME suppression, and platform mapping; native clipboard behavior still needs host runtime verification. |
| Shared-host parity | In progress | v19 schema and Rust validation include cross-axis alignment, disabled checkboxes, TextArea height, and named change/submit actions. The Python frontend emits aligned/conditional trees, typed controls, stable keyed rows, and routes named actions. Shared tree/action fixtures are consumed by both the Python validator and Rust JSON host; valid representative trees and typed actions pass, while duplicate IDs/paths, unsupported versions, malformed controls, and invalid action values are rejected. Native window event round-trip still needs runtime verification. |
| Reusable visual controls | In progress | Buttons and checkboxes expose `.disabled(bool)` in builders and `view!`, serialize it in v18, skip disabled pointer/focus/keyboard activation, and render distinct disabled and pressed palettes. Pointer activation fires on release inside the original control; Enter and Space show pressed feedback and activate focused controls; checkbox state uses the same interaction states. `View::align(CrossAlignment)` and macro syntax `Align(End) { ... }` provide cross-axis alignment in Rust and the shared tree; `MaxWidth` fills available width up to a cap, while `Spacer` consumes remaining stack space. Vertical scroll regions fill the available parent width, text nodes cap their intrinsic width to their parent, and measurement uses the same word-or-glyph wrapping as painting. This fixes clipped Latin descriptions in narrow note-list rows; layout tests and regenerated compact/desktop Vello previews cover the case. Text shaping/measurement caches discard content from replaced trees, and measurement strings use an 8 MiB cache budget. Hover/focus customization beyond the built-in button theme and native interaction review remain. |
| Reference application | In progress | `examples/notes.rs` uses only public Ame UI APIs for note creation, selection, title/body editing, title/body search, deletion, multiline editing, Tab focus order, global clipboard/undo shortcuts, and app-wide light/dark themes. Example tests build the TextArea/search tree, verify body search and theme selection, invoke actual title/body/create/select/delete callbacks, and exercise compact mode. The `If` branch keeps node identity separate across responsive layouts. `examples/render_notes.rs` renders compact light, desktop light, and desktop dark frames through Vello; all three were visually reviewed offscreen. Content is intentionally in-memory; native interaction is still pending. |
| Inherited MVP 0.2 | In progress | See the [MVP 0.2 completion ledger](mvp-0.2.md). |
| Release evidence | In progress | `cargo test --all-targets` passes; `cargo check --all-targets` succeeds for aarch64 macOS, x86_64 Linux, and Windows MSVC. The Python v19 producer stream accepts the valid tree and rejects malformed JSON and unsupported version 999. The 120-sample offscreen resize benchmark reports 6.49 ms median / 6.87 ms p95 including GPU completion. Native interaction, native IME/clipboard behavior, and hosted CI remain to be verified. |
