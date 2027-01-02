# Controls, pickers, and navigation

Part of the [Ame language reference](../ame-language.md).

- `DatePicker(due_date)` binds an ISO `YYYY-MM-DD` String state to a month
  calendar. The ◀/▶ header buttons page the displayed month without touching
  the bound date; clicking a day delivers a real calendar date (leap years and
  month lengths validated) through the implicit binding update, or a declared
  `action:` for host-driven flows.
- `ColorPicker(accent)` binds a `#RRGGBB` String state to a hue/saturation/value
  picker. Pointer drags update the binding continuously; add
  `action: changed` to route changes to a declared host action instead of the
  implicit binding update.
- `Stepper(amount, step: 0.5, min: 0, max: 10)` binds a Float state to an
  adjustable numeric field. The −/+ buttons deliver clamped values through the
  implicit binding update, or a declared `action:` for host-driven flows.
- `Pagination(page, total)` binds 1-based Int page and total states to a
  compact ◀ page/total ▶ pager. The arrows deliver `page-1`/`page+1` clamped
  to `1..=total` through the implicit binding update, or a declared `action:`
  for host-driven flows.
- `Timeline(playhead, duration: 90, height: 96)` binds a Float state to a
  time axis with adaptive ruler ticks (M:SS labels chosen so labels never
  collide), a scrubbable playhead, and node-scoped pan/zoom. Dragging the
  ruler scrubs the playhead through the implicit binding update or a
  declared `action:`; dragging the track area pans; plain wheel pans and
  Ctrl/⌘+wheel zooms around the cursor; `zoom:` seeds the initial pixels
  per axis unit and `offset:` (Float or `Float?` binding) controls the pan
  offset from host state. A timeline is focusable (Tab or click):
  Left/Right step the playhead by one ruler subdivision (Shift: a whole
  major tick), Home/End jump to the start/end, and the view scrolls
  minimally to keep the playhead visible. `header_indent: 104` shifts
  ticks, grid, and playhead past a lane-header column so a host canvas
  shares the exact coordinate origin. Axis modes: `bpm: 120.0` (optionally
  with `time_signature: "4/4"` or `[6, 8]`) draws measure-number labels
  and beat ticks derived from a constant BPM over a seconds domain;
  `beats_domain: "4/4"` instead makes the whole timeline musical —
  playhead, duration, zoom (px/beat), offset, markers, and regions are all
  in beats (one beat = one quarter note, a measure spans
  `numerator * 4 / denominator` beats) and ticks land on exact beat
  fractions independent of tempo, for hosts that convert beats↔samples
  with their own tempo map. `beats_domain` is mutually exclusive with
  `bpm`/`time_signature`. Add `markers: list` to draw ruler
  and track markers from a `List<Record>` binding whose records carry a
  numeric `time` field and a `String` `label`; add
  `loop_start: a, loop_end: b` and `selection_start: c, selection_end: d`
  (number or `Float?` bindings, `null` clears the region) to draw the loop
  and selection bands. Region bounds outside `0..=duration` fail to lower
  with a range diagnostic. Marker flags drag along the ruler, region
  boundary handles resize, and dragging a painted band in the track area
  moves the whole region; the Rust API reports these edits through
  `on_marker_move(index, time)`, `on_loop_region_change(start, end)`, and
  `on_selection_change(start, end)` (positions in axis units). Double-clicking
  the ruler's empty tick area requests a new marker via `on_marker_add(time)`,
  and double-clicking an existing flag requests its removal via
  `on_marker_delete(index)`; the host owns the marker list and rebuilds it.

  In `.ame`, declare the named action in each interaction option you want to
  handle. Positions use the timeline's axis units and marker indices start at zero.

  | Option | Host action value |
  | --- | --- |
  | `on_scrub` | Playhead time as a Float |
  | `on_navigate` | JSON string with `zoom` and `offset` |
  | `on_marker_add` | New marker time as a Float |
  | `on_marker_move` | JSON string with `index` and `time` |
  | `on_marker_delete` | Marker index as a Float |
  | `on_loop_change` | JSON string with `start` and `end` clamped to the timeline duration |
  | `on_selection_change` | JSON string with `start` and `end` clamped to the timeline duration |

  An explicit interaction option takes precedence for that gesture. The
  `action:` and `on_keyframe_move:` shorthand still provide the legacy
  scrub and marker-move fallback. To drive the ruler from the CLI, use
  `amec measure --click at:X,Y` with logical viewport coordinates.
- `Accordion("Details", expanded: false) { ... }` renders a collapsible
  section: clicking the header toggles the single body child. The open state
  is node-scoped, so sibling sections stay independent; `expanded:` seeds the
  initial state from a Bool expression.

- `Button("Save", action: save, tone: primary, size: regular)` selects a
  semantic button role and density from the Ame theme. `secondary` suits
  navigation and low-emphasis actions; `destructive` uses the palette's
  destructive colors; `ghost` renders a transparent surface that gains a
  restrained overlay on hover or press; `overlay` reveals icon or label over
  artwork without covering it at rest. `small`, `regular`, and `large` affect text size, padding,
  height, and corner radius together. The compiler rejects unknown, repeated,
  or unsupported button options at their source location. These values lower
  into the existing shared tree style fields, so every host gets the same
  interaction states and OS-independent semantics. Hover and press feedback
  use the active theme automatically; `.ame` does not yet expose arbitrary
  per-widget hover/pressed colors. `disabled: !can_save` accepts a Bool
  expression and renders the theme's disabled treatment while suppressing
  activation. Add `.tooltip("Save the project")` to a Button to show a small
  hint after the pointer rests over it; the hint disappears when the pointer
  leaves or the button is disabled. Tooltip text is limited to 512 characters.
  `loading: save_pending` also accepts a Bool expression. While true, the button
  keeps its measured size, shows the built-in spinner, and ignores pointer,
  keyboard, and accessibility activation. The canonical host wiring is
  `bind_task_status("save_status", None, task_id)` plus
  `loading: save_status == "loading"` — the unlock is automatic on
  success/failure/timeout/cancellation because the runtime flips the binding.
  See [`examples/task_loading_button.rs`](../../examples/task_loading_button.rs)
  with `examples/task_loading_button.ame` for the worked pattern; cancellation
  and failure remain host-owned decisions. This is the visual/interaction
  bridge, while task ownership and cancellation remain with the app or host.
  To supply custom visible content, add a block after the explicit action form:
  `Button("Save project", action: save) { Icon("check", 16) Text("Save") }`.
  Multiple direct children are placed in a centered horizontal row with 8px
  spacing. The first string remains the accessible name and fallback label;
  the supplied views provide only the button's presentation.
  Built-in icons accept an optional `color: "#RRGGBB"` such as
  `Icon("check", 16, color: "#57A6FF")`. This recolors every colored path in
  that built-in icon to one monochrome tint; without it, the standard palette
  remains. This option does not recolor arbitrary `Svg` or `AssetImage` content.
- `Button("Open", action: open, icon: "folder")` renders a built-in icon beside
  the label; an icon-only button passes the icon name as the label
  (`Button("folder", action: open, icon: "folder")`). The icon is tinted to the
  button's text color, scales with the button density, and participates in the
  measured width.

- `Table(..., selection: selection_binding)` binds a `List<Record>` of records
  carrying the row key to the table's selection, rather than using a per-record
  `Bool` marker. The selection binding controls row highlight from the host side;
  `select_action` still fires when a row is clicked. Mutually exclusive with
  `selected:`.
- `Table(..., column_widths: widths_binding)` binds a `List<Record>` of
  `{ index: Int; width: Int }` records over the column indices. Indices missing
  from the list keep their declared `Column(..., width: N)`. Dragging a header's
  right divider fires `AmeEvent::TableColumnWidthChanged` (Rust hosts) so the
  binding can be updated to the persisted widths.
- `Switch("Label", binding)` (.ame control) renders the pill-shaped toggle as
  a dedicated `Switch` widget with track, knob, label, states, and a11y
  `Role::Switch`; Rust view macro: `view! { Switch("Label", state) }` →
  `View::Switch(SwitchView::new(label, checked))`. The pointer toggles it like
  a checkbox and `.ame` emits the same checkbox-change action payload.

- `NavigationItem("Home", width: 240, selected: page == \"home\", group: \"sidebar\", key: \"home\", action: go_home) { AssetImage(\"app.nav.home\", 1, 20, 20) }` builds a reusable, accessible navigation control. The application supplies its own icon view, so SVGs and registered assets stay app-owned. The standard row composes icon and label with a shared selection background and accent rail; compact mode keeps the icon hit target and exposes the label to assistive technology. Selection keeps the label in the regular text color. `width` is a positive integer on current revisions; `selected` (a Bool expression) and optional `compact` must be Bool. Keys must be unique within a selection group. The keyword lowers to the same `View::navigation_item(...)` constructor the Rust API exposes.
- `Text("Section label", size: 12)` overrides body text size in logical pixels
  while retaining the body text role and current theme colors. The allowed range
  is 1–512; `Title` and `Caption` keep their semantic theme sizes unless the
  source uses `Text` for an explicit hierarchy level.
