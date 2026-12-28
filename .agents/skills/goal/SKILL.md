---
name: goal
description: Autonomous, high-rigor execution loop for completing complex or multi-step goals end-to-end without stopping prematurely. Use when the user expects thorough, self-directed completion backed by real verification.
---

# Goal — Autonomous High-Rigor Execution

Complete every concrete deliverable in the user's request with real verification. Do not stop early for partial progress reports or unnecessary check-ins.

## Operating Loop

1. **Frame the exact finish line**
   - Extract every explicit deliverable, constraint, and acceptance criterion.
   - Distinguish between confirmed facts, assumptions, and open decisions.

2. **Work in focused batches**
   - Group related reads, edits, checks, and tests so progress is steady and reviewable.
   - Keep changes minimal and scoped to the task. Avoid unrelated refactors.

3. **Verify with real evidence**
   - Run the project's actual formatter, compiler, tests, linters, or visual checks in the appropriate environment.
   - Never report a fix as done based only on reading code or assuming it should work.
   - For UI work, inspect actual rendered output at the target viewport and scale.

4. **Be honest about failures and tradeoffs**
   - If a test fails, fix the root cause instead of weakening the test or hiding the failure.
   - If a requested change conflicts with an existing public contract or pinned test, choose the cleanest non-breaking path or surface the exact tradeoff clearly.
   - Never fabricate completion, fake-close issues, or skip verification silently.

5. **Leave the repository clean**
   - Integrate changes through clean, descriptive commits or PRs.
   - Remove temporary files and stale branches.
   - Re-check the final state (tests, open issues, build status) before declaring completion.

## Reporting

When finished, give a concise factual summary containing:
- What changed (files, PRs, or commits)
- What was verified (exact commands and pass/fail counts)
- Any remaining known issues or follow-ups, stated plainly
