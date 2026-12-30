# AmeUI Documentation Index

A map of the documentation under `docs/` so you can jump straight to the right
guide instead of scanning 30+ files.

## Start here

- [getting-started.md](getting-started.md) — 5-minute setup, first `amec` commands, editor LSP pointer, and embedding paths *(added in PR #581)*
- [testing-guide.md](testing-guide.md) — `amec measure` quality audits, `amec record`, and required Cargo test targets *(added in PR #582)*
- [troubleshooting.md](troubleshooting.md) — known current issues on `main` and workarounds *(added in PR #581)*
- [../CONTRIBUTING.md](../CONTRIBUTING.md) — repo conventions and PR verification checklist *(added in PR #582)*
- [../editors/README.md](../editors/README.md) — `amec lsp --stdio` setup for Zed, VS Code/Cursor, Neovim, Helix, and Emacs

## Language, architecture & UI primitives

- [ame-language.md](ame-language.md) — full `.ame` language subset, grammar, semantics, and compiler pipeline
- [architecture.md](architecture.md) — engine architecture overview
- [codebase-map.md](codebase-map.md) — directory and module map
- [layout.md](layout.md) — layout engine concepts and constraints
- [motion.md](motion.md) — motion and animation primitives
- [custom-canvas.md](custom-canvas.md) — custom `Canvas` drawing
- [desktop-interaction.md](desktop-interaction.md) — desktop pointer, keyboard, and window interactions
- [navigation-and-fonts.md](navigation-and-fonts.md) — navigation and font handling
- [design-archetypes.md](design-archetypes.md) — visual design archetypes
- [assets.md](assets.md) — asset loading notes
- [yureru-layout-patterns.md](yureru-layout-patterns.md) — layout pattern notes

## Quality, compatibility & performance

- [quality-gate.md](quality-gate.md) — continuous fuzz, coverage, and visual-regression policy models
- [performance-baselines.md](performance-baselines.md) — performance policy foundations and baselines
- [schema-compatibility.md](schema-compatibility.md) — `ViewTree` schema compatibility notes
- [supply-chain.md](supply-chain.md) — supply-chain and provenance notes
- [licensing.md](licensing.md) — licensing overview
- [../ACCEPTANCE.md](../ACCEPTANCE.md) — acceptance criteria (C1–C7)

## Platforms

- [android.md](android.md) — Android build and host notes
- [ios.md](ios.md) — iOS build and host notes
- [web-wasm.md](web-wasm.md) — Web/WASM browser host, events, and `amec new --web` starter

## Roadmap, audits & history

- [mvp-1.0.md](mvp-1.0.md) — single practical Ame UI 1.0 product target
- [roadmap-status.md](roadmap-status.md) — per-area 1.0 implementation status
- [architecture-audit-2026-12.md](architecture-audit-2026-12.md) — PR stack order, `#570`/`#573` designs, and cleanup plan *(added in PR #580)*
- [implementation-inventory-2026-11-22.md](implementation-inventory-2026-11-22.md) — earlier implementation snapshot
- [req-204-aot.md](req-204-aot.md) — AOT design note
- [req-231-incremental-lowering.md](req-231-incremental-lowering.md) — incremental lowering design note
- `history/` — archived snapshots and prior `mvp-0.x` records (`mvp-0.1.md`–`mvp-0.8.md`)
