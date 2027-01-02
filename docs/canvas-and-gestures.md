# Canvas & Gestures

How AmeUI delivers pointer, gesture, and drag input to widgets, and how a
host reserves a layout slot for its own GPU-rendered content. For the full
desktop input model (focus, keyboard, text editing, scrolling) see
[desktop-interaction.md](desktop-interaction.md); for the GPU texture contract
inside a `Canvas` see [custom-canvas.md](custom-canvas.md).

## Canvas slots

`Canvas("id")` declares a host-rendered leaf in the layout tree. IDs must be
1–128 characters and are host-resolved slot names, not GPU handles:

```ame
Canvas("preview").grow(1)
```

- Canvases have no intrinsic size. Size them with `.frame(width, height)`,
  place them inside a grow container, or rely on a parent's definite height.
- The host implements `App::draw_canvas` and receives the canvas ID, logical
  bounds, scale factor, active clip, and a `CanvasContext` while the scene is
  recorded in tree order.
- Rust hosts can record Vello vectors, rasterize text (`draw_text`,
  `measure_text`, `elide_text_with_overflow`, `draw_text_in_rect_with_overflow`),
  or register same-device `Rgba8Unorm` textures (`register_texture`,
  `draw_texture`, `replace_texture`, `unregister_texture`). Registered textures
  are copied into Vello's image atlas; zero-copy composition is not implemented.
- `App::canvas_frame_interval()` opts into periodic redraws for animated
  content; it is a cadence, not a media clock. Sample the host's authoritative
  media clock per draw instead.
- `App::canvas_accessibility_items(canvas_id)` exposes labeled regions inside
  the canvas; wrap the slot in `View::accessible(child, role, name)` to give the
  slot itself a labeled role.
- `NativeSurface("id")` reserves the same kind of slot for a host-native
  surface rather than a Vello-recorded canvas.

Full texture, text, and accessibility details live in
[custom-canvas.md](custom-canvas.md).

## Canvas pointer, scroll, gesture & focus routing

A canvas is an input participant, not only a painted rectangle:

- `App::on_canvas_pointer_event` receives slot-relative logical coordinates,
  pointer identity/type, button state, modifiers, `pressure`, `tilt`, and
  `click_count`.
- A consumed pointer-down captures subsequent move/up events to that slot and
  claims canvas pointer focus; `App::on_canvas_focus_changed` reports the
  transition. A press outside every canvas releases the focus. Pointer
  cancellation is reported on focus loss.
- `Moved` events are delivered for hover movement as well as during drags, so
  hosts can highlight trim edges or snap guides before a press.
- `click_count` reports 1/2/3 for single/double/triple clicks while presses
  land within 500 ms and 2 logical px of the previous press on the same canvas.
- Scroll-wheel input over a canvas is delivered first to
  `App::on_canvas_scroll` in slot-local logical coordinates; a consumed wheel
  event stops underlying scroll containers from also scrolling.
- Native multi-touch pinch/pan/rotate gestures reach canvases through
  `App::on_canvas_gesture` at the last known pointer position.
- While a canvas holds focus, keyboard input arrives through
  `App::on_canvas_key_event` (unless a text editor owns the keyboard); returning
  `true` consumes the key so global shortcuts do not also fire.
- `App::canvas_cursor` / `App::canvas_cursor_spec` declare the cursor shown over
  a canvas, including named custom cursors registered via `App::custom_cursors`.
- While the pointer is over a canvas, holding Space marks canvas pointer events
  with `space_pressed`; the app owns the pan gesture.
- The host may return whether it consumed an event so normal Ame controls do
  not also activate underneath the canvas.

`CanvasPointerEvent` coordinate and pressure inputs are validated: the headless
scenario runner (`amec measure --scenario FILE.json`, `canvas_pointer` step)
rejects non-finite coordinates, out-of-range tilt values, and `pressure`
outside `0.0..=1.0` before dispatch. The same checks protect native pointer and
stylus paths.

## Declarative gestures in `.ame`

`GestureSurface` wires OS pinch/pan gestures directly to float bindings with no
host code:

```ame
GestureSurface(pinch: zoom, pan_x: offset_x, pan_y: offset_y) {
  Canvas("scene").grow(1)
}
```

- At least one of `pinch`, `pan_x`, `pan_y` is required.
- Deltas accumulate into the declared `Float` bindings through the runtime's
  `__ame_add_float_*` accumulator actions (`pinch` adds to the zoom binding;
  `pan_x`/`pan_y` add their axes).
- See `examples/gesture_surface.ame` for a zoomable/pannable surface.

## Drag & drop

- `DragSource` and `DropTarget` implement Ame-to-Ame dragging. Drop position is
  reported as `before`/`inside`/`after`. Holding a drag near a vertical or
  horizontal scroll viewport edge scrolls that viewport until the pointer
  leaves the edge zone or the content reaches its limit. Escape cancels a
  pending drop. Keyboard-driven dragging is covered by
  `tests/drag_drop_keyboard.rs`.
- Native OS file drags arrive as `FileDragEntered`, `FileDragExited`, and
  `FileDropped` events. Dropping on a `DropTarget` also invokes that target's
  action with the path as `payload`, or writes it directly to a `String`
  binding with `DropTarget(bind: last_dropped_path, accepts: [file])`.
- Cross-window dragging and full source-subtree previews are not implemented.
- Examples: `examples/drag_drop.ame`, `examples/file_drop_zone.ame`,
  `examples/file_drop_binding.ame`.

## Feel modifiers

Pointer-driven feel is declarative on any widget through modifiers:

| Modifier | Effect |
| --- | --- |
| `.press_scale(...)` | Spring-scale on press (default 0.96). |
| `.ripple(...)` | Expanding tap ripple ring. |
| `.drag_inertia(...)` / `.spring_back(...)` | Rubber-band drag with spring-back. |
| `.marquee(...)` | Rubber-band multi-select surface. |
| `.nudge(...)` | Arrow-key nudge with step, fine step, and shift multiplier. |
| `.snap_to_children(...)` | Scroll-snap to child boundaries. |
| `.snap_to_others(...)` | Magnetic snap and alignment guides. |
| `.scroll_driven(...)` | Scroll-linked `opacity`/`translate_x`/`translate_y`/`scale`. |
| `.pointer_lighting(...)` | Pointer-following highlight. |
| `.tilt(...)` | Pointer-following card tilt. |

Reduced-motion policy (`accessibility { reduced_motion: true }`) applies to
these transitions the same way as to property tweens — see
[motion.md](motion.md).

## Verifying gestures headlessly

- `amec measure --scenario FILE.json` drives scripted pointer, canvas, and
  keyboard steps without a window.
- `amec measure --list-targets` lists interactive elements with label, role,
  bounds, value, and binding.
- `UiTestHarness` in Rust drives coordinate clicks, focus traversal, text
  insertion, and slider drags for app-level tests (see
  [desktop-interaction.md](desktop-interaction.md#headless-rust-ui-interaction)).
- `cargo test --test platform_runtime_harness` covers host-side pointer,
  IME, and clipboard contracts.

## Related

- [custom-canvas.md](custom-canvas.md) — full Canvas host contract.
- [desktop-interaction.md](desktop-interaction.md) — desktop interaction model.
- [motion.md](motion.md) — springs, transitions, and reduced motion.
- [widget-catalog.md](widget-catalog.md) — `Canvas`, `GestureSurface`,
  `DragSource`, `DropTarget`, and `NativeSurface`.
