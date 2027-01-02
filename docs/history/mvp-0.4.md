# Ame UI Python Frontend MVP 0.4

## Position in the roadmap

MVP 0.4 starts after the desktop editing foundation in
[MVP 0.3](mvp-0.3.md) is accepted. It is the first non-Rust application kit;
it does not claim that Go, C++, `.ui`, or every language is already supported.

## Product outcome

A Python developer can build and run a small native desktop application with
Ame UI's shared view tree. Python owns application state and action handling;
the existing Rust runtime owns native windows, layout, input, and rendering.
The result is a usable Python frontend with documented installation and a
reference Notes app, not a hand-authored JSON demonstration.

## Acceptance criteria

1. **Python package:** an importable, dependency-light Python package builds
   common nodes and serializes the current versioned tree. Callers do not have
   to hand-write node IDs, paths, or tagged JSON objects.
2. **Action contract:** buttons, checkboxes, text fields, and text areas emit
   named actions with stable IDs and JSON-typed values: boolean for checkbox
   state, string for text, and no value for button activation. Python can update
   its model and send a replacement tree without restarting the native host.
3. **Host protocol:** a documented JSON Lines protocol reports its supported
   protocol and tree versions, accepts valid updates, rejects malformed or
   unsupported trees without terminating the window, and emits normalized,
   typed action events. Stdout is reserved for protocol records; diagnostics go
   to stderr. Host-level semantic theme changes use a typed `set_theme` input
   record, separate from the language-neutral view tree.
4. **Reference application:** a Python Notes app can create, select, search,
   edit, and delete notes using only the Python package and shared host. It
   demonstrates multiline editing, keyboard focus, themes, and state updates.
5. **Conformance:** shared fixtures cover valid trees, invalid versions,
   duplicate IDs/paths, malformed values, and action payloads. Python producer
   tests and Rust host checks consume the same fixtures.
6. **Run and release path:** a developer can launch the already-built host from
   Python without invoking `cargo run`; setup, build, and run steps are written
   down. CI checks Python syntax/package behavior and builds the native host for
   macOS, Linux, and Windows targets.
7. **Inherited foundation:** MVP 0.3 remains accepted, and native interaction
   evidence is recorded separately from compilation and headless protocol tests.

## Explicitly after 0.4

Go and C++ frontends, `.ui` source files, automatic language bindings, mobile,
and a stable public ABI remain later milestones. The Python package must use the
language-neutral tree and event contract so those frontends do not require a
second rendering runtime.

## Completion ledger

| Criterion | Status | Evidence |
| --- | --- | --- |
| Python package | Complete | `python/ame_ui` provides standard-library builders, shared-tree validation, contract range/type checks, automatic preorder IDs/slot paths (including conditional branch identities), keyed `ForEach` identities, a typed `Action` record, host-ready/action parsers, theme controls, v19 image fit modes, and `JsonHost` for process ownership, handshake validation, tree/theme sends, JSONL event decoding, and bounded shutdown. All 23 Python tests pass. The current wheel builds, installs in a clean virtual environment, and emits a v19 cover-mode tree. |
| Action contract | In progress | Rust `ActionInvoked` events serialize checkbox values as JSON booleans, text values as strings, and omit button values. Python parses those values without string coercion; the Notes and JSON host examples route actions by name. Shared action fixtures are consumed by both implementations, and the Python-created v19 tree is accepted by the Rust host. Native window event round-trip remains unverified. |
| Host protocol | In progress | The ready record reports protocol v2 and tree v19 separately; `JsonHost` rejects incompatible handshakes and malformed stdout, and its tests cover tree/theme sends and process shutdown. Rust keeps protocol output on stdout and writes invalid-update diagnostics to stderr. Python-to-Rust headless validation accepts a valid tree, rejects malformed JSON/version 999, then accepts a later valid tree. Native window launch/action round-trip remains unverified. |
| Reference application | In progress | `examples/python_notes.py` builds a v19 Notes tree through the Python package and routes create/select/search/title edit/body edit/delete actions into a Python-owned model. It toggles the native host's semantic light/dark palette through `set_theme`; automated model/protocol tests cover this path. Native-window interaction remains unverified. |
| Conformance | Complete | `tests/fixtures/view-tree-v19.json` and `tests/fixtures/actions-v2.json` cover valid payloads, unsupported versions, duplicate IDs and paths, invalid widget values, image fit modes, typed action values, and malformed actions. Python serialization/parsing tests and Rust host tests consume these same fixtures. |
| Run and release path | In progress | Both Python examples launch a prebuilt native executable without invoking Cargo at runtime and share the package's `JsonHost` process/protocol client. `AME_UI_HOST` supports packaged/custom host paths; `AME_UI_PROFILE` selects debug/release. CI links the host for Linux, macOS, and Windows. Current-source wheel build and clean-virtualenv import pass; packaged-host launch and native-window interaction remain unverified. |
| Inherited MVP 0.3 | In progress | See the [MVP 0.3 completion ledger](mvp-0.3.md). |
