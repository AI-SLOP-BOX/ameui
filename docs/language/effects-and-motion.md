# Effects, materials, and motion modifiers

Part of the [Ame language reference](../ame-language.md).

- `material Name { kind: liquid_glass ... }` declares a visual treatment;
  `.material(Name)` attaches it to a widget. Supported kinds are `liquid_glass`,
  `bloom`, `neumorphic`, `mesh_gradient`, `iridescent`, and `gradient_border`,
  each with its own numeric properties (`blur`, `refraction`, `intensity`,
  `radius`, `elevation`, `light_angle`, `specular_border`, `iridescence`,
  `roughness`, `border_width`, `drift`). Values outside their supported ranges,
  or combinations the renderer does not implement yet (backdrop blur sampling,
  grain, custom kinds), fail compilation instead of rendering silently.
  `drift:` is 0–100 and applies to `mesh_gradient` only; setting it makes the
  four gradient spots orbit the panel surface organically in real time.
  See [`examples/animated_mesh_gradient.ame`](../../examples/animated_mesh_gradient.ame).
- `.pointer_lighting(true)` adds a soft radial highlight that follows the
  pointer while it is over the widget.
- `.shimmer()` sweeps a translucent diagonal highlight across the subtree
  continuously (default 1,800 ms); `.shimmer(duration_ms: 2400)` sets the
  cycle. The band is paint-only and intended for skeleton/loading
  placeholders. See [`examples/shimmer.ame`](../../examples/shimmer.ame).
- `.liquid()` renders an animated gooey surface behind the subtree — three
  same-hue blurred blobs drifting and fusing against the panel, the
  organic-hero look. Paint-only, no layout impact. See
  [`examples/liquid.ame`](../../examples/liquid.ame).
- `.press_scale(0.94)` gives a control a spring-driven tap squash: it sinks to
  the given scale while pressed and springs back with a subtle overshoot on
  release. `.press_scale()` defaults to `0.96`.
- `.ripple()` paints an expanding ripple ring from the tap point and fades it
  out (480 ms default); `.ripple(duration_ms: 600)` sets the ring lifetime.
- `.drag_inertia()` lets a subtree stretch elastically under a drag and spring
  back with inertia when released. Tune with
  `.drag_inertia(stiffness: 180, damping: 14, max_offset: 96)`;
  `.spring_back()` is an alias. See
  [`examples/tactile_motion.ame`](../../examples/tactile_motion.ame).
- `.snap_to_children(threshold: 20, alignment: "start")` snaps a wrapped
  `ScrollView` to its child boundaries after release.
- `.snap_to_others(threshold: 8)` enables design-tool magnetic snapping and
  paints alignment guides for the wrapped surface.
- `.marquee()` turns a selectable surface into a rubber-band multi-select area;
  Shift adds, Escape cancels.
- `.nudge(step: 1, fine_step: 0.1, shift_multiplier: 10)` moves the focused item
  on arrow keys (Shift multiplies, Alt/Option uses the fine step).
- `.scroll_fling(decay_seconds: 0.38, max_velocity: 5000)` tunes a scroll view's release inertia: smaller `decay_seconds` stops faster and `max_velocity` caps flick speed (px/s).
- `.scroll_driven(start: 0, end: 120, property: opacity, from: 1, to: 0)` maps
  the enclosing `ScrollView` offset to opacity, translation, or scale.
- `.caret_motion_duration(120)` overrides the caret glide duration for text
  fields inside the subtree (0 jumps immediately).
- `.stagger(interval_ms: 60, duration_ms: 240, easing: ease_out, rise: 12)`
  reveals the wrapped children one after another with an eased opacity and
  upward slide.
- `.text_stagger(interval_ms: 60, duration_ms: 240, slide: 8)` reveals the
  characters of wrapped text in sequence.
- `.pendulum()` swings the subtree around its top edge like a hanging
  ornament: damped sinusoidal rotation that settles at rest. Defaults
  (1.1 Hz, 0.28 rad, 2.4 s damping). Tune with
  `.pendulum(frequency_hz: 1.4, amplitude_rad: 0.32, damping_seconds: 3.0)`.
  See [`examples/pendulum.ame`](../../examples/pendulum.ame).
- `.border_tracer()` runs a bright band around the rounded border of the
  subtree continuously (clockwise, 0.6 cycles/sec). `.border_tracer(speed: 1.4)`
  sets the pace. Paint-only. See
  [`examples/border_tracer.ame`](../../examples/border_tracer.ame).
- `.haze()` bends the subtree with slow sinusoidal skew, the “heat rising”
  displacement. `amplitude_rad`/`frequency_hz` are wired in the Rust API via
  `.haze()`.
- `.shadow()` attaches a soft two-layer (key + ambient) drop shadow behind
  `Surface`/`Card`, or wraps another subtree in a quiet shadowed surface.
  `.shadow(blur: 24, y: 6, alpha: 0.25)` tunes the ambient blur radius,
  downward offset, and opacity tint; `.shadow(8)` is an elevation shorthand
  (0–32).
- `.glow()` draws a pulsing halo behind the subtree born from theme accent tint.
- `.float()` gives the subtree a breathing drop shadow and a gentle vertical lift.
- `.tilt()` rotates the subtree toward the pointer like a print-emulated card.
- `.orbit()` revolves the subtree around its own center (ferris wheel).
- `.radiate()` deploys children from the wrapper center toward their slots on mount.
- `.typewriter()` reveals the subtree one character at a time with a trailing caret.
- `.motion_blur()` streaks the subtree horizontally with reduced-offset ghost copies — the look of rapid travel. Paint-only.
- `.page_curl()` folds the top-left corner of the subtree back with a slow oscillation; `.page_curl()` in Rust accepts `View::page_curl()` for the 34-degree default. Deeper peels reach further into the card (peel_deg is wired in the Rust API via `View::page_curl()` variants).
- `.chain()` sways each child around its own top edge with a phase offset, like links of a chain.
- `.collide()` bounces the subtree against an invisible floor with squash-and-stretch — watch it dip, squash, rise.
- `.flock()` paints a wandering pack of dots inside the wrapper; they drift toward a sinusoidal target. Basic flocking, not full boids.
- `.height_reveal()` wipes the subtree in from the top to its full height (420 ms default). `.height_reveal(duration_ms: 600)` sets the sweep; collapses back for accordion-style panels.
- `.minimize()` shrinks the subtree into a bottom-center dock slot on mount (680 ms default). `.minimize(duration_ms: 900)` sets the shrink time. Finishing the animation leaves it minimized — pair it with a state to toggle it back in real apps.
- `.rolling_number()` counts from 0 up to `value` on mount (650 ms ease-out); paints an odometer-style pill badge. `.rolling_number(value: 1999)` sets the count target. A live binding feed for the badge is not wired yet — the value is fixed for this version.
- `.chart_line()` draws a glowing polyline across the subtree left-to-right (1100 ms default). `.chart_line(duration_ms: 1500)` sets the draw-on time. The wave pattern is fixed for now, not data-driven; use it for decorative sparkles, not analytics.
- `.progress_morph()` fills an 8-logical-pixel bar (1400 ms default) and, at 100%, morphs into a confirmation checkmark. `.progress_morph(duration_ms: 2000)` sets the fill time.

- `.reveal()` wipes the subtree in from the left (900 ms by default);
  `.reveal(duration_ms: 600)` sets the sweep. Any subtree works — titles,
  images, buttons — matching the mockist “text discovers itself” pop.
  See [`examples/reveal.ame`](../../examples/reveal.ame).
- `.offset(x, y)` shifts a widget's painted and hit-test bounds by the given
  logical pixels without reflowing its siblings; the flow slot is unchanged.
- `.on_hover(enter: show, exit: hide, exit_delay_ms: 420, group: "panel")`
  fires named actions when the pointer enters or leaves the widget. The exit
  action honors its millisecond delay and is cancelled when the pointer
  returns first. A shared `group` keeps the whole group "entered" while any
  member is hovered, so a panel revealed by one card does not hide while the
  pointer crosses a sibling. Actions must be declared in the app; updates
  arrive through the same `AmeEvent::ActionInvoked` path as clicks.
