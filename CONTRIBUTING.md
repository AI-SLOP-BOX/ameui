# Contributing to AmeUI

Thanks for contributing to AmeUI. This guide collects the repo conventions and
verification gates enforced across `AI-SLOP-BOX/ameui`.

## Toolchain & baseline

- **Rust**: `1.90+` (`rust-version = "1.90"`, `edition = "2024"` in `Cargo.toml`).
- **Start here**: [docs/getting-started.md](docs/getting-started.md) and
  [docs/troubleshooting.md](docs/troubleshooting.md).

## Hard repo conventions

1. **800-line budget per `.rs` file (`ACCEPTANCE.md` C6)**
   Every `.rs` file outside `.git/`, `target/`, and `swift/.build/` must stay
   at or under 800 lines. `scripts/acceptance.sh` enforces this with `wc -l`.
2. **No dead capabilities (`ACCEPTANCE.md` C5)**
   Every declared capability must remain reachable from a test, example, or CLI
   entrypoint (`cargo test --offline --test acceptance_dead_capability`).
3. **Host adapter wire-version sync**
   If you change `ViewTree::CURRENT_VERSION` or `HOST_PROTOCOL_VERSION`, update
   the shipped adapters in sync and run:
   ```sh
   python3 scripts/check_adapter_versions.py --self-test
   python3 scripts/check_adapter_versions.py
   ```
4. **Descriptive filenames instead of `req<N>_` prefixes**
   Name new tests, examples, fixtures, and scripts after what they verify (for
   example `cli_ime_escape.rs`, `timeline_cli.ame`, `webgpu_smoke.py`), not
   by requirement ticket number.
5. **Scripts live under `scripts/` only**
   `scripts/` holds the gates and linters (`acceptance.sh`, `check_examples.sh`,
   `check_*.py`, `lint_invariants.py`, ...); app E2E and browser smoke runners
   live in `scripts/e2e/`. Do not add a parallel top-level `tools/` directory.
6. **Keep PRs focused and verify exact files**
   Do not bundle unrelated `Cargo.lock` churn into docs or rename PRs.

## Verification before opening a PR

Run the gate matching what you changed:

- **Rust library & integration targets**:
  ```sh
  cargo test --offline --lib
  cargo test --offline --workspace --bins
  cargo test --offline --examples
  cargo test --offline --test measurement
  cargo test --offline -p amec --test codegen_cli
  cargo test --offline -p amec --test cli_e2e
  cargo test --offline -p amec --test cli_ime_escape
  cargo test --offline --test acceptance_dead_capability
  ```
  (See [docs/testing-guide.md](docs/testing-guide.md) for headless `amec`
  audits, contrast/glyph checks, and `amec record`.)
- **Full repository gate**: `bash scripts/check_examples.sh`
- **Full acceptance bar**: `bash scripts/acceptance.sh`
- **Dependency policy** (CI job `license-audit`):
  `cargo deny check --hide-inclusion-graph advisories bans licenses sources`
- **Wasm compilation**:
  ```sh
  cargo check --locked --offline --target wasm32-unknown-unknown --lib
  cargo check --locked --offline --target wasm32-unknown-unknown --examples
  ```

## Related docs

- [ACCEPTANCE.md](ACCEPTANCE.md) — definition of done (C1–C7)
- [docs/testing-guide.md](docs/testing-guide.md) — `amec measure` audits & test targets
- [docs/architecture-audit-2026-12.md](docs/architecture-audit-2026-12.md) — open cleanup plan & API surface notes
- [editors/README.md](editors/README.md) — `amec lsp --stdio` setup for editors
