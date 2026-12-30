# Host Adapters & Embedding Guide

AmeUI separates UI authoring (`.ame`) and the versioned `ViewTree` contract
from the host language. The C ABI and JSON Lines host protocol are early
integration contracts, not stable compatibility promises.

## 1. Embedding options

| Path | Entry point / directory | Notes |
|---|---|---|
| Rust (in-process / incremental migration) | `ame_ui::lang::compile` + `runtime.embedded_view()` | Keep your existing Rust `App`, native window, and `view!`; forward `AmeEvent::ActionInvoked.action_id` to `runtime.invoke_action(...)`. Runnable sample: `cargo run --example rust_ame_hybrid`. |
| C / C++ ABI | `include/ame_ui.h` | Smoke test on macOS/Linux: `sh tests/embedding/run_cpp_smoke.sh`. |
| JSON Lines host adapters | `go/`, `java/`, `javascript/`, `kotlin/`, `python/`, `swift/` | Checked by `scripts/check_adapter_versions.py` against `ViewTree::CURRENT_VERSION` and `HOST_PROTOCOL_VERSION`. |
| Other adapter directories in repo | `dotnet/`, `ruby/`, `web/`, `zig/` | Present at repo root alongside the six adapters checked by `check_adapter_versions.py`. The `language-bindings` CI job builds the C ABI shared library and runs the dotnet, Ruby, and Zig smoke tests against it (`dotnet/smoke`, `ruby/ame_ui_test.rb`, `zig/smoke.zig`). |

## 2. Schema contract

- Current schema: `schemas/ame-view-tree.schema.json` (versioned snapshots in `schemas/` and `docs/history/schemas/`).
- Compatibility notes: [docs/schema-compatibility.md](schema-compatibility.md).
- Known issue on `main` (`fbde5759`): `schemas/ame-view-tree.schema.json` is missing a closing `}` at EOF (fixed in open PR `#568`).

## 3. Keeping adapter versions in sync

Because the shipped adapters live outside the Cargo workspace, Rust tests do
not detect version drift automatically. Whenever `ViewTree::CURRENT_VERSION` or
`HOST_PROTOCOL_VERSION` changes, update the adapters and run:

```sh
python3 scripts/check_adapter_versions.py --self-test
python3 scripts/check_adapter_versions.py
```

`scripts/check_examples.sh` runs both commands as part of the standard gate.

## 4. Custom accent & theme updates from hosts

Host `set_theme` updates accept an optional custom `accent` override (`#RRGGBB`
etc.; invalid values are rejected, omitting it preserves the default palette).
See `ACCEPTANCE.md` (REQ-713) for the pinned contract.
