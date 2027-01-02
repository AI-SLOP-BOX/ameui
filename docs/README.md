# AmeUI v1.0 Documentation — Single Entry Point

Start here. Every AmeUI guide is reachable from the eight canonical topics
below; everything else in `docs/` is a reference page or a historical snapshot
that is linked from this page. The product boundary is
[Ame UI 1.0](mvp-1.0.md) and the current implementation status is tracked in
[roadmap-status.md](roadmap-status.md).

## 1. Quickstart

- [getting-started.md](getting-started.md) — 5-minute setup, first `amec`
  commands, editor LSP pointer, and embedding paths.
- [ame-language-quickstart.md](ame-language-quickstart.md) — scannable `.ame`
  primer before the full specification.
- [cli-reference.md](cli-reference.md) — `amec` subcommands and flags used by
  the docs, editor setup, and verification scripts.
- [../editors/README.md](../editors/README.md) — `amec lsp --stdio` setup for
  Zed, VS Code/Cursor, Neovim, Helix, and Emacs.
- [troubleshooting.md](troubleshooting.md) — known current issues on `main`
  and workarounds.

## 2. Architecture

- [architecture.md](architecture.md) — product direction, two-workflow model,
  versioned `ViewTree` contract, and the shared runtime pipeline.
- [codebase-map.md](codebase-map.md) — directory and module map.
- [schema-compatibility.md](schema-compatibility.md) — `ViewTree` and host
  protocol versioning rules.
- [history/architecture-audit-2026-12.md](history/architecture-audit-2026-12.md) — PR stack
  order, open designs, and the cleanup plan.
- [../DESIGN.md](../DESIGN.md) — visual system design notes.
- [../ACCEPTANCE.md](../ACCEPTANCE.md) — acceptance criteria (C1–C7).

## 3. Widget Catalog

- [widget-catalog.md](widget-catalog.md) — every built-in `.ame` widget
  grouped by role, plus modifiers and the machine-readable catalog surface
  (`amec schema`).
- [design-archetypes.md](design-archetypes.md) — visual design archetypes and
  component conventions.
- [design-tokens.md](design-tokens.md) — named tokens and general property
  transitions.
- [navigation-and-fonts.md](navigation-and-fonts.md) — navigation transitions
  and embedded fonts.
- [assets.md](assets.md) — shipped and example assets.
- [ame-language.md](ame-language.md) — full `.ame` grammar, semantics, and
  compiler pipeline.

## 4. Layout & Motion

- [layout.md](layout.md) — container sizing, expansion, intrinsic sizing, and
  coordinate rules.
- [motion.md](motion.md) — transitions, springs, stagger, exit presence, and
  reduced-motion rules.
- [yureru-layout-patterns.md](yureru-layout-patterns.md) — layout pattern
  notes cross-referenced from the layout engine.

## 5. Canvas & Gestures

- [canvas-and-gestures.md](canvas-and-gestures.md) — Canvas slots, pointer
  routing, native multi-touch gestures, drag/drop, and feel modifiers.
- [custom-canvas.md](custom-canvas.md) — host-rendered GPU content in a
  `Canvas` slot: textures, text, accessibility items, and limits.
- [desktop-interaction.md](desktop-interaction.md) — desktop pointer,
  keyboard, focus, scrolling, and window interaction defaults.

## 6. Testing with `amec`

- [testing-guide.md](testing-guide.md) — `amec measure` quality audits,
  `amec record`, and required Cargo test targets.
- [cli-reference.md](cli-reference.md) — scenario/dry-run flags, `amec schema`,
  and `amec measure --list-targets`.
- [quality-gate.md](quality-gate.md) — continuous fuzz, coverage, and
  visual-regression policy models.
- [performance-baselines.md](performance-baselines.md) — performance policy
  foundations and recorded baselines.
- [accessibility-verification.md](accessibility-verification.md) — AccessKit
  runtime verification.
- [ime-clipboard-verification.md](ime-clipboard-verification.md) — IME
  composition and clipboard runtime verification.
- [manual-qa-checklist.md](manual-qa-checklist.md) — real-device accessibility
  and mobile checks.
- [mobile-smoke-tests.md](mobile-smoke-tests.md) — Android/iOS smoke-test
  checklist.

## 7. Platform Embedding

- [platform-embedding.md](platform-embedding.md) — pick a host path and find
  the platform-specific guide.
- [host-adapters.md](host-adapters.md) — Rust, C/C++, and JSON Lines host
  adapters and version sync.
- [mobile-adapters.md](mobile-adapters.md) — mobile reference adapters.
- [ios.md](ios.md) — iOS host integration.
- [android.md](android.md) — Android host integration.
- [web-wasm.md](web-wasm.md) — browser/WASM host, DOM event mapping, and the
  `amec new --web` starter.
- [platform-native-backends.md](platform-native-backends.md) — native mobile
  backends.
- [platform-content-backends.md](platform-content-backends.md) — file and
  content backends with manual verification steps.
- [network-images.md](network-images.md) — bounded network image loading.

## 8. Migration & Stability Policy

- [stability-policy.md](stability-policy.md) — public API tiers, Cargo feature
  policy, versioned wire contracts, deprecation rules, and v1 migration steps.
- [../CHANGELOG.md](../CHANGELOG.md) — released and unreleased changes.
- [mvp-1.0.md](mvp-1.0.md) — single practical Ame UI 1.0 product target.
- [roadmap-status.md](roadmap-status.md) — per-area 1.0 implementation status.
- [history/](history/) — archived 0.x snapshots (`mvp-0.1.md`–`mvp-0.8.md`),
  requirement history, and older schema snapshots.

## Reference & project records

- [history/implementation-inventory-2026-11-22.md](history/implementation-inventory-2026-11-22.md)
  — earlier implementation snapshot.
- [history/req-204-aot.md](history/req-204-aot.md) — AOT design note.
- [history/req-231-incremental-lowering.md](history/req-231-incremental-lowering.md) —
  incremental lowering design note.
- [licensing.md](licensing.md) — licensing overview.
- [supply-chain.md](supply-chain.md) — dependency and build records.
- [../CONTRIBUTING.md](../CONTRIBUTING.md) — repo conventions and PR
  verification checklist.
- [../SECURITY.md](../SECURITY.md) — security policy.
