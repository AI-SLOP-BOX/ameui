# Ame UI architecture decisions

## Shared view tree is the frontend contract

Every frontend lowers to the same versioned, declarative `ViewTree`. Rust's
`view!` macro is one frontend; a future `.ui` parser and other language
frontends must emit the same semantics. The JSON representation is defined by
[`schemas/ame-view-tree-v2.schema.json`](../schemas/ame-view-tree-v2.schema.json).
The Rust `ViewTree`, `ViewNode`, `ViewKind`, `NodePath`, and `StableKey` types
are the current reference implementation of that contract.

The schema describes structure and display data. Executable callbacks are
intentionally excluded. In v2, input events identify their target by the
node's ephemeral `id` plus the event kind; each host binds those pairs to its
own handlers. Rust closures stay in the runtime-local registry and are rebound
when the tree is rebuilt. Other language hosts can use the same event contract
without serializing code or inventing language-specific action payloads.
`id` is valid only for the current tree snapshot; durable state continues to
use `identity`. Named action references are not part of v2.

The tree uses tagged JSON objects rather than language-specific enums. Text is
UTF-8. `id` is an ephemeral, nonnegative safe JSON integer and must not be
persisted as state identity. `identity` is a structural path. Static children
use slot segments, keyed collection elements use typed key segments, and
conditional descendants include the active `then` or `else` branch segment.
Numeric collection keys are limited to the interoperable safe-integer range
(`-(2^53-1)` through `2^53-1`); use strings for larger identifiers. The Rust
builder rejects out-of-range numeric keys.

## Compatibility

`version` is the tree-format version, currently `2`. Version 1 remains available
as a historical schema without text fields. A reader must reject an
unsupported version rather than silently guess. Adding a node kind, changing a
field's meaning, or changing identity construction requires a versioned schema
change. Compatible optional fields can be added only when old readers can safely
ignore them; v2 currently rejects unknown fields to make mismatches explicit.
JSON is the initial interchange encoding. Other encodings, including
Protocol Buffers, may be added later only if they preserve the same semantics.

## State and identity lifetime

State stored under a `NodePath` belongs to the currently active tree. After a
successful rebuild, paths absent from that tree are pruned. Switching an `If`
branch removes the old branch's state; returning to it starts with fresh state.
Keys must be unique within each `ForEach`; duplicate keys are a tree-build
error, never a warning or fallback identity. The runtime currently escalates a
build error to a fail-fast panic because there is no user-facing error surface
yet.

## Cross-platform interaction feel

Ame owns widget drawing, layout, scroll physics, and input interpretation so it
can offer consistent behavior across operating systems. OS-specific feel is a
deliberate Ame-controlled profile or policy, not an accidental dependency on
native widgets. The initial text field routes winit text and IME
preedit/commit events, but has not yet been manually verified across operating
systems. Scroll physics, clipboard, accessibility, and platform lifecycle
remain separate design and implementation work.
