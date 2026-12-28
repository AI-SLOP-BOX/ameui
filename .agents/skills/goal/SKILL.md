---
name: goal
description: Long-running autonomous execution loop for completing every open issue, build check, or deliverable without stopping early. Use when the user asks to finish everything thoroughly (e.g. /goal).
---

# Goal Execution Loop

Run autonomously until **every concrete deliverable is genuinely complete and verified**.

## Rules

1. **Do not stop early** to ask "what next?" or give partial progress reports while concrete work remains.
2. **Batch efficiently**: inspect related items together, patch cleanly in one pass, format, test, and merge.
3. **Real evidence only**:
   - Build and test on the designated remote/CI host (for `ameui`: `aislopbox@orenopc`, `CARGO_TARGET_DIR=/home/aislopbox/work/ameui-test-target`).
   - Run `rustfmt --edition 2024 --config skip_children=true` on modified Rust files.
   - Verify targeted `cargo test --lib -- <module>::` passes before merging.
   - For GUI changes, capture and inspect real rendered screenshots (`amec measure --snapshot`).
4. **No fake closes**: never close an issue or claim completion without merged code and actual verification output. If an issue conflicts with an existing public contract or pin test, either add a non-breaking API or report the exact tradeoff clearly.
5. **Clean PR flow**:
   - Branch from `main`, push minimal targeted changes, create PR, squash-merge, and delete branch.
   - Re-check `gh issue list --state open` after merging.
6. **Exit criteria**:
   - All targeted deliverables/issues are merged and verified.
   - Only then summarize concisely with exact PR numbers and test counts.
