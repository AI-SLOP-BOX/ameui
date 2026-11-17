# Motion in AmeUI

How transitions, springs, stagger, and exit presence fit together. This
document is the "一般則" (rules of thumb) companion to the grammar reference
in `ame-language.md`. Everything here is exercised by the headless renderer,
so `UiTestHarness` / `amec measure` reproduce it without a window.

## What can animate

Only property-style modifiers that carry per-frame tween state participate:

| Target | Rust | `.ame` |
| --- | --- | --- |
| Opacity | `.opacity(value)` + `.animate(duration_ms: N, easing: E)` | `.opacity(bind).animate(...)` |
| Frame size | the `Frame` wrapper | `.frame(width: w).animate(...)` |
| Scale | `.scale(f)` + `.animate(...)` | `.scale(bind).animate(...)` |
| Split ratios | `SplitPane(...).animate(...)` | `SplitPane(..., ratio: ...).animate(...)` |
| Node reorder / insertion | `layout_motion: true` / `set_layout_motion_interpolation` | `accessibility { layout_motion: true }` |
| Subtree removal | `AnimatedVisibility` / `exit_retention: true` | same, plus `AnimatedVisibility{ ... }` |

Anything outside this list snaps. Positions only for `layout_motion` — size
changes snap to the new layout (positions interpolate for 200 ms `EaseOutCubic`).

## Easing vocabulary

- `linear` — constant rate, constant velocity; rarely right for UI.
- `ease_in` — accelerating; close-out energy, good for closing windows.
- `ease_out` — decelerating; the default for entry/hover settle.
- `ease_in_out` — symmetric; good for in-place toggles.
- `spring(N)` — damped-spring curve **normalized to land exactly on the target at the end of `duration_ms`**. `N` is damping as an integer in 100–1000. `400` is visibly underdamped (overshoots), `1000` is critically damped with no overshoot.
- `spring_physics(stiffness, damping, mass_milli)` — the velocity-carrying twin. The renderer integrates the closed-form damped-spring ODE per frame and carries **position and velocity across mid-flight retargets**, so retargeting a spring card keeps its momentum. `mass_milli` is mass × 1000 (`1000` = 1.0). `duration_ms` still acts as a hard deadline; the tween force-settles when it passes.
- Keyframes `[(0, 0.0), (90, 1.35), (320, 1.0)]` — per-key `(ms, value[, per-key easing])`. Values outside `[0, 1]` overshoot. Keys need not span the duration; values hold the nearest key past either edge. Keyframes override the spring/ease curve for the whole transition.

Picking between spring variants: `spring(N)` when you want a time-budgeted
settle that always lands; `spring_physics(...)` when the same object keeps
getting retargeted (hover cards, drag-release, scrub targets) and the prior
velocity must be preserved.

## Stagger without a new primitive

There is no separate `stagger` keyword. Sequence siblings by scheduling later
`.animate(duration_ms: ..., delay_ms: ...)` per child — the `StaggerExample` in
`examples/stagger.ame` shows four `Text` nodes staggered by 80 ms. When you
delay bindings you can do the same thing at the state level instead of at the
view level.

## Reduced motion

`accessibility { reduced_motion: true }` is honored by the renderer: every
explicit animation snaps to its end state on the next redraw, with no
intermediate frames and no retained tween state. The same path is exercised in
headless mode (`UiTestHarness` reads the runtime adaptation; the window path
passes `App::accessibility_adaptation` per frame), so `amec measure` behaves
like the windowed app. There is no separate `prefers-reduced-motion`
conditional—declaring it once is sufficient.

## Exit retention

`accessibility { exit_retention: true }` opts into ghost-frame exit: when a
subtree unmounts between frames it stays painted, clipped to its last bounds,
for 220 ms, then is fully unmounted. Ghosts do not accept input and are inert.
A subtree that re-enters before the ghost expires resumes from the ghost's
appearance, keeping continuity of motion. Pair it with `AnimatedVisibility`
for content whose presence is driven by a binding rather than by unmount.

## Haptics hook (touch-capable desktop hosts)

Haptics are opt-in per host, not a view property, because the runtime knows
nothing about actuators. Hosts receive one `HapticEvent` per user-confirmed
action on a focusable control (button tap, selection change, pagination/stepper
tick, drag-release commit, etc.). Events carry `{ kind, action_id }`, with
`HapticKind::{Tap, Selection, Step, Commit, Warning, Error}`. Hosts pick
whether to forward events to the OS actuator, and may refine classification on
`action_id`. Register a sink with `AmeRuntime::set_haptic_sink(...)`, or poll
`AmeRuntime::take_pending_haptics()` and drain the queue yourself; pending
queue retains events even with a sink installed.

## Animated images

Bounded decode only: ≤ 48 frames, ≤ 32 MiB, dimension/pixel guards, caches up
to 4 animated images. Prefer short APNG/WebP loops (< 2 s) for ornamentation;
prefer `SplitPane`/`scale`/`opacity` tweens for structure.

## Examples to read first

- `examples/spring_physics_motion.ame` — three cards with three spring
  regimes (under/critically/overdamped) sharing one duration.
- `examples/stagger.ame` — 80 ms staggered `.opacity`/`.scale` entrances.
- `examples/offset_motion.ame` — `.offset` and hover-scale tween wiring.
- `examples/layout_motion.ame` — `layout_motion` interpolation opt-in.
- `examples/spring_motion_frame_rate.rs` and `examples/motion.ame` — frame-rate-aware spring defaults and shared motion timing constants.
- `examples/animated_visibility.ame` — per-node presence tween.

See `docs/ame-language.md` for the grammar details and `docs/yureru-layout-patterns.md`
for reactive resize patterns.
