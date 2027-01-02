# Window presentation and accessibility

Part of the [Ame language reference](../ame-language.md).

## Desktop window presentation

`window` accepts optional `titlebar: hidden|visible`, `transparent: true|false`,
and `always_on_top: true|false` settings, and `cursor: "name"` — the name of a
custom cursor registered by the host via `App::custom_cursors()`. The window
creates the winit custom cursor at startup from the same name; undeclared
references are logged and fall back to the OS default cursor. The DSL does not
decode image files — the host supplies RGBA bytes, mirroring the AssetImage
philosophy. They are initial native-window hints;
the operating system may constrain transparency or topmost behavior. Hiding the
titlebar removes native decorations, so the application must provide its own
window controls and a window-drag region. It does not provide macOS full-size
content view or titlebar accessory integration.

## Custom `Pressable` control

`Pressable(action: action_name, label: "Accessible name", tone: ghost) { ... }` lowers to an
action-bearing Button internally so the full Button interaction contract applies: keyboard focus,
Enter/Space activation, hover feedback, hit-testing, the shared focus ring path, and the accessibility
name from `label:`. Unlike `Button(...)`, Pressable takes a single custom child view (e.g. icon +
caption rows and hand-rolled cards) as its contents, so you do not need a transparent hit area
under the custom layout. Add `tone:` / `size:` / `disabled:` / `loading:` same as Button — defaults
are `ghost` / `regular`. The child is required; an empty content block is a diagnostic.
See `examples/pressable.ame` (`amec check` green).

## Haptic feedback hook

`ame_ui::haptics::{HapticKind, HapticEvent}` is the host's tap-to-actuate feedback
contract for REQ-049 follow-through. The runtime knows nothing about force-feedback
hardware; it only reports *user-confirmed* interaction intents so hosts can drive
their actuator.

- `AmeRuntime::set_haptic_sink(impl FnMut(&HapticEvent) + Send + 'static)` — registers a sink;
- `AmeRuntime::clear_haptic_sink()` — removes the sink;
- `AmeRuntime::take_pending_haptics() -> Vec<HapticEvent>` — drains queued events in FIFO order for hosts that prefer polling.

Fire points today:

- `Tap` — any `.ame` button invoked, pointer or keyboard (Enter/Space on the focused button);
- `Selection` — any SelectionItem (`.ame` `NavigationItem`, Table row activation, selection list chain) fired action-confirmed;
- `Step` — Pagination, Stepper and Slider control deltas;
- `Commit`, `Warning`, `Error` are reserved for host+app toast/action contracts (available for hosts to use; the runtime does not classify external side effects).

Rust embeds the sink in one line:

```rust,ignore
runtime.set_haptic_sink(|event: &ame_ui::haptics::HapticEvent| {
    if matches!(event.kind, ame_ui::haptics::HapticKind::Tap) {
        actuator.fire(60);
    }
});
```

Programmatic paths (e.g. `AmeRuntime::invoke_action_with_context` invoked directly by a host button rather than a view) do **not** fire haptics — hosts get a clean separation between "the user tapped something" and "the host or another subsystem dispatched something".

## Material declarations

Material specifications can be parsed and inspected as project metadata, but
the native renderer does not yet apply them to a view. `amec check` rejects a
view that wraps content in `Material(name)` instead of silently rendering the
child without the requested effect. In particular,
`blur`, `refraction`, and grain effects do not currently have a drawing path.

## Custom canvas slots

Declare a host-rendered canvas as a normal leaf in the layout tree. Use `Grow(1)` or `Frame` around it to size the viewport. The host implements `App::draw_canvas` and receives the canvas ID, logical bounds, scale factor, active clip rectangle, and a `CanvasContext` while the scene is recorded in tree order. Rust hosts can draw Vello vectors or register and draw same-device `Rgba8Unorm` GPU textures. Vello copies registered textures into its GPU image atlas; zero-copy composition and automatic canvas-only frame scheduling are not implemented yet. See [`examples/gpu_canvas.rs`](../../examples/gpu_canvas.rs) for a minimal wgpu texture example.

```ame
HStack(spacing: 8) {
  Canvas("preview").grow(1)
  PropertiesPanel()
}
```

Canvas IDs must be 1–128 characters. They are host-resolved slot names, not GPU handles or serialized callbacks.

## Accessibility semantics

The desktop runtime publishes widget roles, names, descriptions, values,
physical bounds, focus, and supported control actions to AccessKit when a
screen reader requests the tree. Standard controls receive a semantic role and
name from their widget type and visible label. Add explicit metadata from Rust
when a control needs a more useful spoken name:

```rust
let save_button = View::accessible(
    ButtonView::new("Save").action_id("document.save"),
    AccessibilityRole::Button,
    "Save document",
)
.with_accessibility_description("Saves the current project to disk.");
```

Dynamic status text can declare its announcement level with
`View::accessible(child, AccessibilityRole::Status, "Rendering finished")
.with_live(AccessibilityLive::Assertive)`; the live region reaches AccessKit
(`off`, `polite`, or `assertive`) instead of relying on role defaults, and
plain `Status` rows keep their polite default.

## Accessibility adaptations

`accessibility { ... }` declares app-level accessibility adaptations that the
renderer honours. `focus_ring: false` suppresses the built-in focus ring
painted by the toolkit — hosts embedding Ame as a sub-UI (for example a
toolbar) typically opt out when they paint their own focus affordance;
`focus_ring: true` (default) keeps the keyboard focus ring visible. `reduced_motion: true` collapses all explicit UI animations to
their end states at the next redraw (no intermediate frames, no retained tween state);
`high_contrast: true` is accepted and forwarded to the host but is not yet wired into
built-in theme resolution. `layout_motion: true` opts the whole app into REQ-358
layout-motion interpolation — a paint-only positional tween (200 ms `EaseOutCubic`) that
lerps each node toward its new layout when the tree rebuilds; positions only (size
changes snap), copying the same code path Rust hosts use through
`AmeRuntime::set_layout_motion_interpolation`. Reverted or reordered
`ForEach`/`Grid` children animate by their stable-key path. `exit_retention: true` opts the whole app into REQ-357 exit
presence — a subtree that vanishes between frames is retained as a fading ghost clipped
to its last bounds for 220 ms (then unmounted). Ghosts do not accept input and are not
interactive; a subtree that re-enters during its ghost fade resumes from the ghost's
appearance, keeping continuity of motion. Shape:

```ame
accessibility {
  high_contrast: true
  reduced_motion: true
  layout_motion: true
  exit_retention: true
  focus_ring: true
}
```

The renderer reads the declaration through the host `App::accessibility_adaptation`
contract, so it behaves identically in windowed and headless measurement
(`amec measure`, `UiTestHarness`) contexts.

--------------------------------------------------------------------------------

The versioned view tree carries the same `role`, `name`, `description`, and
`live` fields for language frontends. Equivalent semantic builder syntax is not yet
available in every host SDK. Native screen-reader interaction still needs
validation on Windows, macOS, and Linux.
