# Troubleshooting (Known Issues on `main`)

Practical notes for issues currently open on `AI-SLOP-BOX/ameui` as of
2026-12-22/23.

## `amec` fails to build on `main` (`#483`)

- **Symptom**: `Cargo.lock` out of date, `validate_knob` arity mismatch, or
  missing `MeasureInteraction::Hover` / `Scrub` match arms.
- **Status**: Tracked in `#483`; fix is in open PR `#565`.

## `schemas/ame-view-tree.schema.json` fails JSON parsing

- **Symptom**: `validate_schema` fails with `EOF while parsing an object` at
  column 58204.
- **Cause**: Missing closing `}` at EOF on `main` (`fbde5759`).
- **Status**: Fixed in open PR `#568`.

## `scripts/acceptance.sh` / `scripts/check_examples.sh` fail on `req547_cli`

- **Symptom**: `cargo test --test req547_cli` fails because the target no
  longer exists.
- **Cause**: PR `#563` renamed `tests/req547_cli.rs` →
  `tests/cli_ime_escape.rs`.
- **Status**: Fixed in open PR `#577`.

## `amec measure --output quiet` rejected (`#574`)

- **Symptom**: Older prebuilt `amec` binaries (e.g. from 2026-12-14) advertise
  `--output quiet` in `--help` but reject it at runtime.
- **Cause**: Binary/source mismatch. On `main` (`fbde5759`), `--output quiet`
  is already implemented (`src/bin/amec/measure_args_parse.rs:606-611`,
  `src/bin/amec/measure.rs:253`) and documented
  (`src/bin/amec/usage_and_tests.rs:37`).
- **Workaround**: Rebuild `amec` from `main` (after `#565`).

## `--assert-text` / `--assert-text-contains` misses text past ~48 chars (`#570`)

- **Symptom**: Exact matches or substrings beyond the first ~48 characters of
  a visible `Text` node return `found_count: 0`, even though the rendered
  snapshot shows the full unclipped text.
- **Cause**: `src/bin/amec/measure/assertions.rs:57-58` matches only
  `node.label` (which is truncated for display) and `node.accessibility_name`.
- **Workaround**: Match on a prefix under 48 characters until a `full_text`
  field is added (design posted on `#570`; help text clarified in PR `#575`).

## `CommandPalette` invisible to `amec measure` assertions (`#573`)

- **Symptom**: `report.nodes` reports only a single opaque `CommandPalette`
  bounding box, with no child text/a11y nodes or clickable/typable targets.
- **Status**: Tracked in `#573`; implementation design for registering the
  query input and visible `CommandEntry` rows is posted on the issue.
