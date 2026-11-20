# REQ-231 — Incremental view-tree re-lowering: blocked-design note

**Scope.** Component-call memo landed in `a2c4cb1` (layout: `examples/memo_bench.rs`; ~99% hit-rate on the 200 identical ItemCard case). The remaining task — selectively re-lowering only the subtree whose dependencies changed — is blocked behind three decisions this project deliberately does not make alone. This note exists to name them precisely so the owner can decide in one pass.

## Decision 1 — View-tree containment: `Arc<View>` vs. Rust slot identity

Today, `build_node` mints monotonically increasing node ids and identities (`NodePath`)
for the full tree on every lowering. Any cached reuse of a subtree is safe only when
the caller knows the host won't observe a changed parent *after* the cache hit. The
currently-shipped bounds make reuse safe:

- slot-pinned identities (`child_slot(N)` / `branch(Then/Else)` / `child_key(k)`) contain
  the shape of the subtree by position, not by value;
- any cached `View::EmbeddedArc(node)` re-enters through `rebase_embedded_node`, which
  assigns fresh ids inside the re-entered subtree and relinks it to the host parent's
  slot/branch id — but it does NOT preserve any ids that addresses the *host* (e.g.,
  focus ids, cached accessibility ids, gesture snapshot refs).

To make reuse observable (instead of just safe) the tree must adopt either:

- **Arc<View>** — shared ownership of subtree nodes; the host embeds a child by
  reference; id lifetimes are governed by the Arc's lifetime, not by container offsets; or
- **stable id pinning / owner pins** — the host's slot identity is the source of truth
  for id lookup, and the controller invalidates an entire slot whenever the
  component's dependency set changes (host needs to call `AmeRuntime::invalidate_...`).

These are distinct user-visible contracts, and today this project has chosen neither.

## Decision 2 — VirtualList ordinal stability across rebuilds

`virtual_list_ranges: HashMap<String, Range<usize>>`,
`virtual_list_source_indices: HashMap<String, usize>`, and
`virtual_list_totals: HashMap<String, usize>` are designed so a partially-selected
collection can swap its content without forcing a full tree rebuild. But the memo
hit path rebuilds every id in the affected subtree — meaning the host's current
selection id, anchor id, and VirtualList ordinal are all invalidated whenever one
new unrelated id_. For the optimization to hold up on live data, the ids in
`virtual_list_source_indices` need to stay valid across hot rebuilds — and that
means the **anchor must be reset each rebuild to the first ordinal**, or the
consumer must participate in the wire protocol (`set_virtual_list_ranges`).

**Decision (made 2026-11-21): reset on rebuild.** Ordinal cursors live in the
per-lowering `RuntimeLookup`, so each fresh tree build starts every source at
ordinal 0. This is already the implemented behavior and is pinned by
`lang::tests::grp13::virtual_list_source_ordinal_stays_zero_across_hot_rebuilds`
(`ame-vl-0-0` stays stable across an unrelated binding change and rebuild).
No host wire-protocol participation is required for ordinal stability.

## What this session landed

- `build`-time memoization of pure `.ame` component invocations (REQ-231 increment,
  ~2x lower rebuild cost on the synthetic 200-ItemCard benchmark).
- Dependency scan for component bodies (cached).
- Component-call memo hit counters exposed via `AmeRuntime::component_memo_stats`.

What remains undone intentionally:

- unconditional call-site invalidation across nested slots
  (current scope: component memo reuses pure-shape only when dependency generations
  and argument-key matter)
- VirtualList/RowState pinning contracts across component-boundary rebuilds
- `.ame` host functions producing `Vec<View>` wrappers (incremental pushes)
- wiring `virtual_list_source_indices` and VirtualList ordinal pinning into memo-bypass
  rules

Owner action: decide whether the incremental lowering path is hosted `Arc<View>` or
host-hook invalidation; decide on VirtualList ordinal semantics; then this note
becomes obsolete and the implementation can land.

Do not treat partial re-lowering as landing. Chip away at the remaining pre-reqs
is fine; shipping the feature without the owner decision is not.
