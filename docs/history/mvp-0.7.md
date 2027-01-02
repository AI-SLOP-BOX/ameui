# Ame Language Core MVP 0.7

## Product outcome

An application author can describe a UI in `.ame` and use it from Java,
JavaScript, Go, Rust, Python, C++, or another host. Ame owns presentation,
layout, input, and rendering. The host owns domain rules, persistence, network
services, and application lifecycle. Rust can embed the native UI runtime;
C++ can use the versioned C ABI for compile/value/event exchange, while any
host can use the JSON Lines bridge to the native window runtime. `amec run` is a
development preview host, not a required application VM. The shared `ViewTree`
is a versioned backend format and is not the user-facing language.

The project remains under its permissive MIT OR Apache-2.0 license. This
milestone must not introduce a paid runtime, per-seat fee, or proprietary
compiler dependency.

## Acceptance criteria

1. **Language source:** a documented `.ame` grammar describes desktop window
   constraints, typed host bindings, declarative views, named host events, and
   the intentionally small presentation-local expressions. Diagnostics have
   source locations.
2. **Executable vertical slice:** a `.ame` UI compiles to a `ViewTree`; the
   host receives a named event, updates a typed binding, and builds the changed
   tree. This is exercised headlessly without opening or resizing a window.
3. **Desktop-first UI:** width/height and minimum window constraints are
   declared by the language; the first reference app uses adaptive stack
   layout and works at compact and wide logical viewport sizes.
4. **Rust integration:** a supported Rust API can load a source program, build
   its view, invoke named actions, and inspect window configuration without
   parsing the JSON tree by hand.
5. **C++ integration:** a versioned C ABI and checked-in C header expose compile,
   action dispatch, view serialization, error retrieval, and safe destruction.
   A C++ smoke test links to the produced shared library and runs the counter.
6. **Cross-OS and licensing:** the language/runtime library compiles for
   Windows, macOS, and Linux; the source and FFI contract use only dependencies
   compatible with the repository's MIT OR Apache-2.0 license.
7. **Release gate:** positive and negative compiler fixtures, Rust and C++
   integration tests, format checks, and cross-target compile checks pass.

## Explicitly after 0.7

Imports/modules, user-defined types, generic functions, async/await, package
management, native installers, Go/Python embedding SDKs, mobile targets,
advanced editor tooling, live preview/hot reload, production hardening profiles
(accessibility, localization coverage, layout guarantees, and dependency
policies), and a compatibility promise for the language grammar remain later
milestones. The accepted 0.7 subset must leave room for them.

## Completion ledger

| Criterion | Status | Evidence |
| --- | --- | --- |
| Language source | Partial | `docs/ame-language.md` v0.2; typed host bindings, named host events, small local presentation actions, source-located lexer/parser/type checks |
| Executable vertical slice | Partial | `examples/host_bound_counter.ame`; Rust and C++ hosts receive `increment`, update `count`, and rebuild v20 ViewTree |
| Desktop-first UI | Partial | Language window constraints feed `AmeRuntime: App`; `amec run` opens native runtime; adaptive breakpoints are not in the subset yet |
| Rust integration | Partial | `compile`, typed binding updates, action polling, `view_tree`, and mixed Rust/Ame trees; covered in `tests/ame_language.rs` |
| C++ integration | Partial | `include/ame_ui.h`, C ABI, typed setters/getters, event polling, and `tests/embedding/run_cpp_smoke.sh` |
| Cross-OS and licensing | In progress | |
| Release gate | In progress | Rust and C++ smoke checks run locally; full regression and Windows/macOS/Linux target checks remain |
