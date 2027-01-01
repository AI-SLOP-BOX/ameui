# AmeUI Architecture & Cleanup Plan (2026-12-22)

Baseline: `main` at `fbde575976578be0ddcce1246e3d7727995e79f6`.

This note consolidates the current PR stack merge order, concrete designs for
open issues `#570` and `#573`, the dependency map for archiving root-level
history Markdown files, and the incremental plan for narrowing the public API
surface of `ame-ui`.

## 1. Open PR stack merge order (`#565`–`#579`)

1. **Build & CI unblocking first**
   - `#565`: refresh `Cargo.lock` and restore `MeasureInteraction::Hover/Scrub` arms (`#483`).
   - `#568`: restore missing closing `}` in `schemas/ame-view-tree.schema.json` and rename `tools/req385_webgpu_smoke.py` → `tools/webgpu_smoke.py`.
   - `#577`: update `scripts/acceptance.sh` and `scripts/check_examples.sh` from `--test req547_cli` → `--test cli_ime_escape`.
2. **Rename & stale-reference cleanup**
   - `#566`: rename remaining 27 `tests/measurement/req*.rs` files and update `tests/measurement.rs`.
   - `#567`: rename `examples/req540_repro.ame`, `examples/req545_repro.ame`, and `tests/fixtures/req685_timeline.ame`.
   - `#569`: update 3 stale `tests/measurement/req*.rs` doc-comment references in `src/`.
   - `#571`: drop `req` prefixes from inline virtual `.ame` filenames/app names in 6 `src/` files.
   - `#572`: rename `req748_probe.ame` → `quality_probe.ame` in `src/bin/amec/measure/quality_audits.rs`.
3. **Independent docs fixes (safe in any order)**
   - `#575`: document plain `--assert-text` / `--assert-text-contains` form and matching source in `amec measure --help` (docs half of `#570`).
   - `#576`: update stale `req*` references in `README.md` and `ACCEPTANCE.md`.
   - `#578`: align stale `[features]` comments in `Cargo.toml` and `src/infra/feature_presets.rs` with wired optional dependencies.
   - `#579`: fix broken relative link (`../performance-baselines.md` → `performance-baselines.md`) and heading anchor in `docs/quality-gate.md`.

`#574` (`--output quiet`) is already implemented and documented on `main` (`fbde5759`); rebuilding `amec` from `main` resolves the stale 2026-12-14 binary mismatch.

## 2. Issue `#570` — `--assert-text` truncated label matching

- **Verified cause**: `src/bin/amec/measure/assertions.rs:57-58` matches only against `node.label` and `node.accessibility_name`. Because `report.nodes[].label` is truncated (~48 chars + `…`) for display, exact matches and substrings past the 48-char prefix return `found_count: 0`.
- **Proposed change (after `#565`)**:
  1. Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub full_text: Option<String>` to `HeadlessNodeMeasurement` (keep `label` truncated for display compatibility).
  2. Update `src/bin/amec/measure/assertions.rs:57-58` to match `node.full_text.as_deref().or(node.label.as_deref())` and `node.accessibility_name.as_deref()` for both `--assert-text` and `--assert-text-contains`.
  3. Add regression tests covering the 81-char probe from `#570`: exact match, post-48-char substring match, and short untruncated text.

## 3. Issue `#573` — `CommandPalette` invisible to headless measurement

- **Verified state**: `src/view/controls/command_palette.rs` models `CommandEntry { id, label, hint, disabled, category, icon }` and `CommandPaletteView { commands, action_id, placeholder, autofocus, ... }`, but `amec measure` currently reports only a single opaque `CommandPalette` bounding box with no child text/a11y nodes or interactive targets.
- **Proposed change (after `#565`)**:
  1. Register the query input as a focusable/typable child target with `placeholder` (when empty) or the current query string as its accessible name / label.
  2. Register each visible `CommandEntry` row as a clickable button/list-item child node carrying `entry.label` (plus `hint` / `category` in `accessibility_name` where present) and preserving `disabled` state.
  3. Add regression tests with localized JP/EN placeholders and entries asserting `--assert-text`, `--dump-a11y`, and `--list-targets` return nodes inside the palette bounds.

## 4. Root history Markdown archival (`~1.7 MB` → `docs/history/`)

Seven history files live at repo root:
- `REQUESTS.md` (393 KB)
- `request.md` (68 KB)
- `リクエスト.md` (530 KB)
- `リクエスト履歴.md` (662 KB)
- `要望.md` (59 KB)
- `リクエスト-2026-10-25-from-ai-slop-family.md` (35 KB)
- `リクエスト-2026-11-13-from-ai-slop-family.md` (9 KB)

Scanning `scripts/`, `.github/`, `src/bin/amec/`, `README.md`, `ACCEPTANCE.md`, `DESIGN.md`, `docs/mvp-1.0.md`, and `docs/roadmap-status.md` found **4 reference lines** that must be updated when moving these files into `docs/history/`:
- `ACCEPTANCE.md:46` (`リクエスト.md`)
- `ACCEPTANCE.md:47` (`リクエスト履歴.md`)
- `README.md:200` (`リクエスト履歴.md`)
- `docs/roadmap-status.md:88` (`../リクエスト履歴.md` → `history/リクエスト履歴.md`)

Note: move with `git mv` locally in a single commit rather than rewriting megabytes via REST API payloads.

## 5. Public API surface & editor tooling notes

- `src/` contains **201 files and 43 directories**; `src/lib.rs` exports **164 `pub mod` items vs. 1 private `mod`**. Before making breaking visibility changes, classify core UI modules (`app`, `lang`, `view`, `widgets`, `theme`) vs. internal/utility modules (`audio_dsp`, `blue_noise`, `crdt_text`, `crash_recovery`, `backup`, `atomic_file`) in `docs/architecture.md` and apply `#[doc(hidden)]` incrementally.
- `amec lsp --stdio` already exists (`src/bin/amec/lsp.rs` calling `ame_ui::lsp_server::run_stdio()`), and `editors/README.md` documents Zed, VS Code/Cursor, Neovim, Helix, and Emacs setup. The remaining DX gap is packaging a standalone editor extension instead of requiring users to build `amec` and wire JSON manually.
