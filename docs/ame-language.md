# Ame language, version 0.9

Ame's user-facing language is `.ame`: it describes UI, layout, presentation
bindings, and named user events. Application rules and service integration
stay in Java, JavaScript, Go, Rust, Python, C++, or another host language. Ame
does not add a general-purpose application VM or package ecosystem. Its native
runtime is the GUI renderer and input/layout backend. Rust can embed that
runtime directly; other hosts can exchange typed values and events over the C
ABI or run an `.ame` program through the native JSON Lines host.

This specification is split into topical pages under `docs/language/`.

## First executable subset

See [`language/first-steps.md`](language/first-steps.md) — minimal runnable programs and the current implementation commands.

## Grammar subset

See [`language/grammar.md`](language/grammar.md) — the accepted grammar subset, editions, and version reporting.

## Two-way controls and local state

See [`language/state-and-actions.md`](language/state-and-actions.md) — state types, actions, host events, selection groups, and two-way controls.

## Right-to-left and BiDi text

See [`language/bidi.md`](language/bidi.md) — current right-to-left and BiDi text behaviour and limits.

## Semantics and boundaries

See [`language/widgets.md`](language/widgets.md) — semantics and options for the built-in `.ame` widgets.

## Compiler pipeline

See [`language/runtime-and-compiler.md`](language/runtime-and-compiler.md) — native host protocol, `amec` tooling, diagnostics, and the compiler pipeline.

## Try the current implementation

See [`language/runtime-and-compiler.md`](language/runtime-and-compiler.md) — native host protocol, `amec` tooling, diagnostics, and the compiler pipeline.

## Topical pages

- [First executable subset](language/first-steps.md) — minimal runnable programs and the current implementation commands.
- [Grammar subset](language/grammar.md) — the accepted grammar subset, editions, and version reporting.
- [State, actions, and two-way controls](language/state-and-actions.md) — state types, actions, host events, selection groups, and two-way controls.
- [Right-to-left and BiDi text](language/bidi.md) — current right-to-left and BiDi text behaviour and limits.
- [Widget semantics](language/widgets.md) — semantics and options for the built-in `.ame` widgets.
- [Types, components, and imports](language/types-and-components.md) — components, constants, records, conditionals, optionals, imports, and pure functions.
- [Layout and containers](language/layout-and-containers.md) — containers, sizing, alignment, grids, and layout primitives.
- [Controls, pickers, and navigation](language/controls-and-pickers.md) — buttons, pickers, pagination, tables, switches, and navigation controls.
- [Effects, materials, and motion modifiers](language/effects-and-motion.md) — materials, visual modifiers, motion effects, and hover/offset helpers.
- [Runtime, host protocol, and compiler pipeline](language/runtime-and-compiler.md) — native host protocol, `amec` tooling, diagnostics, and the compiler pipeline.
- [Window presentation and accessibility](language/window-and-accessibility.md) — window hints, custom controls, haptics, canvas slots, and accessibility semantics.
