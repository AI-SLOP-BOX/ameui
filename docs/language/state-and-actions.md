# State, actions, and two-way controls

Part of the [Ame language reference](../ame-language.md).

Two-way built-in widgets (`Checkbox`, `Switch`, `Slider`, `Stepper`, `Rating`,
`TextField`, `TextArea`, `DragValue`, `ValueSlider`, `Select`, `FontPicker`,
`GradientPicker`, `CurveEditor`, `Tabs`, `ColorPicker`, `DatePicker`) accept a plain
local `state` slice of a matching type as their first argument — not only a host
`bind`. The control writes the new value back through a declared local `action`
(see the two examples):

```ame
state volume: Float = 25.0
action volume_up {
  volume = volume + 12.5
}
view {
  Slider(volume, min: 0.0, max: 100.0, action: volume_up)
}
```

`host_action_types` registers implicit two-way payloads so conflicts across control
kinds resolve deterministically (`Slider` + `String` action, `Checkbox` + `Int` action,
...). Local actions declared against the same value type as a host action do not
conflict. What still requires a host `bind`:

- values the host owns or restores elsewhere (undo snapshots, form reset,
  cross-widget dependencies on a single source of truth);
- payloads passed to host actions via `Widget*action`-shape events (form-field
  `submit_action`, `Select`'s option-id report, tab change events);
- anything the runtime can't infer on its own — today the action signature is fixed
  per control kind, so each payload uses the widget default type.

See `examples/local_state_two_way.ame` (`Checkbox`, `Switch`, `Slider`, `Stepper`,
`Rating`, `TextField` on local state) and `examples/local_state_pickers.ame`
(FontPicker/CurveEditor/GradientPicker/DragValue/Stepper/Switch on local state). These
two shipped examples are the canonical reference today; the widget × payload matrix
coverage lives in `src/lang/tests.rs` (search `local_state_drives_`).

- `Int`, `Bool`, and `String` are distinct types. A state may declare its type
  explicitly or infer it from its initial literal. `+` accepts two integers or
  two strings; mixed types are a compile error. Assignments must match the
  declared state type.
- Two-way controls (Checkbox/Switch/Slider/TextField/Stepper/Rating) accept
  any matching-typed declared `state` or host `bind` — `state` values round-trip
  through the runtime, and the local `action` block updates them on change;
  `bind` values round-trip through `AmeRuntime::set_binding` and host action
  handlers.
- Actions run sequentially against app state. A failed action leaves state
  unchanged. Rebuilding `view` evaluates templates from the new state.
  Statements are `name = expr;`, `name += expr;`, `const name = expr;`, or
  `if (cond) { ... } else { ... }` (with optional `else`, and nesting allowed).
  `const` temporaries live only for the action invocation — they are never
  written to app state, cannot shadow app state or constants, and are in scope
  for later statements in the same action (including inside `if` branches);
  they disappear when their lexical block exits.
  Statement terminators are optional everywhere: `bind count: Int = 0`,
  `count = count + 1`, and in-line action bodies all compile without trailing
  semicolons. Semicolons between statements remain legal.
- Action names are stable semantic identifiers. The current tree node ID is
  only a routing ID for that particular tree snapshot.
- `action name;` declares a host event. `invoke_action` queues it and
  `take_pending_action` returns it to an embedding host. The host updates values
  declared with `bind` through the typed `set_binding` API. This is the normal
  path for application behavior. One host action can be reused by many controls;
  each emitted event may carry its typed value and stable `target` path. For a
  control inside a keyed `ForEach`, that path includes the row key, so the host
  can identify the affected item without inventing one action name per row.
  `Button("Apply") { state_value = state_value + 1; }` is an inline local action
  for `.ame` state. Inline blocks currently update `.ame` state only; they do not
  call host functions or capture row values as host-action arguments.
  When a host binds a `TextField` to its query and wants to avoid running an
  expensive search on every keystroke, it should throttle at the host side:
  `ame_ui::search::Debouncer` accepts `Duration::from_millis(N)` and supersedes
  every `push` with the latest value. The host's `on_event` pushes the query;
  a tick (or the next frame flag) calls `take_due()`, which yields only after
  the quiet window elapsed. Gates: host-supplied `take_due` returns `Some(value)`
  exactly once per pause burst; use `take_now` to flush regardless of quiet
  window. The `.ame` runtime intentionally does not defer actions across the
  binding; the host owns the expensive work.
- Selection groups (Table rows, Tree rows, `ForEach` rows with `.select()` behaviour) form a
  keyboard chain on the desktop app: `Tab` enters/leaves the chain, `Up`/`Down` move focus,
  `Home`/`End` jump to the first/last row in the same group, `PageUp`/`PageDown` move ten rows
  preserving the group (clamped at edges), `Enter` activates the focused row's `select_action`,
  and `Shift+Arrow` extends the selection range where the widget supports ranges. The same keys
  are wired through `UiTestHarness::tab` / `press_key`, so `amec measure` assertions prove the
  chain the real pump dispatches.

- For a host-owned scalar binding, input controls can omit the named action
  and use `TextField(bind: query, "Search…")`,
  `TextArea(bind: notes, "Notes…", 180)`,
  `Checkbox("Enabled", bind: enabled)`,
  `Rating(bind: score, max: 5)`,
  `Slider(bind: opacity, min: 0.0, max: 1.0)`, or
  `Select(bind: quality) { ... }`. Ame updates its runtime binding immediately
  and emits a generic host event. Rust hosts can identify it with
  `HostAction::binding_name()`; the C ABI JSON includes a `binding` field. The
  reserved action ID `__ame_binding_update_<binding-name>` remains an internal
  compatibility detail. The embedding host should mirror the event value into
  its own model. List row fields still use a named action so the host can apply
  its row update policy. `DragValue` keeps an explicit action
  because its text editor emits intermediate strings while its numeric binding
  only accepts finite numbers. See `examples/ame_direct_bindings.ame`.
  `Rating(bind: score, max: 5)` accepts an `Int` binding in the inclusive
  range `0..=max`; zero means unrated. Clicking a star updates the binding
  immediately and emits the one-based rating through the usual action event.
  Use `Rating(score, max: 5, action: rating_changed)` when the host should
  receive the change under an explicit action ID; that action carries the
  selected one-based value as decimal text, matching button action payloads.
  The maximum is limited to 1 through 10. Dragging from one star and releasing
  on another commits the release-point value. A filled-star hover preview and
  continuous value notifications while dragging are not implemented.
