# REQ-204 — AOT compile of `.ame` to pure Rust

**Status: first compilable slice landed; the full spec remains open.**

## Why

`.ame` is statically typed but pays for runtime interpretation on every tree
rebuild — templates, arithmetic, binding lookups resolve through `eval.rs`'s
tagged-value `Value` enum with heap allocations, and every statically-known
expression is re-walked on every state change. The language's static
strengths are not yet leveraged at build time. REQ-204 is about getting the
hot path down to near-zero cost.

## What the first slice does

**`amec build --target rust [-o OUT.rs] FILE.ame`** emits a `static_view()`
Rust function whose body is the _static, literal-widget subset_ of the
lowered view tree:

```ame
app AotStatic {
  window { title: "AOT" size: 280, 220 min_size: 200, 120 }
  view {
    VStack(spacing: 8) {
      Title("Hello")
      Caption("world")
      Card { Text("inside card") }
      Spacer
    }
  }
}
```

yields (trimmed):

```rust
pub fn static_view() -> ame_ui::view::View {
    ame_ui::view::VStack(vec![
        ame_ui::view::Title("Hello"),
        ame_ui::view::Caption("world"),
        ame_ui::view::View::Card(vec![ame_ui::view::Text("inside card")]),
        ame_ui::view::View::Spacer,
    ])
}
```

Supported node kinds in this slice:
- `Text`, `Title`, `Caption`, `Spacer` — literal string leaves.
- `VStack` / `HStack` (default spacing) / `Stack { axis, spacing }` — stack
  containers; explicit spacing round-trips through `View::Stack`.
- `ZStack`, `Center`, `Card` — spaced containers.
- `Padding { insets }`, `Grow { weight }`, `MaxWidth { width }`, `Frame` —
  single-child wrappers.
- `ScrollView { height }` — fixed-height scroll container.

## What this slice does NOT do (honest limits — do not overclaim)

- **Anything state-dependent is rejected**: `If`, `ForEach`, `While`,
  `SelectableText`, actions, bindings, expressions, slots, components, and
  templates with `{placeholder}`s — the emission fails with a diagnostic
  naming the unsupported `ViewKind`. The emitted function is a static
  snapshot of whatever lowered tree the runtime had _before_ the user's
  interactions; there is no callback registration and no dynamic behavior.
- **No incremental re-lowering** (REQ-231本体); the generated `static_view()`
  builds the whole tree unconditionally, matching today's `.ame` semantics.
- **No `.amec` bytecode**, no `repr(Rust)` codegen of actual application
  classes, no `App::view()` emitting for hosts. The artifact is a
  drop-in function a host can call, not a standalone runnable binary.
- **No layout-direction / RTL handling** (REQ-055 is separate).
- **No measurement pinning CIEDE.** The two unit tests verify emitted
  source contains the expected constructor calls and that dynamic sources
  produce a diagnostic naming the unsupported kind. Pixel-level equivalence
  between interpreted and AOT-lowered trees is a separate work item.

## Path forward (in dependency order)

1. ~~Support `Stack { spacing }` arms for `Wrap` / `AlignedStack`~~ — done (`ame_ui::view::View::Wrap { item_spacing, line_spacing, children }`, `ame_ui::view::View::AlignedStack { axis, spacing, align_items, children }`). AlignedStack is covered by the `.ame` `VStack(spacing: …, align_items: start)` path.
2. ~~Support `Badge` emission (`View::Badge` variants + tone)~~ — done (`ame_ui::view::View::Badge { text, tone }`).
3. ~~Extend the AOT to lower `if`/`else` on compile-time-constant conditions~~ — done, at the shared lowering layer: `expression_is_constant` (literal/enum-case/typed-null leaves only; any `Variable` or `Modifier` node disqualifies) drops provably-constant `If` branches during `lower_dynamic`, before the tree is built, so the emitted tree cannot contain those `Conditional` nodes at all. Constant `If` sources now flow through `amec build` end-to-end (verified with an `If(1 + 1 == 2)` fixture emitting into a compilable app scaffold). Runtime-taken `If` still produces a `Conditional` node and is still rejected from static emission, as documented.
4. ~~Emit first-class Rust app skeleton~~ — done (`amec build --target rust
   --emit-app DIR FILE.ame`): writes `Cargo.toml` (path dependency on the
   ame-ui checkout, resolvable via `AME_UI_PATH` or the compiling toolchain's
   `CARGO_MANIFEST_DIR`), `src/main.rs` (`static_view()` + `impl App for
   GeneratedApp` + `run_with(create_app)`), and a verbatim copy of the ame-ui
   `Cargo.lock` so offline resolution works. Verified end-to-end on Linux: the
   emitted crate passes `cargo check --offline`.
5. Emit a `Writer` trait path that bypasses `interp.rs` for static
   subtrees in live apps (deeper surgery — touched with REQ-231 owner
   decision).
6. ~~`amec build --target bytecode` (AOT → `.amec` precompiled state)~~ — done, scoped explicitly:
   `--target bytecode -o OUT.amec` writes `{magic "AMEC" | u32 version (1) | u32 header_len | header_json (app/title/width/height/min_width/min_height/theme) | tree_json (serde_json ViewTree)}`.
   The blob is a **static view template**, not a runtime: it carries no action
   table, no binds, no modifier state — hosts that need interaction still
   interpret `.ame` or sit behind a Rust-side codegen path. This is deliberate:
   `AmeRuntime` is not serde-serializable by design (AppEventSender, caches,
   and host hooks live there), and pretending otherwise would produce a blob
   that cannot be driven. `decode_bytecode_amec` exposes the header + tree to
   any host that wants to skip parse/lower for pure-static screens (e.g.
   remote-download scenarios). Full server-side fast-start integration is a
   host-side decision, not an amec flag.

## Honest status

- 2026-11-18: first compilable slice landed (`amec build --target rust`).
  Two tests pin the static emission and the dynamic-rejection path.
  Linux CI verified green.
- 2026-11-19: phase 2 landed (`Wrap` / `AlignedStack` / `Badge` emit
  paths). Phase 3 landed (`--emit-app DIR` scaffold + lockfile copy;
  end-to-end verified, CI green). Phase 1 landed (constant folding of
  provably-constant `If` conditions at lowering time; AOT smoke fixture
  with `If(1 + 1 == 2)` verified end-to-end, CI green). Phase 5 landed
  (`--target bytecode`; `.amec` blob with round-trip test; explicit
  static-template non-goal).
