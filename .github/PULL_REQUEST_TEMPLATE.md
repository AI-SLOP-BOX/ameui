## Summary

<!-- What changed and why? Reference any related Issue(s), e.g. Fixes #123. -->

## Type of change

- [ ] Bug fix
- [ ] Feature
- [ ] Refactor / rename
- [ ] Docs / CI / tooling

## Verification

<!-- Note what you actually ran (and explicitly mention anything not run locally). -->

- [ ] `cargo test --offline --lib` (if Rust code changed)
- [ ] Relevant integration target(s) (`measurement`, `codegen_cli`, `cli_e2e`, `cli_ime_escape`, `acceptance_dead_capability`)
- [ ] `bash scripts/check_examples.sh` or `amec check` / `amec measure` (if `.ame`, examples, or CLI changed)
- [ ] `python3 scripts/check_adapter_versions.py` (if `ViewTree::CURRENT_VERSION` or `HOST_PROTOCOL_VERSION` changed)
- [ ] Docs-only change (no code/tests affected)

## Checklist

- [ ] New `.rs` files stay at or under the 800-line budget (`ACCEPTANCE.md` C6)
- [ ] New filenames are descriptive (no `req<N>_` prefixes)
- [ ] No unrelated `Cargo.lock` churn included
