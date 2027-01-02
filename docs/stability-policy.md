# Migration & Stability Policy

What "stable" means for AmeUI, which parts of the surface are covered, and how
to migrate between versions. This policy applies from the v1.0 release gate
forward; the current tree is the pre-1.0 baseline described below.

## Current baseline (pre-1.0)

- The root `ame-ui` crate is version `0.1.0` and has not shipped a stable
  1.0.0 artifact yet. Breaking changes can still land between `0.y` versions.
- The `.ame` language is documented as version `0.9`
  ([ame-language.md](ame-language.md)); the grammar is additive until 1.0 and
  existing examples are kept compiling by `scripts/check_examples.sh`.
- Wire contracts are already separately versioned: `ViewTree` schema **v80**,
  JSON Lines host protocol **v10**, C ABI **v2**, and language editions
  `AME_EDITION_LEGACY` / `AME_EDITION_2026`.
- Roadmap status and remaining release-gate work live in
  [roadmap-status.md](roadmap-status.md) and [mvp-1.0.md](mvp-1.0.md).

## 1. Public API tiers

`src/lib.rs` exposes the supported surface; everything else is tiered.

| Tier | Where | Stability |
| --- | --- | --- |
| **Stable v1** | Public root modules, types, and `pub use` re-exports in `src/lib.rs` that are not marked `#[doc(hidden)]` | SemVer-covered from 1.0.0. Breaking changes require a major version. |
| **Unstable** | The `#[doc(hidden)] pub mod unstable` tier (`src/unstable/mod.rs`) and any `#[doc(hidden)]` public module | No compatibility promise. May change, move, or disappear in any release. Safe for tooling, tests, and pure-slice helpers; not for downstream apps. |
| **Private** | `pub(crate)` and private items | Never part of the public API. |

The root surface is budgeted by `tests/public_api_surface.rs`: at most 60 root
`pub mod` declarations plus the hidden `unstable` tier. New user-facing
modules must justify a root slot; internal pure-slice modules belong under
`unstable`.

## 2. SemVer for the Rust crate

From 1.0.0 onward the workspace crates (`amec`, `ame-ui`, `ameui-color`,
`ameui-locale`, `ameui-motion`, `ameui-platform-contracts`, `ameui-resident`)
follow Cargo SemVer:

- **Major** — removals or renames of Stable v1 items, changed default behavior
  or type signatures, removed/renamed Cargo features or presets.
- **Minor** — additive items, additive optional fields, new features and
  presets, additive `.ame` grammar.
- **Patch** — fixes, documentation, dependency updates without API change.

Before 1.0.0, minor versions may include breaking changes; every intentional
break is called out in [CHANGELOG.md](../CHANGELOG.md) with the migration step.
The `unstable` tier is never covered by these rules.

## 3. Cargo features

`default = ["studio"]`. Presets and capability features are additive:

| Feature / preset | Enables |
| --- | --- |
| `minimal` | `aot-runtime` only (no compiler, watch, svg, tray, ffi, motion-fx). |
| `desktop` | `aot-runtime`, `compiler`, `svg`, `clipboard`, `tray`, `ffi`. |
| `studio` | Everything in `desktop` plus `watch` and `motion-fx` (default). |
| `aot-runtime`, `compiler`, `watch`, `svg`, `clipboard`, `tray`, `ffi`, `motion-fx` | Individual opt-in capabilities. |

Feature names and preset expansions are pinned by `src/infra/feature_presets.rs`.
Adding a capability feature is a minor change; renaming or removing one is a
breaking change. Downstream builds that disable default features rely only on
the documented per-capability feature names.

## 4. Versioned wire and FFI contracts

| Contract | Current version | Versioned artifact |
| --- | --- | --- |
| `ViewTree` JSON schema | 80 | `schemas/ame-view-tree.schema.json` + `schemas/ame-view-tree-v80.schema.json` |
| JSON Lines host protocol | 10 | `schemas/ame-host-protocol-v10.schema.json` |
| C ABI / ownership contract | 2 | `include/ame_ui.h` (`ame_ui_abi_version()`) |
| `.ame` language | 0.9 | [ame-language.md](ame-language.md); editions in `include/ame_ui.h` |

- Every schema change increments `ViewTree::CURRENT_VERSION` and adds a
  versioned snapshot; older snapshots stay under `schemas/archive/` and
  `docs/history/schemas/`. Compatibility rules are in
  [schema-compatibility.md](schema-compatibility.md).
- Every host-protocol change increments `HOST_PROTOCOL_VERSION` and updates
  the adapters in the same change; `scripts/check_adapter_versions.py` enforces
  the match.
- Breaking C ABI or ownership changes increment the ABI version and the header
  comment in `include/ame_ui.h`.
- `.ame` changes are additive where possible; existing examples and fixtures
  must pass `scripts/check_examples.sh`.
- `amec` subcommands and flags are documented in [cli-reference.md](cli-reference.md)
  and pinned by `crates/amec/src/amec/usage_and_tests.rs`.

## 5. Deprecation process

1. Mark the item `#[deprecated(since = "...", note = "...")]` for Rust APIs,
   or emit a compiler/CLI warning for `.ame` constructs and `amec` flags.
2. Add a `CHANGELOG.md` entry naming the replacement and the migration step.
3. Keep the deprecated form working for at least one minor release after its
   deprecation is announced.
4. Remove it only as a breaking change (major at ≥1.0, minor while pre-1.0)
   and list the removal in `CHANGELOG.md`.

## 6. Migrating to v1

- **From 0.x snapshots** — do not build on the records in `docs/history/`. Start
  from the [documentation entry point](README.md) and validate a checkout with
  `scripts/check_examples.sh` (or the targets in
  [testing-guide.md](testing-guide.md)).
- **From Rust `view!` only** — migrate one area at a time. Keep the existing
  `App`, window, data model, and `view!` tree, then insert
  `runtime.embedded_view()` and route `AmeEvent::ActionInvoked.action_id` to
  `runtime.invoke_action(...)`. Samples: `cargo run --example rust_ame_hybrid`
  and `cargo run --example rust_ame_search`; see
  [platform-embedding.md](platform-embedding.md).
- **From a removed or moved module** — run `cargo check --all-targets`. If the
  item was a tooling or pure-slice helper, look in the hidden `unstable` tier
  (`ame_ui::unstable`) before assuming it was deleted. Machine-readable
  catalogs: `amec schema`, `amec measure --list-targets`.
- **From one wire version to the next** — follow
  [schema-compatibility.md](schema-compatibility.md), update the adapters, and
  run `python3 scripts/check_adapter_versions.py`.
- **From one crate version to the next** — read the `CHANGELOG.md` entry for the
  version you are moving to before upgrading.

## 7. Enforcement and checks

| Check | What it guards |
| --- | --- |
| `tests/public_api_surface.rs` | Root `pub mod` budget and the hidden `unstable` tier. |
| `tests/docs_entry_point.rs` | Single docs entry point, link integrity, widget-catalog sync with `RESERVED_WIDGET_NAMES`, CHANGELOG shape. |
| `scripts/check_adapter_versions.py` | `ViewTree` schema, host protocol, and host adapter versions. |
| `src/view/tests.rs`, `src/view/tests/grp01.rs` | Schema file validity and `ame-view-tree.schema.json` ↔ versioned snapshot parity. |
| `crates/amec/src/amec/usage_and_tests.rs` | `amec` help text stays aligned with supported flags. |
| `scripts/check_file_size.py` | Source file size budgets. |
| `scripts/check_examples.sh` | Examples and `.ame` sources keep compiling and measuring. |

## 8. Not yet stable

These areas are explicitly outside the v1 stability promise until
[roadmap-status.md](roadmap-status.md) marks them done: mobile real-device
accessibility/IME automation, canvas-only scene submission and zero-copy
textures, variable-height virtual-list rows, cross-window drag/drop, and the
unstable pure-slice tier. Check [roadmap-status.md](roadmap-status.md) for the
current per-area classification.
