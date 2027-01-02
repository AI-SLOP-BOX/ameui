# Troubleshooting (Known Issues)

Practical notes for issues currently open on `AI-SLOP-BOX/ameui` as of
2026-12-30.

## `--assert-text` / `--assert-text-contains` misses text past ~48 chars (`#570`)

- **Symptom**: Exact matches or substrings beyond the first ~48 characters of
  a visible `Text` node return `found_count: 0`, even though the rendered
  snapshot shows the full unclipped text.
- **Cause**: `crates/amec/src/amec/measure/assertions.rs` matches only `node.label`
  (which is truncated for display) and `node.accessibility_name`.
- **Workaround**: Match on a prefix under 48 characters until a `full_text`
  field is added.
