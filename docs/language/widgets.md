# Widget semantics

Part of the [Ame language reference](../ame-language.md).

- `TextField(binding, placeholder, action: changed, invalid: has_error)` requires a `String` app
  binding or a scalar String field inside `ForEach`; `Checkbox(label, binding,
  action: changed)` accepts a Bool app binding or row field. Add `mixed: some_selected`
  before `action:` to display the accessible mixed state for aggregate selection;
  activating it emits `true` so the host can select all rows. Named actions are
  shared across fields and checkboxes. User edits emit typed
  values (`Text` or `Checked`) through `AmeEvent::ActionInvoked`; Rust hosts can
  read them via `take_pending_event`, and C hosts can poll
  `ame_runtime_next_event_json`. The field is controlled: on every rebuild the
  declared binding is compared with what the editor shows — unchanged values
  keep the caret, selection, IME composition, and undo history, while a changed
  value replaces the text and resets that editing state. Rust fields can also
  attach `on_focus_change` (commit on blur without Enter) and sliders can attach
  `on_release` for one commit per gesture instead of per tick. Foreign frontends inject edits with
  `ame_runtime_emit_text_change` (or the generic `ame_runtime_emit_string_action`),
  `ame_runtime_emit_checkbox_change`, and
  `ame_runtime_emit_number_change`. The
  host decides validation, persistence, and
  application behavior, then writes accepted values back with `set_binding`.
  The optional `invalid:` expression must be `Bool`; when true, the field uses
  the theme's error border and the host accessibility tree maps the field's
  AccessKit node to `aria-invalid` (`accesskit::Invalid::True`) so screen
  readers announce the invalid state. Place a conditional `Caption` beside it
  for the validation message. The validation rule and message remain app-owned.
  `FormField("Email", error: email_error) { TextField(email, "name@example.com") }`
  provides the common vertical label/control/error arrangement. `email_error`
  must be a String binding, and its caption is omitted while the string is empty.
  This is a presentation helper: validation remains app-owned, and set `invalid:`
  on the input when the theme error border is also wanted.
  For host-driven (Rust) forms, `ame_ui::form::FormState` owns named text
  fields, synchronous validators, and item-to-item dependencies; it is the
  lower layer to reach for when validation must live in the host rather than
  in the tree. `set_value` re-runs the pipeline for the edited field and for
  every previously validated field whose cross-validator watches it; field
  validators run first and their message wins over a cross-field one.
  `add_cross_field_validator(field, watched, validator)` attaches the item-to-item
  rule (e.g. `confirm == email`); the closure receives a snapshot of every field
  value. See [`examples/form_validation_runtime.rs`](../../examples/form_validation_runtime.rs)
  (with `examples/form_validation_runtime.ame`) for the end-to-end pattern: the
  host maps `FormState` errors onto `invalid:` borders and `FormField error:` captions.
  At the default 16px body text size, TextField, Select, and Checkbox use a
  shared compact line-box height of 25.6px. Larger theme text expands the row
  enough to keep its glyphs visible. Card children use an 8px vertical gap.
  `examples/admin_bulk_selection.ame` shows an aggregate checkbox driven by a
  selected-count expression.

- `TextField(..., password: true, allow_reveal: true)` masks the value and adds
  a trailing reveal control (mouse click or Alt+R while focused). Password
  values remain masked in accessibility output and cannot be copied or cut.
- In a multiline `TextArea`, hold Alt/Option and drag to select a rectangular
  block across visual lines, including wrapped rows. Copy, delete, and typing
  apply to each selected row without splitting grapheme clusters.
- `TextField(..., submit_action: search)` attaches a separate submit event to
  Enter/Return. It fires only after IME composition has ended; text changes
  continue to use the normal change action/direct binding. TextArea keeps Enter
  for newlines and submits with the platform primary modifier plus Enter. The
  submit action can be a local `.ame` action or a host action declaration.
- `Rating(value, max, action_id)` previews stars up to the pointer and emits
  the hovered one-based value while dragging; clicking still emits on release.
- `SelectableText(template_or_expression)` displays a single-line label that
  can receive Tab or pointer focus, select text by dragging, and copy the
  selection with the platform copy shortcut. It is read-only: paste, cut, and
  text edits do not change the displayed value. It does not activate IME.
- `Markdown(template)` renders inline `**strong**`, `*emphasis*`, `` `code` ``,
  and `[label](target)` spans in one wrapping text node. Link targets and styles
  are carried in the shared tree; the renderer styles links but does not launch
  them automatically. Markdown is inline only; block syntax and nested markup
  are not interpreted.
- `Divider` paints a full-width horizontal separator line in the theme's border
  color. The bare `Divider` form paints a 1-logical-pixel line; `Divider(thickness: 4)`
  asks for a thicker separator in logical pixels (`1..=16`). It expands across the
  parent's main-axis width and carries no interaction. Combine with vertical spacing
  (`VStack(spacing:)` or `Padding`) as needed. It lowers to a fixed-height frame with
  a bordered, zero-radius child, so it is visible to hosts but not focusable.
  `TextArea(binding, placeholder, height, action: changed)` follows the same
  controlled String binding and typed host event contract as `TextField`, while
  requesting a fixed logical-pixel editor height. `ScrollView(height)` and
  `Spacer` lower to shared-tree layout primitives; `Grow(weight) { ... }`
  divides the remaining main-axis space among sibling panes by weight (for
  example, weights 3:1 allocate three quarters to the first pane and one
  quarter to the second). The weights are proportions, not pixel sizes. Put
  reusable weights and spacing values in imported `.ame` files with `const`
  declarations; see `examples/layout.ame`, `examples/spacing.ame`,
  `examples/breakpoints.ame`, `examples/components.ame`,
  `examples/motion.ame`, `examples/proportional_layout.ame`, and
  `examples/responsive_tokens.ame`.
  Animation durations can use the same imported integer constants; easing stays
  local to each animation because it describes that transition's character.
  See `examples/motion_tokens.ame` for a complete use.
  `Svg(source, width, height)`
  feeds the SVG renderer. `Icon("cursor", 20)` chooses a built-in vector icon
  and lowers to the same portable SVG node, so common interface icons do not
  need hand-written SVG markup. Built-in names include `cursor`, `move`,
  `rotate`, `scale`, `particle`, `force`, `collision`, `play`, `stop`,
  `folder`, `folder_open`, `search`, `eye`, `camera`, `light`, `environment`,
  `emitter`, `spark`, `grid`, `tree_branch`, `tree_end`, `home`, `check`,
  `add`, `chevron_right`, `close`, `more`, `upload`, `pause`, `next`,
  `previous`, and `settings`.
  `ProgressBar(percentage)` displays a 0–100 literal or
  reads an `Int` binding so hosts can update render or transfer progress.
  `Slider(binding, min: 0.0, max: 1.0, action: changed)` requires a `Float`
  binding and a declared host action. Dragging or using arrow keys emits a
  finite JSON number; the host applies its policy and writes the accepted value
  back with `set_binding`. Float bindings also work in scalar record fields.
  Optional style options keep a themed slider from fighting a monochrome or
  cinema-dark UI: `track_color`, `active_color`, and `thumb_color` take
  `#RRGGBB` strings, `track_thickness` takes 2–24 logical pixels, and `height`
  takes 16–96 logical pixels for the control box (the default is the shipped
  6px bar, 8px thumb, and 32px box, unchanged). For example
  `Slider(gain, min: -60.0, max: 6.0, action: gain_changed, height: 20, track_thickness: 10, active_color: "#E98245")`.
  All five also appear on the view-tree wire (schema v80) so JSON hosts can
  style a slider without forking the theme.
  `DragValue(binding, min: -100.0, max: 100.0, action: value_changed)` combines
  a compact numeric text field with a horizontal scrub slider. Scrubbing emits a
  finite numeric payload; text editing emits the entered string through the
  same action ID so the host can parse, validate, and update the Float binding.
  The host should ignore invalid or intermediate strings and update the binding
  only after parsing a finite number. Both child controls retain ordinary
  shared-tree semantics.
  Presentation expressions support typed `+`, `-`, `*`, `/`, `%`, comparisons, `&&`, `||`, unary `!`,
  unary minus, and parentheses with
  normal arithmetic precedence. Integers use checked arithmetic; division by
  zero and overflow report an action error instead of silently wrapping. `+`
  also joins two Strings; arithmetic never implicitly mixes Int and Float.
  `Select(render_quality, action: quality_changed) { Option("draft", "Draft") Option("final", "Final") }`
  requires a String binding and a declared host action. Options use stable IDs
  separate from their visible labels; IDs must be unique. The initial binding may
  use either an ID or one unambiguous visible label; IDs take precedence when they
  match. If the binding holds a value that matches no option ID and no
  unambiguous label, lowering does not reject the whole view tree; the widget
  falls back to the selection remembered from a previous build (or, when the
  build has never validated the binding, to the first declared option) and
  records a non-fatal diagnostic. Hosts read those diagnostics with
  `ame_ui::lang::AmeRuntime::take_lowering_notes()`; a host that wants strict
  checking should reject such states itself. Picking an option always emits
  its ID as a string, and the host
  writes the accepted value back to the binding. The menu also opens with Enter or
  Space, changes selection with the arrow keys, closes with Escape, and closes on
  an outside click. It flips above the control when the window has less room below,
  and long option lists scroll within the available menu area. Add
  `searchable: true` to the control arguments to show a case-insensitive inline
  filter field; for example,
  `Select(bind: region, searchable: true) { Option("jp", "Japan") Option("us", "United States") }`.
  The query filters labels while preserving each option's stable ID as the value. Filtering is
  ranked with the same scoring as the command palette: case-insensitive substring hits rank
  above fuzzy in-order subsequence matches, and ties preserve declaration order. Empty queries
  keep declaration order.
  `DropdownButton` is an equivalent spelling for command-like choices such as
  `DropdownButton(bind: sort_order) { Option("recent", "Recently edited") Option("name", "Name") }`;
  it shares the same popup, selection, keyboard, and accessibility behavior.
  `shortcut Primary "K" action toggle_palette;` wires an app-wide shortcut to a local action; headless
  `UiTestHarness::press_key` (or `App::on_shortcut`) dispatches via the same code path the native window
  uses, so `If(show_palette) { CommandPalette(...) } Else { ... }` becomes a keyboard-togglable palette.
  `CommandPalette(action: run_command) { Command("file.save", "Save Project", hint: "⌘S") Command("file.open", "Open Project…") }``CommandPalette(action: run_command) { Command("file.save", "Save Project", hint: "⌘S") Command("file.open", "Open Project…") }`
  is a keyboard-first command search: a query row above a filtered, ranked
  command list. Clicking the query row focuses it; typing narrows the list
  with prefix, substring, and in-order subsequence (fuzzy) matching, and hint
  text matches last. Up/Down move the highlighted row, Enter invokes the
  chosen command, Escape clears the query, and clicking a row invokes it
  directly. The chosen command's stable `id` is delivered to the declared
  host action as a string value (and to the Rust `on_change` callback);
  query edits reach the Rust `on_query` callback. The query, highlighted
  row, and recently-used history are node-scoped state, so they survive
  rebuilds without touching app bindings. Activating a command (Enter or a
  row click) remembers its id, and an empty query lists recently used
  commands first (most recent first) before the remaining declaration
  order; typed queries keep pure fuzzy ranking. `placeholder:` customizes
  the empty-query prompt; commands accept
  1–1024 entries with unique IDs (1–256 characters), labels (1–1024
  characters), and optional right-aligned hints (1–256 characters).
  While the palette is open and the highlighted row carries a non-empty
  hint, the palette paints the full hint string in a dedicated preview
  strip above the bottom edge (`PALETTE_PREVIEW_ROW_HEIGHT`, default 26px),
  so the right column hint can stay terse (`⌘S`) while the preview line can
  carry prose (`Save the active project to disk`). The hint is drawn in
  `secondary_text`; it does not change the wire schema — the
  `CommandPaletteView` reserves the strip at paint time only when the
  selected row's command declares a hint.
  Scopes are derived from the command ID prefix: typing
  `file: open` restricts the list to commands whose IDs start with
  `file.` (for example `file.new`, `file.open`, `file.save`) and ranks
  the rest of the query inside that scope; the bare `file:` lists the
  whole scope. `⌘K git:` shows every `git.*` command. The scope
  convention treats the prefix before the first `.` as a value; queries
  like `file: open` work with zero new schema or keyword plumbing — the
  scope is simply part of the palette query string. Scopes keep the
  keyboard-first show-hide pattern Kagari needs for its global command
  palette.
  Standard file I/O turns a picked path into contents and back:

  ```ame
  action load {
    file_dialog: pick_file;
    bind: project_path;
    filter: "Text";
    extensions: "txt,md";
    file_read: { path: project_path, into: project_content }
  }
  action save {
    file_dialog: save_file;
    bind: project_path;
    filter: "Text";
    extensions: "txt,md";
    file_name: "note.txt";
    file_write: { path: project_path, from: project_content, status: save_status }
  }
  ```

  Combined `file_dialog:` + `file_read:` (or `file_write:`) on one action is a
  standard picker-then-I/O: the dialog fills the bind target, then — only when
  both run through the same action — the read/write is re-dispatched against
  that fresh path. Cancelling the dialog resolves `file_read` as `null`.
  Standalone `file_read` is equally valid when the host supplies the path.

  `file_read` loads the file at the `path` String (or `String?`, null ⇒ read as `null`) state into the `String?`
  (or String) `into` state; missing or unreadable files read as `null`.
  `file_write` writes the `from` String/String? state to the file at `path`; a null path resolves as a
  skipped write (status reports `false`), mirroring the cancelled-dialog read-as-null rule.
  `file_write` writes the `String` (or `String?`) `from` state to the file
  at the `path` state and reports success through the optional `Bool?`/Bool
  `status` state; a null source writes nothing and reports failure.
  Desktop runtimes perform the I/O on a worker thread; these actions accept
  metadata only, and their bindings must be top-level `bind`s.
  `Diff(old_text, new_text)` renders a read-only text diff between two
  template or expression strings. Rows are resolved once per rebuild with a
  line-level LCS plus word-level highlight spans for replaced lines, so
  repaints and hosts never re-run the diff. Line numbers are guttered,
  deletions tint the old side, insertions tint the new side, and changed
  words get a stronger tint. `mode: split` (default) draws two synchronized
  columns; `mode: unified` draws a single `-`/`+` column. Inputs are limited
  to 5,000 lines and 1,000,000 characters per side; larger changes fall back
  to positional block alignment without inner matching. Wrap it in a
  ScrollView for long diffs.
  `FontPicker(font_family, action: font_changed)` binds a String state
  holding a family name. The picker lists the runtime's available families
  (deduplicated, alphabetically sorted, capped at 256) with a preview of
  each face; picking a row emits the family name through the declared
  action (and the Rust `on_change` callback). The family list is runtime-
  owned, so it is not part of the wire tree.
  `GradientPicker(gradient_css, action: gradient_changed)` binds a String
  state holding the canonical CSS string
  `linear-gradient(<angle>deg, <pos>% #RRGGBB, ...)` (2–32 stops, sorted by
  position). The editor paints the interpolated track with draggable stop
  handles: dragging a handle repositions it, clicking empty track inserts an
  interpolated stop, and every edit emits the full CSS string through the
  action (and the Rust `on_change` callback). The host writes the accepted
  CSS back to the binding to complete the round trip; invalid strings fail
  lowering with a diagnostic.
  `CurveEditor(curve_json, action: curve_changed)` binds a String state
  holding the canonical JSON `[[x, y], ...]` array of control points in a
  normalized 0..=1 domain (2–128 points, sorted by x, endpoints pinned to
  x = 0 and x = 1). The editor draws quarter grid lines and a smooth
  Catmull-Rom spline through the points: dragging a point moves it (inner
  points stay between their neighbors), clicking empty canvas inserts an
  interpolated point, and every edit emits the full JSON string through the
  action (and the Rust `on_change` callback). The host writes the accepted
  JSON back to the binding; invalid strings fail lowering with a diagnostic.
  Spring easings and keyframed curves are available for every animation
  target (SplitPane ratios, opacity, frame size, scale). `easing: spring(400)`
  selects a damped-spring curve normalized to land exactly on the target at
  the end of the declared duration; the argument is the damping ratio as an
  integer in 100–1000 (400 is underdamped and visibly overshoots, 1000 is
  critically damped with no overshoot). `easing: spring_physics(stiffness, damping, mass_milli)`
  selects the velocity-carrying physics spring: the renderer integrates the
  closed-form damped-spring ODE per frame and carries position *and* velocity
  across mid-flight retargets, so retargeting a `spring_physics` animation
  keeps the body's momentum instead of restarting the time curve. The third
  argument is mass in milli-units (`1000` = 1.0). `duration_ms` on the
  `.animate(...)` call acts as a hard deadline — the tween is force-settled
  when the wall-clock limit passes. Custom curves are written as
  `.animate(duration_ms: 320, easing: ease_out, keyframes: [(0, 0.0), (90, 1.35), (320, 1.0)])`;
  each `(at_ms, value)` pair is a time in milliseconds inside the declared
  duration and a fraction of the property's from->to range (values outside
  `[0, 1]` overshoot the target, mirroring `EaseOutBack`). Keyframe values
  interpolate through their segment easing (default or an optional third
  element per key, for example `(0, 0.0, ease_out)`); keys need not span the
  full duration — values before the first key hold the first key's value and
  values after the last key hold the last key's value. Keyframes override the
  spring/ease curve for the whole transition when present. A 60 fps UI can
  also stagger keyframes across siblings by scheduling later `duration_ms`
  values or by delaying bindings; per-child start delays are not a `.ame`
  primitive.
  `Button("Save", action: save).toast(on_success: "Project saved", priority: high)`
  binds a toast to the wrapped button's action. `priority:` accepts `low`, `normal`
  (default), `high`, `critical` and orders the overlay; the built-in overlay and the
  bounded queue evict the lowest priority entry first at capacity, so critical toasts
  survive informational spam bursts. `retry: action-name` on `.toast(...)` attaches a
  retry affordance to the failure toast; the failure row in the built-in notification
  inbox paints a Retry button that emits `AmeEvent::NotificationRetry { action_id }`,
  and the default `AmeRuntime` handler re-invokes the named action. `cancel: action-name`
  works the same way with `AmeEvent::NotificationCancel { action_id }`; rows paint both
  pills side by side when both are declared. The action resolves through the normal
  `AmeRuntime::invoke_action` path; on the first invocation the runtime pushes the
  declared message into the host-owned `ame_ui::notification::ToastQueue` as a
  `Success`/`Error` proposal (1-second duplicate collapse, 4-toast cap). Desktop windows
  drain the queue each presented frame and paint a stacked top-right overlay whose entries
  live for the toast's declared duration and vanish silently when expired (no `.ame` or
  host wiring required to see them). Headless hosts can call `runtime.drain_toasts()`
  themselves to consume proposals explicitly. Omitting `on_success` or `on_failure` keeps
  the silent arm silent.
  Host-owned `List<Record>` bindings can be updated incrementally without replacing the
  whole binding: `AmeRuntime::apply_list_patch(binding, &[ListEdit::Replace { index, record },
  ListEdit::Insert { index, record }, ListEdit::Delete { index }, ListEdit::Move { from, to }])`
  edits the list atomically — every edit is validated (record shape + VirtualList key
  uniqueness) before any state changes, a failing edit leaves the binding untouched, and
  the binding generation is bumped exactly as it is for `set_binding`. Instead of
  re-serializing a large List<Record> into JSON on every keystroke, hosts apply
  `ListEdit`s computed from the diff. `examples/list_patch.rs` shows a host wiring.
  Host-owned `List<Record>` bindings (Table `column_widths`, Table `selection`) persist through the
  versioned JSON round-trip pair `AmeRuntime::export_list_binding` / `import_list_binding`
  (`{"version":1,"binding":"...","entries":[...]}`): nested or enum fields are rejected; imports validate the whole payload before the binding is touched (atomic; a bad restore keeps the previous value).
  `Async(status) { loading: ..., error: ..., cancelled: ..., timeout: ..., content: ... }`
  renders declarative async boundaries for host-owned asynchronous work. `status` must
  be a `String` binding the host drives (usually via `AmeRuntime::bind_task_status`, which
  maps queued/running/cancelling → `loading`, success → `content`, timeout → `timeout`,
  cancellation → `cancelled`, and failure/panic → `error`). `loading:` and `content:` are
  required; `error:`, `cancelled:`, and `timeout:` are optional (defaults fall back to
  `content:`). The compiler requires those branches to be present; the host decides what
  values it writes. See [`examples/task_search.ame`](../../examples/task_search.ame) for the
  complete host-tracked pattern (`bind_task_status` + `bind_task_result` from a
  `TaskManager` worker).
  The declarative Future/Stream pattern pairs `Async(status)` (branch selection) with a
  bound list for streams: the host feeds `List<Record>` into a `VirtualList(...)`, and
  `Async(status)` picks loading/error/cancelled/timeout/content. There is intentionally
  no dedicated `.ame` stream keyword — a host-driven binding plus `Async(status) { ... }`
  covers the same contract while keeping the wire surface small. See
  [`examples/stream_feed.ame`](../../examples/stream_feed.ame).
  `SplitPane(Horizontal, inspector_ratio, action: inspector_resized) { ... }.animate(duration_ms: 250, easing: ease_out)``SplitPane(Horizontal, inspector_ratio, action: inspector_resized) { ... }.animate(duration_ms: 250, easing: ease_out)`
  takes exactly two children and a Float binding in the range 0.05–0.95. Drag
  the divider to emit the new numeric ratio; the host accepts it by updating
  the binding. `Vertical` divides top and bottom instead.
  `MultiSplit(Horizontal, action: panes_resized, ratios: [left_ratio, editor_ratio]) { ... }`
  composes three panes from the same constrained split primitive. It takes one
  Float binding per divider; each value is that divider's local ratio and must
  stay between 0.05 and 0.95. Divider events share the declared action ID; the
  target node ID identifies the divider, and the numeric event value is its new
  ratio. Resolve the ID against the current ViewTree to find the corresponding
  ratio binding, then write the value back so layout survives the next tree
  update. The composed layout also enforces a 5% minimum for every pane. See
  `examples/multi_split.ame`.
  `.opacity(panel_alpha).animate(duration_ms: 180, easing: ease_out)` applies
  the Float binding as composited alpha to the wrapped subtree. Updating the
  binding retargets from the currently sampled value, keeping repeated changes
  during a transition continuous.
  `.scale(hover_scale).animate(duration_ms: 180, easing: ease_out)` applies a
  center-anchored visual scale to the complete wrapped subtree while retaining
  its layout slot and original hit area. Scale changes retarget from the sampled
  value, so rapid hover updates do not restart from a stale factor.
  See [`examples/scale.ame`](../../examples/scale.ame) for a complete binding-driven
  example.
  `IconButton(...).dock(max_scale: 1.8, radius: 120)` magnifies the wrapped
  subtree as the pointer approaches its center, which is the desktop dock
  pattern. `max_scale` is the zoom applied at the pointer position (in
  `[1.0, 8.0]`); `radius` is the proximity radius in logical pixels. The
  layout slot and hit area do not change, matching `.scale(...)`.
  See [`examples/dock_magnify.ame`](../../examples/dock_magnify.ame).
  `HorizontalScrollView(900) { ... }` creates a clipped 900-logical-pixel-wide
  viewport. It scrolls horizontally from trackpad input, horizontal wheel
  events, or Shift+wheel and uses the same platform-specific momentum rules as
  vertical scrolling.
  `ZStack { Frame(width: 48, height: 48) { Image(...) } Positioned(right: 0, bottom: 0) { Text("●") } }`
  layers later children above the first child's measured box. `Positioned`
  accepts any combination of `top`, `right`, `bottom`, and `left` logical-pixel
  offsets (0–32768), and does not take space in the surrounding flow layout.
  When both opposing edges are specified, the child fills that constrained axis;
  this also gives a full-row positioned Button a hit target matching the row.
  Use a sized first child such as `Frame` when the overlay needs a predictable
  anchor box.
  `ScrollView(height, follow_bottom: pinned, scroll_to: request)` optionally
  follows newly appended content while the user's previous position was at the
  bottom. Changing the Int `request` binding issues a one-shot command: `-1`
  moves to the current bottom, while a non-negative value requests a logical-
  pixel offset. Scrolling upward suspends bottom-following until the user
  returns to the end; hosts can jump to the latest content by changing `request`.
  `Table(rows, key: id, ..., depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row)`
  renders the same flat preorder `List<Record>` with fold/collapse disclosure in the
  The usual "expand all / collapse all" pattern is first-class for Rust hosts:
  a `host_action` (e.g. `expand_all`) calling `AmeRuntime::set_expansion(binding, true)`
  flips every row's `expanded` Bool in the foldable collection in one call and
  invalidates the tree cache. Non-Rust host adapters do not expose `set_expansion`
  today; hosts targeting iOS, Android, Go, Python, Kotlin, Java, or Swift must
  implement expand-all by walking their own List<Record> binding and flipping
  the field (for Kotlin/Swift/Go/Java via direct `sendTree` replacement).
  first column. Rust hosts flipping a tree wholesale call `AmeRuntime::set_expansion(binding, expanded)`
  to toggle every row's `expanded` Bool at once. Each row's first cell is indented by `depth * 16`; rows with
  `has_children = true` paint a disclosure button (powered by the same Button +
  a11y hit-area as Tree) that sends `fold_action` with the row key as a string.
  Collapsing a parent hides its descendants until `expanded` flips back; the
  virtual list sees only the visible rows. Fold cannot be combined with `sort_*`
  or `filter` bindings — preorder fold semantics and re-ordering don't mix.
  Undo is wired declaratively per action: `action bump_a { undo: drop_back; redo: drop_forward; count = count + 1; }`
  registers the change in AmeRuntime's command history when `invoke_action_with_context` executes; the host drives
  `AmeRuntime::undo()` / `redo()` on the declared inverse actions (or leaves shortcuts for the host to wire as
  `Primary+Z` / `Primary+Shift+Z` like any action). `AmeRuntime::can_undo()` / `can_redo()` report availability.
  `examples/global_shortcuts.ame` shows the shortcut plumbing side of the contract.
  Built-in undo/redo intrinsics: `action undo;` and `action redo;` (both with no body) are wired to the runtime's own `UndoHistory`. A user action like `toggle_playback { undo: revert; playing = !playing; }` is recorded in history automatically and undoes cleanly via Primary+Z. Bodyless `undo`/`redo` dispatched through the intrinsic does NOT re-record itself — keeps the redo stack consistent after pop_undo/pop_redo. Example: `examples/global_shortcuts.ame`.
  Typed undoable bindings: `undoable bind name: Type = initial;` marks a binding
  as part of the runtime's own `UndoHistory` (default: 100 entry cap). Any action that
  mutates a tracked binding atomically records a snapshot step in history — no
  `undo:`/`redo:` metadata or manual `record_history` calls needed. The
  `undo`/`redo` intrinsics priority-restore the undoable history; the existing
  action-name-based UndoHistory kicks in for non-undoable-tracked actions. See
  `lang::tests::undoable_bind_round_trips_through_intrinsic`.
  Undo budget DSL: `undo { limit: 50; byte_budget: 1048576; }` opts the
  runtime's `UndoHistory` into an entry cap and a retained-snapshot byte budget
  (undo + redo + open transaction). Both are optional; omitting `limit` keeps the
  default of 100 and omitting `byte_budget` leaves byte retention unbounded.
  The byte estimator counts each snapshot's name bytes plus a recursive size
  estimate of binding values. See `lang::tests::undo_config_block_controls_limit_and_byte_budget`
  and `undo_config_block_rejects_unknown_options`.
  `Breadcrumb(action: navigate) { Item("Home", target: "home") Item("Acme") }` lowers to the
  shared accessible breadcrumb (`View::accessible` over an HStack): every item except the last
  becomes a small secondary ghost button dispatching `action` with the item's `target` as the
  action value; the last item renders as plain text (the current page). `Item` requires
  `target:` on all but the last entry; the current-page item may omit it. Intended for host
  navigation handlers paired with the Rust `ame_ui::view::Breadcrumb` helper.
  `Badge("3 unread", tone: neutral)` lowers to the shared `Badge` pill widget
  (tones: `neutral` (default), `primary`, `destructive`). The template supports `{interpolation}`
  like `Text(...)`. `HitArea(label, action: save, role: button) { ... }` lowers to a paint-free
  `AccessibleHitArea` wrapper (role is optional, defaults to `button`; known
  roles: `group`, `heading`, `button`, `checkbox`, `textfield`, `textarea`,
  `slider`, `select`, `image`, `status`) that registers in hit testing and the
  accessibility tree (`role` + name from `label`) and dispatches `action` when
  pressed. The child subtree paints normally; the hit area itself paints nothing.
  Use it for icon-only tap targets that must not paint a visible material.
  `Ledger("title", kind: backup|saved_search) { ... }` — dedicated painted pane
  with an opaque header band: `PRE-RESTORE SAFETY` for `backup`, `SAVED SEARCHES`
  for `saved_search` on the left, `title` right-aligned, then the ordinary widget
  children below the band. Rows are composed views; no owned data schema — the
  host binds the backing list via the ordinary `set_binding` path.
  `Indent(depth) { ... }` adds 16 logical pixels of leading inset per tree level,
  clamped to depths 0–64. It lowers to the shared `Padding` node, so it works with
  Rust and foreign hosts without a tree-specific renderer. `Tree(rows, key: id,
  depth: depth, label: label, has_children: has_children, expanded: expanded,
  selected: selected, select_action: select_row, toggle_action: toggle_row)` takes
  a flat preorder `List<Record>` with Int depth, String label, Bool state fields,
  and a stable String or Int key. It hides descendants of collapsed rows.
  Disclosure changes send the row key as a string. Row selection sends a
  structured action value `{group, key, mode, anchor_key?}`: `replace` for a
  plain click, `toggle` for Command-click on macOS or Ctrl-click on Windows/Linux,
  and `extend` for Shift-click. The host applies it to the full collection and
  writes selected fields back, so virtualized/off-screen rows remain selected.
  Up/Down moves focus and sends the same selection request for the adjacent
  visible row in that Tree selection group; Shift+Up/Down extends from the
  current selection anchor. When movement reaches the edge of the currently
  materialized virtual rows, the viewport reveals the adjacent row and replays
  the pending navigation after that row has been built.
  Optional `where:`, `sort_by:` and `sort_order:` clauses apply the same
  filter/ordering contract as `ForEach`, adapted to the hierarchy.
  `where:` keeps rows matching the predicate *and their ancestors*, so a
  surviving parent carries its filtered children (the row record is bound as
  `row` in the predicate; unmatched descendants of kept rows are dropped).
  `sort_by:` stably reorders sibling groups by a scalar field (Int, Float,
  Bool, String); children always follow their sorted parent, so the depth
  interpretation the collapse pass relies on is preserved. `sort_order`
  defaults to `ascending`. Sorting and filtering run before row virtualization,
  and the `where:` expression's external binding reads participate in the
  runtime's build-cache invalidation.
  With a tree row focused, Right expands a collapsed parent and Left collapses
  an expanded parent by invoking its existing `toggle_action` with that row key.
  Optional `height`,
  `row_height`, and `overscan` settings configure the viewport (defaults 360,
  28, and 3); only visible rows plus overscan become view nodes. The runtime
  scans the flat source to validate keys and find rows visible after collapse,
  with a one-million-row safety limit. The host owns source rows and writes
  updated expansion/selection state back. `examples/layer_tree.ame`
  shows the pattern.
  `Table(layers, key: id, height: 480, row_height: 34, overscan: 4, horizontal_scroll: 720, sort_action: sort_layers, sort_field: order_field, sort_descending: order_descending, filter: search_text, selected: selected, select_action: select_layer) { Column(name, "Name", width: 220) ... }`

  `sort_field` is a `String` binding updated automatically by the selected
  header; `sort_descending` is a `Bool` binding toggled when the active column
  is selected again. The same header action value is still sent to the host.
  `filter` names a `String` binding and matches case-insensitively across the displayed columns.
  Sorting and filtering run before row virtualization, so the viewport and row
  selection use the filtered order.
  shows scalar record fields in equal-width columns with a persistent header
  and a stable-keyed virtual row window. Add both `selected: field` and `select_action: action` to make whole rows selectable; the Bool field controls the selected appearance, while the host applies replace/toggle/range intents by stable key. It accepts one to sixteen distinct
  scalar columns and up to one million source rows. With `sort_action`, clicking
  a heading emits its record field name as a string and updates the configured
  sort bindings locally. The host still receives the action and owns the source
  collection. With a selected row focused, the platform copy shortcut copies
  that row's cell text as TSV; tabs, line breaks, and quotes inside a value are
  escaped so they stay within the copied cell. `examples/table.ame` shows the layout.
  Column dividers are draggable at the right edge of a fixed header cell.
  Dragging reports `AmeEvent::TableColumnWidthChanged { target, column, width }`
  through the normal event stream so hosts can persist the resize; native
  table accessibility semantics are not wired yet.
  `column_widths: binding` seeds column widths from a `List<Record>` binding of
  `{ index: Int; width: Int }` records; the binding wins over `Column(..., width: N)`
  for the addressed indices. Hosts persist drag-resized widths by mutating the
  binding and rebuilding. `examples/table_column_widths.ame` shows the pattern.
  `horizontal_scroll` adds a fixed-width horizontal viewport and synchronizes
  the header with the virtualized body. In this mode every column must declare
  `width`, and the combined column width is capped at 32768 logical pixels.
  `frozen_columns: N` keeps the first N columns visible while the remaining
  columns scroll horizontally; N must leave at least one scrollable column and
  the frozen columns must fit inside the viewport. See
  `examples/table_horizontal_scroll.ame`. Rust callers can use
  `View::table_with_horizontal_scroll(...)` or
  `View::table_with_frozen_columns(...)` for the same synchronized layout.
  The Rust builder requires explicit widths so its scroll geometry is
  deterministic; each row must provide one cell per column:

  ```rust
  let table = View::table_with_frozen_columns(
      "assets",
      720,
      1,
      520,
      36,
      vec![
          TableColumn::new("Name").width(240),
          TableColumn::new("Format").width(120),
          TableColumn::new("Status").width(220),
      ],
      rows,
  )?;
  ```

  `DragSource(layer.id, action: drag_started) { ... }` and
  `DropTarget(action: layer_dropped) { ... }` provide same-window pointer and
  keyboard drag-and-drop. Pointer dragging fires the source action after a
  5-logical-pixel threshold; keyboard pickup fires it immediately. A String or
  Int payload is normalized to a string. Releasing over the
  topmost target invokes its action with `{payload, position}`; `position` is
  `before`, `inside`, or `after`, selected from the target's top, middle, or
  bottom quarter. The action's target path identifies the destination row.
  A pure-`.ame` drop zone can bind the dropped file's path without any Rust
  host handler: `DropTarget(bind: last_dropped_path, accepts: [file]) { ... }`
  writes the path into the declared String binding when the OS drop lands on
  the target, and does not invoke a host action (`bind` and `action` are
  mutually exclusive). See `examples/file_drop_binding.ame` and
  `tests/file_drop_binding.rs`.
  Hosts own reorder/move policy and update the source binding. Dragging shows a
  matching insertion line or inside outline, plus a compact floating ghost labeled
  with the payload while a pointer drag is active. The ghost is a lightweight
  identifier preview, not a snapshot of the source subtree. Drag sources participate in Tab
  focus order: press Space or Enter to pick up, use Up/Down to choose a target,
  press Space or Enter to drop, and Escape to cancel. Up/Down at the visible end
  of a list scrolls its vertical viewport by about one row so virtualized targets
  can enter the navigation range. A subsequent key press reanchors to the new
  visible edge; at the true end of that viewport, navigation continues to the
  adjacent visible target in tree order, including another scroll region.
  Leaving the window cancels pointer dragging. Holding a pointer drag near a vertical or horizontal scroll
  viewport edge scrolls that viewport until the pointer leaves the edge zone or
  the content reaches its limit. Cross-window dragging and full source-subtree
  previews are not implemented yet. Keyboard navigation is
  linear in rendered tree order rather than spatially directional.
  `examples/drag_drop.ame` shows the contract.
  Native OS file drags are reported to the app as `FileDragEntered`,
  `FileDragExited`, and `FileDropped` events. Entered/dropped events contain a
  lossy UTF-8 path and optional logical pointer coordinates; the host decides
  how to accept and process the file. If dropped over a `DropTarget`, Ame also
  invokes that target's action with the path as `payload` and its relative
  `before`/`inside`/`after` position, while still delivering `FileDropped`.
  This makes `DropTarget` a file-drop zone as well as an Ame-to-Ame drop
  target; the host handles the path payload in its declared action. See
  `examples/file_drop_zone.ame` for a minimal media-import surface.
  A `.ame`-only drop zone can also bind the dropped path directly:
  `DropTarget(bind: last_dropped_path, accepts: [file]) { ... }` writes the
  path into the declared String binding through the runtime's implicit
  `__ame_binding_update_*` accumulator actions — no host callback needed
  (`bind:` and `action:` are mutually exclusive). See `examples/file_drop_binding.ame`.
  OS pinch/pan gestures have an equivalent declarative wiring:
  `GestureSurface(pinch: zoom, pan_x: offset_x, pan_y: offset_y) { ... }`.
  Over the surface, pinch deltas accumulate into the declared Float
  bindings via the runtime's `__ame_add_float_*` accumulator actions
  (`pinch` adds to the zoom binding; `pan_x`/`pan_y` add their axes). At
  least one binding is required. No host code is needed to build a
  zoomable/pannable surface from `.ame` alone. See `examples/gesture_surface.ame`.
  Desktop apps can also open a native picker from an action:
  `action choose_file { file_dialog: pick_file; bind: selected_path; title: "Open"; filter: "Images"; extensions: "png,jpg"; }`.
  The result binding must be `String?`; after the asynchronous dialog closes, it
  receives the selected path, or `null` when the user cancels. `save_file` and
  `pick_folder` are also supported. These actions require the desktop runtime;
  use the returned path in host code when the app needs to read or write file
  contents. See `examples/native_file_dialog.ame` for all three operation forms.
  A view can attach a secondary-click menu with
  `.context_menu() { Item("Copy", action: copy_item) Item("Delete", action: delete_item) }`.
  Menu actions must be declared host actions. The menu opens beside the pointer,
  closes with Escape or an outside click, and supports Up/Down plus Enter or
  Space. The host receives `ActionInvoked` with the wrapper target ID and chosen
  action name.
  `Tabs(selection, action: selection_changed) { Tab("home", "Home") { ... } }`
  requires a String binding and a host action. Selecting a tab emits its ID as
  the action's string value; the host writes the accepted ID back to the
  binding, and Ame rebuilds the selected page. Tab IDs must be unique ASCII
  letters, digits, `_`, or `-`. Inactive pages leave the tree and their
  transient widget state is discarded, matching the runtime's normal removal
  policy.
  `Tabs(selection, action: selection_changed, keep_alive: true) { ... }`
  keeps every page mounted while only the bound page is painted and interactive.
  Hidden pages are laid out at zero size and register no focus or hit test, so
  they cost neither input handling nor raster time — but the view-state store keeps
  their identities (and transitively every descendant widget's remembered state,
  such as caret position, scroll, and focus) for the lifetime of the app. This is
  how business-class screens keep their tabs alive. `keep_alive:` defaults to
  `false`, which preserves the unmount-on-switch behavior described above.
  See `examples/tabs_keep_alive.ame`.
  `Image(data_uri, width, height)` displays a bounded
  PNG, JPEG, WebP, or GIF base64 data URI using cover fitting. GIF data URIs
  with multiple frames play automatically; PNG/APNG and animated WebP still
  render as a static image. `AssetImage(id,
  revision, width, height)` references host-owned image bytes through the shared
  revisioned asset contract. These are reusable UI capabilities and do
  not embed application-specific list or task behavior.
