# DESIGN.md — How Ame UI surfaces are designed

Agents read this before building or reviewing ANY user-facing surface in Ame UI
(the native `examples/*` apps, `.ame` declarative screens, widgets, dialogs,
menus, and the Inspector). This is adapted from a production design system used
by a shipped desktop app; the numbered rules are binding unless a written
residual in the relevant doc explains the deviation.

We design for people who hand an app a real job (find a file, edit a project,
review a queue). They are *perpetual intermediates*: make the common path fast
and obvious; keep advanced options discoverable but quiet.

## Principles

- **P1 · Show state, don't explain the UI.** A surface reports what is true
  ("52 files", "Blocked by permissions", "Opened 2 min ago") instead of
  describing itself. Delete sentences that explain the interface.
- **P2 · Title *or* description, never both.** A panel, card, row, or dialog
  gets one. Detail belongs in a tooltip, an expandable row, or nowhere.
- **P3 · Progressive disclosure.** Default surface = the decision the user is
  here to make. Advanced/rare/diagnostic detail sits behind a labeled collapsed
  row. Never flood the first viewport with internals.
- **P4 · Presence with a lock beats absence.** If a capability is unavailable,
  keep the control visible, mark it blocked, say why and who can change it.
- **P5 · Reuse before you build.** Use existing Ame `View` primitives and
  paint helpers; do not hand-roll focus/keyboard/ARIA behavior. A new control
  that duplicates an existing primitive is a defect.
- **P6 · Density from data, not prose.** Linear/Vercel-dense: rows, values,
  chips, state. Tight desktop density (12–16px padding) chosen once and held.
- **P7 · One focal element per screen.** Name it before building; make it win
  through weight, contrast, or whitespace. Demote everything else.
- **P8 · Undo over confirm.** Confirm only destructive/external actions
  (delete, move to trash, send). Everything else is reversible in place.
- **P9 · Consent names action, data and risk.** A confirmation says exactly
  what will happen, to what, and what is reversible — in one state line.
- **P10 · Evidence or it didn't ship.** Changed UI needs a real-size screenshot
  in the change record. No screenshot, no review. (See `tools/filer_visual_e2e.py`.)
- **P11 · Continuity over lifecycle.** A user action produces the object they
  asked for; internal steps are not UI states. Keep the object and layout on
  screen while work continues. "Preparing…"/"Loading…" interstitials built
  from implementation steps are defects.

## Structure

- **S1** Flat, not boxed: no card-in-card, no bordered tile inside a bordered
  tile. Group with whitespace and a single hairline.
- **S2** Settings and lists are compact rows: label left, current state right,
  at most one trailing action. Rows 40–48px, hairline dividers.
- **S3** Expandable rows use a disclosure chevron that rotates 90°. Open by
  default only when the content *is* the answer.
- **S5** Nothing auto-navigates or steals focus because a tool produced
  something. Offer an inline action instead.
- **S6** One action, one home: keyboard, palette, and visible control invoke
  the same command. Show chords for frequent actions (`⏎`, `⌘⏎`, `esc`).
- **S7** Floating surfaces (menus, popovers, pickers) anchor to their trigger,
  flip to the side with room, cap to the available viewport, scroll internally
  only when needed, close on outside press and `esc`, and return focus.

## Copy

- **C1** Verb-first, outcome-specific labels ("Save changes", "Move to trash"),
  never "Submit"/"OK"/"Click here".
- **C2** An action keeps its name through the flow: "Move" → "Moved".
- **C3** Name things by what people control, not how the system works: never
  expose ids, JSON, or internal tokens to end users.
- **C5** Blocked is not an error: neutral ink + a lock; red only for failures.
- **C6** Errors and empty states give direction (what happened + next action).
  Empty states invite; errors never blame.
- **C7** Sentence case. No ALL-CAPS eyebrow labels; no decorative middle-dot
  meta strings; no "→" appended to buttons.

## States

Every data-bearing surface designs these states where they apply: loading
(layout-matching skeleton, not "Loading…" text), empty, error, blocked/locked,
offline/"couldn't verify" (last known state + when confirmed), and success.
Never rely on model text alone to communicate system status.

## Visual system

Tokens live in the theme (`src/theme.rs`, `src/design_theme.rs`). Use them;
never hardcode colors that duplicate a token.

- **V1 · Type.** System stack, 13px/1.5 body, 0.8125rem small, mono for paths,
  ids and chips. Hierarchy comes from weight + opacity (600 / 500 / 400) at
  the same size BEFORE it comes from size. Headings ≤ 20px with slight negative
  tracking.
- **V2 · Color.** Tinted neutrals only — never `#000`/`#fff` literals in
  components. A single restrained brand accent marks the minority that needs
  attention; a normal state is neutral. For the dark filer: the shipped cool
  teal accent (`#5CB8B3`-class), slate neutrals, no warm flood.
- **V3 · Depth.** Hairlines as low-alpha `rgba`; lifted surfaces use a layered
  soft shadow, never a solid border plus a shadow. One depth strategy per
  surface.
- **V4 · Radius.** 0.45rem (≈7px) scale for controls, 14–16px for shells,
  20–24px for windows. Nested elements use concentric radii (inner = outer −
  padding).
- **V5 · Icons.** Consistent 16px stroke glyphs or real file-type SVG marks;
  no emoji as functional icons. Generic icons only in navigation/toolbars;
  a real file/service shows its own mark. No sparkle/wand/magic "AI" icons.
- **V6 · Motion.** 120–200ms ease-out, no bounce/elastic, no entrance
  animation on high-frequency surfaces (rows, menus, palette). Exit faster
  than enter. Respect reduced motion.
- **V7 · Anti-patterns (auto-flagged).** Purple/blue gradients, glassmorphism,
  identical card grids, uniform rounding on everything, gray text on colored
  backgrounds, decorative badge/chip soup, ALL-CAPS eyebrows.

## Filer-specific application

- The selected row is the single focal element (P7): a restrained teal-accent
  hairline pill, never a flood. One 3px accent bar on the leading edge.
- Rows are dense and scannable (S2/V1): name + secondary line left, tabular
  size/modified right; category/kind as a quiet trailing chip.
- Thumbnails are real per-kind SVG marks (V5), never empty gray squares; when
  no thumbnail exists, show the kind glyph, not a blank tile.
- The preview pane reports state (P1): kind, size, modified, path — no
  explanatory prose. No title *and* description (P2).
- The footer shows counts + chords, not help sentences (C1/S6).

## Before opening a UI change

- [ ] Real-size screenshot of the new/changed UI, including a non-happy state (P10).
- [ ] Every new control reuses a `View` primitive or justifies why not (P5).
- [ ] No surface has both a title and a description (P2).
- [ ] No explanatory sentences in the default viewport (P1).
- [ ] Blocked/locked states visible with reason and owner (P4/C5).
- [ ] Tokens only; no hex/px literals duplicating a token (V2–V4).
- [ ] Motion within V6; focus ring visible; reduced-motion respected.
- [ ] Async flows keep the object and layout in place; no interstitial (P11).

Attribution: the numbered rule structure is adapted from the openwork DESIGN.md
(different-ai/openwork) and the Stitch DESIGN.md format (google-labs-code/design.md).
The standard dark theme's colour tokens are derived from Linear's published
design system (linear.app redesign blog, 2024/2026; measured DESIGN.md), NOT
from our own apps — use external, proven references over local ones.

## Reference token ladder (Linear dark — the standard-theme basis)

These are the externally-sourced values the default `Theme::dark()` maps onto.
They are a *reference*, not literals to scatter through components (V2):

| Role | Token | Hex |
|---|---|---|
| Canvas / background | Void | `#08090a` |
| Surface 1 | Carbon | `#0f1011` |
| Surface 2 | — | `#141516` |
| Surface 3 | — | `#18191a` |
| Surface 4 / lifted | — | `#191a1b` |
| Hairline border | Hairline | `#23252a` |
| Strong border / focus | Hairline Strong | `#34343a` |
| Tertiary border | Hairline Tertiary | `#3e3e44` |
| Primary text | Ink | `#f7f8f8` |
| Secondary text | — | `#d0d6e0` |
| Muted text | — | `#8a8f98` |
| Accent (restrained) | Lavender-blue | `#5e6ad2` |
| Primary action | Action | `#e5e5e6` (on `#111111`) |
| Positive / Negative | — | `#83dcdc` / `#f34e52` |

Linear's own redesign principles, which we adopt: fewer blue-tinted neutrals
(more neutral/timeless), hierarchy through brightness not size, hairline-thin
borders, a 4-step surface ladder, and contrast as a first-class input.

## Reference: Raycast's interaction design (command-palette basis)

The `examples/palette.rs` flagship (Ame Command) follows Raycast's published
design rules from *"A fresh look and feel"* (raycast.com/blog, 2022-07-19) —
an external, proven reference, not our own apps:

- **Bigger search bar** — the search field is the centre of the experience;
  it is visually dominant and set apart from the results below.
- **Bigger result icons** — leading icons in result rows are enlarged (~40px)
  so the list can be scanned quickly; outlined glyphs with a **bolder stroke
  width** and consistent corner radii feel balanced and timeless. (This is why
  `src/icons.rs` uses a 2.05px stroke on the 24×24 grid, not a hairline.)
- **Bottom action bar** — `⌘K` reveals contextual actions; the left side shows
  the active command / toast, the right side shows actions with their keyboard
  shortcuts, so shortcuts are discoverable.
- **Compact Mode** — a focused mode that blends away secondary chrome for
  users who live in the type-and-enter flow.

Raycast's three principles — *fast, simple, delightful* — are the target for
the palette's interaction and motion, with the shared `#5e6ad2` accent from
the Linear ladder kept as the only chromatic accent.

### 2026 update — "The New Raycast" (raycast.com/blog, 2026-05-14)

The ground-up 2026 rebuild adds three rules relevant to a daily-usable Ame
Command:

- **Liquid Glass, used tastefully** — translucency must enhance the *function*
  of a launcher (depth, focus, hierarchy), never decorate. A blurred panel that
  merely changes color is not glass; the backdrop must remain perceptible.
  Ame UI implements this with the production two-pass `View::backdrop_blur`:
  a capture pass rasterizes the scene behind the panel, a CPU box-blur diffuses
  only that region, and the paint pass composites it under an 8-digit
  `#RRGGBBAA` card fill. The native path once blanked all child text because
  Vello freed its image atlas to 1×1 on a patch-free capture scene while
  cosmic-text glyphs stayed marked resident; `preserve_image_atlas()` now keeps
  the atlas alive (pinned by `req_backdrop_native.rs`). This is the difference
  between "just changing the colour" and glass that actually frosts its
  backdrop — never degrade to an opaque fill to hide a renderer bug.
- **Root Search with a real index** — files, folders and contacts appear beside
  commands in one search field, ranked by a fast index ("the thing you're
  looking for is usually just one or two letters away"). Our fuzzy `search()`
  ranks commands + files in one list to match this.
- **Tags for scale** — hundreds of snippets/commands stay manageable with tags;
  our `Command.category` sections are the first step toward that.
- **Recently Used / learning from use** — the more you use a launcher, the
  faster it should get: a file opened a few times rises to the top on a 1–2
  letter query. Our `note_use()` bump-and-front index plus the saturating
  `recent_bonus()` and a top `RECENT` section implement this, with a "Forget"
  control so the user stays in charge.
- **Summonable from anywhere** — a launcher is only daily-usable if a global
  chord brings it up without leaving the current app. Linux uses an X11
  `XGrabKey` monitor (Ctrl+Space); macOS uses the Option+Space AppKit global
  monitor. Both dispatch through the same `App::on_global_hotkey` hook.

Ame UI deliberately does not ship system-wide dictation, cloud sync, or AI
models; those are Raycast platform features, not native-runtime capabilities.

## Two distinct flagship screens — do not conflate them

These are separate apps with separate references and must not be mixed up in
reports or docs:

- **`examples/palette.rs` (Ame Command)** is a Raycast/Spotlight-style *command
  palette*: a search field, ranked command/file results, a bottom action bar,
  global hotkey, and a dry-run/shortcut-driven interaction model. Its external
  references are Raycast's published design posts.
- **`examples/control_center_mac.rs`** is a recreation of the **macOS Control
  Center**: white circular icon chips, media tile, connectivity pills, sliders
  and round toggles. It is NOT Spotlight and NOT a command palette. Its
  reference is the user's macOS screenshot, measured in real pixels.

The user explicitly corrected a report that called the Control Center work
"Spotlight reproduction" — keep the two distinct in all future notes.

## What "ultimate" means (the bar we keep raising)

"君がこれを常用しろと言われて渡されても、困らず全然使えるまで" / "止めるんじゃ
ねえぞ" — the goal is not a green test suite. Tests prove mechanics; the bar is
reachability and honesty in a real hand-off:

1. **No dead capability.** If a framework module is implemented and pinned but
   unreachable from the public API, a demo, or the live render path, that is a
   defect to wire up — not a feature to leave dormant. Audit `src/lib.rs` vs.
   external references before claiming completion.
2. **No dishonest affordance.** Every visible control must say what pressing it
   does. No blanket "Dry run" on real commands, no fake toggle for a capability
   with no OS API (mark it blocked and say why — P4), no invented text from a
   reference screenshot (a real SSID, a fake song title).
3. **Real OS coupling where it counts.** A palette's commands, a Control Center's
   sliders/toggles, and the summon/re-center behaviour must touch the real OS
   (git, clipboard, winit window position, pactl/xrandr/nmcli) or honestly report
   that the backend is unavailable. The E2E must read the OS back, not a stub.
4. **Every claim has evidence.** A change ships with a real PNG (cache-busted
   filename — the review pane caches by path), a real key-delivered E2E, and the
   exact command output in the change record. Never say "fixed" from a green
   unit test alone.
5. **The user's explicit deletions stay deleted.** The old launcher was removed
   by request; `tests/no_launcher.rs` pins that it never returns. Ame Command
   (palette) is a separate, requested app.

Residuals that cannot be proven in headless CI (e.g. a live ibus/anthy XIM
session with a stable DBUS bus) are reported as environment limits, never
faked and never silently dropped.

Similarly, `WidgetRenderer::draw_with_paint_override` (the entry point for
`fluid_reflow` / `micro_interaction` animation effects) is a **public** host API
but is not invoked automatically by the normal window draw path — an opt-in
animation request from the host drives it. That is an explicit design choice
(overrides change paint for an in-flight transition, so applying them by
default would alter every frame), not a missing capability: the method and its
pure `override_from_*` helpers are reachable and pinned.

## Honest handling of declared-but-unexecuted features

Repeated "wired but inert" audits found capabilities that were parsed, lowered,
pinned, and even dispatched, yet had no runtime effect. The rule adopted here:
a declared feature MUST either produce a real observable effect OR be rejected
at build time with an honest diagnostic. It must NEVER silently paint a generic
fallback while implying the declaration was honored.

- Executed for real: the 13 + 10 motion paint adapters (dispatch was fixed),
  `SyncScroll` (peer offsets now propagate), `ZoomLod` (live zoom binding drives
  the band), generic `.tooltip()` (real bubble on hover), focus/transform/shared
  element markers, unsaved-changes/close-veto, viewport insets, IME, GPU ready.
- Rejected honestly: `PaintEffect(kind: shader)` and `material { wgsl: ... }` —
  the raster adapter does not execute WGSL, so the DSL rejects them instead of
  painting a fixed glow and pretending the shader ran. `NavigationItem(compact:
  true)` and `ManagedOverlay(escape_dismiss|focus_return: false)` likewise fail
  fast because the runtime does not implement the opt-out.
- Still opt-in public APIs (host calls them explicitly): `paint_flight_frames`
  (hero transitions), `draw_with_paint_override` (animation overrides).

A green test that only checks "the node exists" is NOT evidence a feature works;
the test must observe real pixels, real OS state, or a real runtime value.
