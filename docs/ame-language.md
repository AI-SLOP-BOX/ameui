# Ame language, version 0.9

Ame's user-facing language is `.ame`: it describes UI, layout, presentation
bindings, and named user events. Application rules and service integration
stay in Java, JavaScript, Go, Rust, Python, C++, or another host language. Ame
does not add a general-purpose application VM or package ecosystem. Its native
runtime is the GUI renderer and input/layout backend. Rust can embed that
runtime directly; other hosts can exchange typed values and events over the C
ABI or run an `.ame` program through the native JSON Lines host.

## First executable subset

```ame
app Counter {
  window {
    title: "Ame Counter"
    size: 960, 640
    min_size: 520, 400
    titlebar: visible
    transparent: false
    always_on_top: false
  }
  theme light;

  bind count: Int = 0;
  bind query: String = "";
  bind include_archived: Bool = false;
  action increment;
  action query_changed;
  action archived_changed;
  shortcut Primary "N" action increment;

  view {
    VStack(spacing: 12) {
      Title("Ame Language")
      Text("Count: {count}")
      If(count > 0 && !include_archived) {
        Caption("There are active items")
      }
      If(Length(query) == 0 || count == 0) {
        Caption("Start by adding an item")
      }
      TextField(query, "Search…", action: query_changed)
      Checkbox("Include archived", include_archived, action: archived_changed)
      Button("Add", action: increment)
    }
  }
}
```

The host owns `count` and the behavior of `increment`. The UI compiler checks
the binding's declared type, lowers the named event to the shared tree, and
routes it back to the host. `state` and inline action blocks are also available
for small presentation-local interactions; they are not the place for domain
logic, I/O, or host services.

App-wide shortcuts can target either a host action or a presentation-local
action. `Primary` means Command on macOS and Control on Windows/Linux. Modifier
matches are exact, and shortcuts are ignored while a text editor or IME owns
input:

```ame
action undo;
action redo;
shortcut Primary "Z" action undo;
shortcut Primary Shift "Z" action redo;
shortcut "Space" action toggle_playback;
menu "File" {
  item "Save" action save;
}
```

`menu` creates a native application menu group; each item references an
existing local or host action. The action identifier is also the stable menu
event identifier. The current desktop backend installs these groups on macOS
and Windows. The present Linux winit backend cannot attach GTK menu bars. Menu
groups are configured when the native window is created, so changing a locale
after startup does not yet relabel the OS menu.

## Grammar subset

```text
program       = "app" identifier "{" declaration* "}"
declaration   = window | theme | enum | const | state | binding | record | translations | component | view | action | shortcut | menu
window        = "window" "{" title size min-size "}"
title         = "title" ":" string
size          = "size" ":" integer "," integer
min-size      = "min_size" ":" integer "," integer
theme         = "theme" (("light" | "dark") ";" | "{" theme-token* "}")
theme-token   = identifier ":" (number | string | ("light" | "dark")) ";"
enum          = "enum" identifier "{" identifier ("," identifier)* [","] "}"
const         = "const" identifier [ ":" (scalar-type | enum-name) ] "=" literal ";"
state         = "state" identifier [ ":" (type | enum-name) ] "=" literal ";"
binding       = "bind" identifier [ ":" (type | enum-name) ] "=" literal ";"
record        = "record" identifier "{" field+ "}"
translations  = "translations" "(" "locale:" identifier "," "fallback:" string ")"
                "{" ("locale" string "{" (identifier ":" string ";")* "}")* "}"
field         = identifier ":" (scalar-type | enum-name) ";"
type          = scalar-type ["?"] | "List" "<" identifier ">"
enum-name     = identifier
scalar-type   = "Int" | "Float" | "Bool" | "String"
enum-case     = identifier "." identifier
float         = digit+ "." digit+
integer       = digit+
digit         = "0" … "9"
view          = "view" "{" widget "}"
component     = "component" identifier "(" [parameter ("," parameter)*] ")"
                "{" widget* "}"
parameter     = identifier ":" type
widget        = primary-widget {modifier}
primary-widget = stack | wrap | grid | grid-span | card | overlay | padding | indent | tree | max-width | align | scroll-view | spacer | text | markdown | selectable-text | title-widget | caption
                | button | text-field | text-area | checkbox | slider | tabs | svg | conditional | component-call | for-each
modifier      = ".padding" "(" (integer | padding-axes) ")"
                | ".padding" "(" "horizontal:" integer "," "vertical:" integer ")"
                | ".card" "(" ")"
                | ".max_width" "(" integer ")"
                | ".min_width" "(" integer ")"
                | ".grow" "(" integer ")"
                | ".align" "(" ("start" | "center" | "end" | "stretch" | "baseline") ")"
                | ".font_size" "(" integer ")"  // Text only
                | ".weight" "(" ("regular" | "medium" | "semibold" | "bold") ")" // Text only
                | ".contrast" "(" ("high" | "medium" | "low") ")" // Text only
                | ".secondary" "(" ")"  // Text only
                | ".accent" "(" ")"     // Text only
                | ".frame" "(" ("width:" integer | "height:" integer | "width:" integer "," "height:" integer) ")"
                | ".opacity" "(" identifier ")" // Float binding; wraps the current widget
                | ".dialog" "(" expression "," "action" ":" identifier ")" "{" widget* "}"
                | ".tooltip" "(" string ")"  // Button only; delayed hover hint
                | ".animate" "(" "duration_ms:" integer "," "easing:" ("linear" | "ease_in" | "ease_out" | "ease_in_out") ")" // SplitPane and opacity wrappers
padding-axes  = ["horizontal:" integer] ["," "vertical:" integer]
                | ["vertical:" integer] ["," "horizontal:" integer]
padding-block = "Padding" "(" (integer | padding-axes) ")" "{" widget "}"
stack         = ("VStack" | "HStack") "(" "spacing" ":" integer
                ["," "align_items" ":" ("start" | "center" | "end" | "stretch" | "baseline")] ")"
                "{" widget* "}"
wrap          = "Wrap" "(" "item_spacing" ":" integer ", " "line_spacing" ":" integer ")" "{" widget* "}"
z-stack       = "ZStack" "{" widget+ "}"
positioned    = "Positioned" "(" edge-offset ("," edge-offset)* ")" "{" widget "}"
edge-offset   = ("top" | "right" | "bottom" | "left") ":" integer
split-pane    = "SplitPane" "(" ("Horizontal" | "Vertical") "," identifier
                "," "action" ":" identifier ")" "{" widget widget "}"
                [".animate" "(" animation-options ")"]
animation-options = "duration_ms:" integer "," "easing:" ("linear" | "ease_in" | "ease_out" | "ease_in_out")
grid          = "Grid" "(" "columns" ":" integer "," "spacing" ":" integer ")"
grid-span     = "GridSpan" "(" ["column" ":" integer ","] ["row" ":" integer ","] "columns" ":" integer "," "rows" ":" integer ")" "{" widget "}"
                "{" widget* "}"
card          = "Card" "{" widget* "}"
overlay       = "Overlay" ["(" "action:" identifier ")"] "{" widget widget "}"  // base then foreground
padding       = "Padding" "(" integer ")" "{" widget* "}"
indent        = "Indent" "(" expression ")" "{" widget "}"
tree          = "Tree" "(" identifier "," tree-option {"," tree-option} ")"
tree-option   = ("key" | "depth" | "label" | "has_children" | "expanded" | "selected"
                | "select_action" | "toggle_action") ":" identifier
              | ("height" | "row_height" | "overscan") ":" integer
table         = "Table" "(" identifier "," table-option {"," table-option} ")"
                "{" table-column+ "}"
table-option  = "key" ":" identifier | ("height" | "row_height" | "overscan") ":" integer
              | "sort_action" ":" identifier
table-column  = "Column" "(" identifier "," string ")"
drag-source   = "DragSource" "(" expression "," "action" ":" identifier ")" "{" widget "}"
drop-target   = "DropTarget" "(" "action" ":" identifier ")" "{" widget "}"
max-width     = "MaxWidth" "(" integer ")" "{" widget "}"
align         = "Align" "(" ("start" | "center" | "end" | "stretch") ")" "{" widget "}"
scroll-view   = "ScrollView" "(" integer
                ["," "follow_bottom" ":" identifier]
                ["," "scroll_to" ":" identifier] ")" "{" widget* "}"
horizontal-scroll-view = "HorizontalScrollView" "(" integer ")" "{" widget* "}"
context-menu = widget ".context_menu()" "{" ("Item" "(" string "," "action:" identifier ")")+ "}"
spacer        = "Spacer"
text          = "Text" "(" (template ["," "size" ":" integer] | expression) ")"
selectable-text = "SelectableText" "(" (template | expression) ")"
markdown      = "Markdown" "(" template ")"
title-widget  = "Title" "(" template ")"
caption       = "Caption" "(" template ")"
progress-bar  = "ProgressBar" "(" (integer | identifier) ")"
button        = "Button" "(" template ")" "{" assignment* "}"
              | "Button" "(" template "," "action" ":" identifier
                ("," button-option)* ")"
button-option = "tone" ":" ("primary" | "secondary" | "destructive")
              | "size" ":" ("small" | "regular" | "large")
              | "disabled" ":" expression
text-field    = "TextField" "(" identifier "," string
                ["," "action" ":" identifier]
                ["," "submit_action" ":" identifier] ["," "invalid" ":" expression] ")"
text-area     = "TextArea" "(" identifier "," string "," integer
                ["," "action" ":" identifier] ["," "submit_action" ":" identifier] ")"
checkbox      = "Checkbox" "(" string "," identifier "," "action" ":" identifier ")"
rating        = "Rating" "(" ["bind" ":"] identifier "," "max" ":" integer
                ["," "action" ":" identifier] ")"
slider        = "Slider" "(" identifier "," "min" ":" number "," "max" ":" number "," "action" ":" identifier ")"
drag-value    = "DragValue" "(" identifier "," "min" ":" number "," "max" ":" number "," "action" ":" identifier ")"
select        = "Select" "(" identifier "," "action" ":" identifier ")" "{" option+ "}"
option        = "Option" "(" string "," string ")"
tabs          = "Tabs" "(" identifier "," "action" ":" identifier ")" "{" tab+ "}"
tab           = "Tab" "(" string "," string ")" "{" widget* "}"
navigation-item = "NavigationItem" "(" string "," "width" ":" expression
                "," "selected" ":" expression ["," "compact" ":" expression]
                "," "group" ":" string "," "key" ":" string
                "," "action" ":" identifier ")" "{" widget "}"
number        = ["-"] (integer | float)
svg           = "Svg" "(" string "," integer "," integer ")"
component-call = identifier "(" [argument ("," argument)*] ")" ["{" widget* "}"]
argument      = identifier ":" expression
conditional   = "If" "(" expression ")" "{" widget* "}" ["else" "{" widget* "}"]
for-each      = "ForEach" "(" identifier "," identifier "," "key" ":" identifier
                ["," "where" ":" expression]
                ["," "sort_by" ":" identifier ["," "sort_order" ":" ("ascending" | "descending")]]
                ["," "height" ":" integer "," "row_height" ":" integer
                 "," "overscan" ":" integer] ")"
                "{" widget* "}"
action        = "action" identifier ";"
              | "action" identifier "{" assignment* "}"  // presentation-local action
shortcut      = "shortcut" [modifier { ["+"] modifier }] string "action" identifier ";"
menu          = "menu" string "{" ("item" string "action" identifier ";")+ "}"
modifier      = "Primary" | "Shift" | "Alt" | "Control" | "Super"
assignment    = identifier ("=" expression | "+=" expression) ";"
expression    = logical-or ["?" expression ":" expression]
logical-or    = logical-and {"||" logical-and}
logical-and   = comparison {"&&" comparison}
comparison    = sum [("==" | "!=" | "<" | "<=" | ">" | ">=") sum]
sum           = product {("+" | "-") product}
product       = unary {("*" | "/" | "%") unary}
unary         = ("-" | "!") unary | atom | "(" expression ")"
template      = string with `{identifier.path[:format]}` or `{t.key_name}` substitutions
modifier-state = "ShiftPressed" | "ControlPressed" | "AltPressed" | "SuperPressed" // action expressions only
atom          = literal | identifier.path | function-call | modifier-state
literal       = integer | boolean | string | enum-case | record-literal | list-literal
record-literal = "{" (identifier ":" literal) ("," identifier ":" literal)* "}"
list-literal  = "[" [literal ("," literal)*] "]"
```

`{t.key}` resolves through a keyed catalog declared with
`translations(locale: locale_binding, fallback: "en") { ... }`. The selected
locale comes from the named String state or binding and is therefore shared
across Rust and foreign hosts through the existing String binding contract.
Translation placeholders can interpolate scalar state values or other keys;
missing entries fall back to the declared locale, and used keys must exist in
that fallback. Translation expansion has a fixed depth limit. Plural rules,
locale negotiation, RTL layout direction, and OS locale discovery are not
implemented yet.

```ame
bind locale: String = "en";
bind user_name: String = "Ame";
translations(locale: locale, fallback: "en") {
  locale "en" { greeting: "Hello, {user_name}"; save: "Save"; }
  locale "ja" { greeting: "こんにちは、{user_name}さん"; save: "保存"; }
}
```

Use the key in any text template, including a button, placeholder, Select
option, table heading, or context-menu item: `Button("{t.save}", action: save)`.
See `examples/localized_settings.ame` for a complete source file.

Enums provide closed, compiler-checked choices for presentation state. Declare
one before using it in a `state` or `bind`:

```ame
enum Tool { Selection, Hand, Zoom }
state selected_tool: Tool = Tool.Selection;

action choose_hand { selected_tool = Tool.Hand; }

view {
  VStack {
    Button("Selection") { selected_tool = Tool.Selection; }
    Button("Hand") { selected_tool = Tool.Hand; }
    If(selected_tool == Tool.Hand) { Text("Pan canvas") }
  }
}
```

Enum case names are checked at compile time, and comparisons between different
enum types are rejected. The runtime and host protocol represent a case by its
string name, so existing Rust and foreign-language hosts need no new wire type;
`set_binding` rejects strings that are not declared cases. Enums also work as
record fields and pure-function/component parameter or return types. In list
records, enum fields are checked against their declared cases both when the
source is compiled and when a host updates the binding. Optional enums and
`match` syntax are not supported yet. See `examples/ame_enum_records.ame` for
an enum-backed row collection.

Local action blocks can read the normalized modifier state from the key event
stream. The values describe the keys held when the action runs and are scoped
to action expressions:

```ame
state constrained: Bool = false;
action remember_constraint { constrained = ShiftPressed; }

view {
  VStack {
    Button("Apply (hold Shift)") { constrained = ShiftPressed; }
    Caption("Constrained: {constrained}")
  }
}
```

`ControlPressed`, `AltPressed`, and `SuperPressed` work the same way and can be
combined with ordinary boolean operators. Modifier state resets when the
window loses focus or suspends. A matched host shortcut queues the ordinary
action event without changing the host protocol. Custom `App` implementations
can opt into key bindings through `App::on_shortcut`.

## Semantics and boundaries

- `Int`, `Bool`, and `String` are distinct types. A state may declare its type
  explicitly or infer it from its initial literal. `+` accepts two integers or
  two strings; mixed types are a compile error. Assignments must match the
  declared state type.
- Actions run sequentially against app state. A failed action leaves state
  unchanged. Rebuilding `view` evaluates templates from the new state.
- Action names are stable semantic identifiers. The current tree node ID is
  only a routing ID for that particular tree snapshot.
- `action name;` declares a host event. `invoke_action` queues it and
  `take_pending_action` returns it to an embedding host. The host updates values
  declared with `bind` through the typed `set_binding` API. This is the normal
  path for application behavior. One host action can be reused by many controls;
  each emitted event carries its typed value and stable `target` path. For a
  control inside a keyed `ForEach`, that path includes the row key, so the host
  can identify the affected item without inventing one action name per row.
  `Button("Apply") { state_value = state_value + 1; }` is an inline local action
  for `.ame` state. Inline blocks currently update `.ame` state only; they do not
  call host functions or capture row values as host-action arguments.
- `TextField(binding, placeholder, action: changed, invalid: has_error)` requires a `String` app
  binding or a scalar String field inside `ForEach`; `Checkbox(label, binding,
  action: changed)` accepts a Bool app binding or row field. Add `mixed: some_selected`
  before `action:` to display the accessible mixed state for aggregate selection;
  activating it emits `true` so the host can select all rows. Named actions are
  shared across fields and checkboxes. User edits emit typed
  values (`Text` or `Checked`) through `AmeEvent::ActionInvoked`; Rust hosts can
  read them via `take_pending_event`, and C hosts can poll
  `ame_runtime_next_event_json`. Foreign frontends inject edits with
  `ame_runtime_emit_text_change` (or the generic `ame_runtime_emit_string_action`),
  `ame_runtime_emit_checkbox_change`, and
  `ame_runtime_emit_number_change`. The
  host decides validation, persistence, and
  application behavior, then writes accepted values back with `set_binding`.
  The optional `invalid:` expression must be `Bool`; when true, the field uses
  the theme's error border. Place a conditional `Caption` beside it for the
  validation message. The validation rule and message remain app-owned.
  `examples/admin_bulk_selection.ame` shows an aggregate checkbox driven by a
  selected-count expression.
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
- `TextField(..., submit_action: search)` attaches a separate submit event to
  Enter/Return. It fires only after IME composition has ended; text changes
  continue to use the normal change action/direct binding. TextArea keeps Enter
  for newlines and submits with the platform primary modifier plus Enter. The
  submit action can be a local `.ame` action or a host action declaration.
- `SelectableText(template_or_expression)` displays a single-line label that
  can receive Tab or pointer focus, select text by dragging, and copy the
  selection with the platform copy shortcut. It is read-only: paste, cut, and
  text edits do not change the displayed value. It does not activate IME.
- `Markdown(template)` renders inline `**strong**`, `*emphasis*`, `` `code` ``,
  and `[label](target)` spans in one wrapping text node. Link targets and styles
  are carried in the shared tree; the renderer styles links but does not launch
  them automatically. Markdown is inline only; block syntax and nested markup
  are not interpreted.
- `TextArea(binding, placeholder, height, action: changed)` follows the same
  controlled String binding and typed host event contract as `TextField`, while
  requesting a fixed logical-pixel editor height. `ScrollView(height)` and
  `Spacer` lower to shared-tree layout primitives; `Grow(weight) { ... }`
  divides the remaining main-axis space among sibling panes by weight (for
  example, weights 22:56:22 keep sidebars balanced around a wider canvas).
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
  match. Picking an option always emits its ID as a string, and the host
  writes the accepted value back to the binding. The menu also opens with Enter or
  Space, changes selection with the arrow keys, closes with Escape, and closes on
  an outside click. It flips above the control when the window has less room below,
  and long option lists scroll within the available menu area.
  `SplitPane(Horizontal, inspector_ratio, action: inspector_resized) { ... }.animate(duration_ms: 250, easing: ease_out)`
  takes exactly two children and a Float binding in the range 0.05–0.95. Drag
  the divider to emit the new numeric ratio; the host accepts it by updating
  the binding. `Vertical` divides top and bottom instead.
  `.opacity(panel_alpha).animate(duration_ms: 180, easing: ease_out)` applies
  the Float binding as composited alpha to the wrapped subtree. Updating the
  binding retargets from the currently sampled value, keeping repeated changes
  during a transition continuous.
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
  Optional `height`,
  `row_height`, and `overscan` settings configure the viewport (defaults 360,
  28, and 3); only visible rows plus overscan become view nodes. The runtime
  scans the flat source to validate keys and find rows visible after collapse,
  with a one-million-row safety limit. The host owns source rows and writes
  updated expansion/selection state back. `examples/layer_tree.ame`
  shows the pattern.
  `Table(layers, key: id, height: 480, row_height: 34, overscan: 4, sort_action: sort_layers, selected: selected, select_action: select_layer) { Column(name, "Name") ... }`
  shows scalar record fields in equal-width columns with a persistent header
  and a stable-keyed virtual row window. Add both `selected: field` and `select_action: action` to make whole rows selectable; the Bool field controls the selected appearance, while the host applies replace/toggle/range intents by stable key. It accepts one to sixteen distinct
  scalar columns and up to one million source rows. With `sort_action`, clicking
  a heading emits its record field name as a string; the host sorts and writes
  the collection back. The host owns and updates the collection. This first
  version does not yet provide column resizing or native table accessibility semantics;
  `examples/table.ame` shows the layout.
  `DragSource(layer.id, action: drag_started) { ... }` and
  `DropTarget(action: layer_dropped) { ... }` provide same-window pointer and
  keyboard drag-and-drop. Pointer dragging fires the source action after a
  5-logical-pixel threshold; keyboard pickup fires it immediately. A String or
  Int payload is normalized to a string. Releasing over the
  topmost target invokes its action with `{payload, position}`; `position` is
  `before`, `inside`, or `after`, selected from the target's top, middle, or
  bottom quarter. The action's target path identifies the destination row.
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
  `Image(data_uri, width, height)` displays a bounded
  PNG, JPEG, or WebP base64 data URI using cover fitting. `AssetImage(id,
  revision, width, height)` references host-owned image bytes through the shared
  revisioned asset contract. These are reusable UI capabilities and do
  not embed application-specific list or task behavior.
- The native host can compile and run a source file directly with
  `json_host --ame path/to/app.ame`. Hosts send
  `{"type":"set_binding","name":"query","value":"..."}` to update a
  declared binding. Values are JSON strings, booleans, safe integers, finite
  floats, `null`, arrays, or records; `null` is accepted only where the
  `.ame` declaration expects an optional value, and the declaration remains
  authoritative for the expected type and record shape. Since JavaScript has
  one number type, a safe integer JSON token is accepted and converted for a
  declared `Float` binding. A successful update returns `binding_updated` and
  rebuilds the shared tree. Invalid names or types return an `error` record
  without changing the current UI. `set_theme` and revisioned asset responses
  work in this mode as well.
- `component Name(title: String) { ... }` defines a reusable presentation
  subtree. Call it with named, typed values such as
  `Name(title: "Preferences")`; arguments may refer to app state and update on
  the next tree build. Parameters are local to the component and cannot shadow
  app state. Interactive controls continue to bind to app-level `bind` values,
  so reuse does not create a second, hidden state or event system. Recursive
  component expansion, missing/duplicate arguments, unknown components, and
  type mismatches are compile errors. Component and pure function names share
  one namespace and cannot collide. A component can include one default `slot`
  and receive caller-owned content with `Name(title: "Preferences") { ... }`.
  Slot content is lowered in the caller's binding scope and receives stable
  structural node identities. Supplying content to a component without a slot,
  or omitting content for a component that declares one, is a compile error.
- `const` declares an immutable scalar or enum token, for example
  `const PANEL_GAP: Int = 12;` or `const PANEL_TITLE: String = "Inspector";`.
  Constants can be referenced from expressions and integer/number layout
  arguments, so shared spacing and sizing values do not need to be repeated.
  They are immutable values: action blocks cannot assign to them, and hosts
  cannot update them with `set_binding`. Color/style values are not yet a
  first-class style system; use component wrappers for reusable combinations
  of existing visual modifiers and semantic widget tones.
- `record Entry { id: Int; title: String; enabled: Bool; }` declares the scalar
  shape of host-owned rows. `bind entries: List<Entry> = [];` accepts a typed
  JSON array from the host. `ForEach(entries, entry, key: id) { ... }` expands
  each row into the shared tree; `{entry.title}` and `If(entry.enabled)` are
  checked against the record declaration. Integer or String keys must be unique
  within the collection. Duplicate keys fail tree construction, and row state
  and action targets follow a record when the host reorders rows. A row control's
  emitted action carries that stable keyed target path; the host resolves the
  row key and applies its own delete/duplicate/update policy. Inline action
  blocks still only mutate `.ame` state and do not call host functions with
  captured arguments. Record fields can use scalar/nullable scalar types, a
  previously declared enum, or a previously declared record. Nested paths such
  as `current_layer.transform.x` are type-checked in expressions and can be
  used as direct control bindings; hosts update them with `set_binding` using
  that same dotted path, and Ame writes the value into the root record. Optional
  enums and optional records are not supported. Add `where: entry.enabled &&
  entry.title != ""` to keep matching rows in the view; the predicate is
  checked against that row's declared fields and does not mutate host data.
  `sort_by: title, sort_order: descending` orders the resulting rows by a scalar
  field while their stable keys preserve item identity. Collection changes
  remain in the host language. For long fixed-height filtered or sorted lists,
  add `height: 520, row_height: 36, overscan: 4` to `ForEach`; this keeps the
  full result count and lowers only the visible rows plus overscan. The filter
  and sort still inspect the full collection. `VirtualList` remains the simpler
  fixed-row form when no filtering or sorting is needed. Variable-height
  virtualization is not supported yet.
- `If(flag) { ... } else { ... }` accepts a Bool expression. Comparisons can
  compare two `Int`, `Float`, or `String` values; `Bool` supports `==` and `!=`.
  Arithmetic expressions can be grouped and compared, for example
  `If((count + 1) * 2 >= 4) { ... }`, and react to updated state.
  The condition lowers to Ame's shared conditional node. The active branch gets its own structural
  identity, so branch-local UI state does not leak across a condition change.
  Conditions and branches are evaluated from the same typed view model on every
  host update; the construct has no OS-specific behavior.
  Logical operators require Bool operands and short-circuit. Precedence follows
  conventional rules: unary operators, arithmetic, comparison, `&&`, then `||`.
  Value expressions also support `condition ? when_true : when_false`; the
  condition must be Bool and both branches must have the same type. For example,
  `Text(is_active ? "Active" : "Paused")` changes only the displayed value
  without duplicating the surrounding widget. The conditional operator is
  right-associative; use parentheses for nested conditions when that reads
  more clearly. A `null` branch is inferred from the other scalar branch and
  lifts that value into its matching Optional type, so
  `Text(is_active ? null : frame)` is an `Int?` expression.
  `Length(text)` counts Unicode grapheme clusters and `Length(rows)` counts
  list entries. `Count(rows)` is the list-only count operation.
  `Text(Count(rows))` displays a computed
  scalar expression directly. For example,
  `If(Count(entries) == 0) { Text("No items yet") }` handles an empty state
  without a separate host-computed Bool. Filtering and sorting remain host-side
  collection operations.
  Templates support numeric display formats on state placeholders: `{fps:.1f}`
  prints a Float to one decimal place, `{frame:02}` zero-pads an Int to at least
  two digits, and `{count:,}` groups an Int with commas. Precision is limited
  to 0–6 decimal places and integer padding to widths 2–9. These formats are
  locale-independent; use host-formatted strings for locale-aware number and
  date output.
- `Overlay { base foreground }` keeps a base view visible under a centered foreground and routes interaction only to the foreground while present. `Overlay(action: close_dialog) { ... }` invokes the named action on backdrop click or Escape; app state still decides whether the layer closes.
  For the common case of opening a modal from the current screen, chain
  `.dialog(is_open, action: close_dialog) { ... }` onto the base widget. The
  dialog content is only built while open; Escape and backdrop clicks invoke
  the declared no-value action, while the host or local action changes the Bool
  that controls visibility.
- `Card { ... }`, `Padding(16) { ... }`, and `MaxWidth(720) { ... }` are generic
  layout wrappers. `MaxWidth` fills the available cross-axis width up to its
  limit, then shrinks with its parent. In a centered dialog, this keeps columns
  and scroll regions visible while preventing desktop content from growing
  without limit. Padding and constraints use logical pixels so the same source
  follows window scale and DPI across desktop systems. Both `Padding(...) { ... }`
  and `.padding(...)` accept a uniform number or `horizontal`/`vertical` axes; an
  omitted axis is zero. Each wrapper encloses the view written before it, so later
  chained modifiers sit farther outside: `Text("x").padding(8).card()` is equivalent
  to `Card { Padding(8) { Text("x") } }`. The Card's own theme inset is additional.
  `theme light;` or `theme dark;` selects Ame's
  semantic built-in palette. An app can override common tokens in a `theme { ... }`
  block, for example:
  ```ame
  theme {
    mode: dark;
    panel_radius: 8;
    body_font_size: 15;
    accent: "#E98245";
  }
  ```
  Supported tokens include panel/control/input radii, panel padding, body/title/caption
  font sizes, semantic surface/text/border colors, and accent. The font scale applies to
  Text, Title, Caption, buttons, text inputs, Select and checkbox labels, menus, and drag previews.
  Body and caption sizes accept 8–32px; title size accepts 8–72px;
  radii and padding are range-checked. Embedders can still provide a complete custom palette
  from the host language. The UI source is not forked by OS.
  Layout wrappers can also be chained as postfix modifiers:
  `Text("Hello").font_size(20).padding(8).align(center)`. Padding can also be
  set independently with `.padding(horizontal: 16, vertical: 8)`, and `.frame(width: 320)`,
  `.frame(height: 180)`, or both dimensions constrain only the requested logical-pixel sizes.
  `.secondary()` and `.accent()` use theme semantic colors while keeping body-sized typography.
  `.contrast(high|medium|low)` selects the primary, secondary, or placeholder theme text color.
  `.weight(regular|medium|semibold|bold)` selects an explicit text weight; its
  measured width and rendered glyphs use the same font weight.
  Text color and size modifiers can be chained. Modifiers apply from
  left to right; `.font_size(...)` and `.weight(...)` apply to `Text`, while layout
  modifiers wrap any widget. `.max_width(...)`, `.min_width(...)`, `.grow(...)`,
  and `.align(...)` use the same shared layout behavior as their block forms;
  `.card()` applies the built-in surface treatment around a widget.
- `Align(start) { ... }` positions a subtree at the start of its parent's
  cross-axis. Use `start`/`top`/`leading`, `center`, `end`/`bottom`/`trailing`,
  or `stretch`; direction-sensitive aliases keep the same source readable in
  horizontal and vertical stacks. This lowers to the shared tree's existing
  alignment node.
- `Grid(columns: 3, spacing: 12) { ... }` uses Taffy's grid layout with equal
  fractional columns, row auto-sizing, and row-major placement. Column count is
  limited to 1–16 and spacing to 0–256 logical pixels. It is available from
  `.ame`, Rust `View::grid`, the `view!` macro, and the Python tree builder.
- `GridSpan(columns: 2, rows: 1) { ... }` spans tracks and keeps automatic
  row-major placement. Add `column: 2, row: 3` before the span fields to place
  the item at explicit 1-based grid lines. Column positions/spans are limited
  to 1–16 and row positions/spans to 1–256. Rust exposes `View::grid_span`
  and `View::grid_item`; `view!` accepts both automatic and explicit placement.
  Python exposes `grid_span(..., column=2, row=3)`.
- `Button("Save", action: save, tone: primary, size: regular)` selects a
  semantic button role and density from the Ame theme. `secondary` suits
  navigation and low-emphasis actions; `destructive` uses the palette's
  destructive colors. `small`, `regular`, and `large` affect text size, padding,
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
- `NavigationItem("Home", width: sidebar_width, selected: page == "home", compact: narrow, group: "sidebar", key: "home", action: go_home) { AssetImage("app.nav.home", 1, 20, 20) }` builds a reusable, accessible navigation control. The application supplies its own icon view, so SVGs and registered assets stay app-owned. The standard row composes icon and label with a shared selection background and accent rail; compact mode keeps the icon hit target and exposes the label to assistive technology. Selection keeps the label in the regular text color. `width` accepts an integer or float expression; `selected` and optional `compact` must be Bool. Keys must be unique within a selection group.
- `Text("Section label", size: 12)` overrides body text size in logical pixels
  while retaining the body text role and current theme colors. The allowed range
  is 1–512; `Title` and `Caption` keep their semantic theme sizes unless the
  source uses `Text` for an explicit hierarchy level.
- `ViewTree` v21 adds the versioned grid container to the shared runtime tree.
  The schema remains an intermediate runtime contract. It does not define the
  `.ame` grammar, type system, or error messages.
- Window dimensions are logical pixels. Initial `size` must be at least
  `min_size`; both must be positive and within the desktop runtime's limits.
- The compiler reports source path, line, and column. It rejects unknown names,
  duplicate state/action names, invalid widget nesting, and unsupported syntax.
- General-purpose computation stays in the host language when embedding is
  used. The `.ame` subset owns presentation, interactive state, and UI actions;
  C++ and Rust hosts can supply application services through the public runtime
  boundary.

## Compiler pipeline

`.ame` source -> lexer/parser -> typed Ame program -> stateful runtime -> shared
`ViewTree` -> Ame's existing Taffy/Vello desktop backend. Rust receives a safe
native API. C++ receives the same operations through an early C ABI and header;
the ABI is not yet a compatibility guarantee.
Neither host needs to hand-author node IDs, structural paths, or JSON.
Sources over 16 KiB are parsed on a bounded 8 MiB worker stack so large editor
workspaces also compile when an embedding host calls Ame from a small worker
thread. Smaller snippets stay on the calling thread.

## Try the current implementation

```sh
cargo run --bin amec -- new MyApp --android
cargo run --bin amec -- check examples/host_bound_counter.ame
cargo run --bin amec -- tree examples/host_bound_counter.ame
cargo run --bin amec -- check examples/ame_capabilities.ame
cargo run --bin amec -- check examples/ame_keyed_catalog.ame
cargo run --example rust_ame_hybrid
```

`amec new NAME --android` creates an Android Studio NativeActivity project.
Use `--output DIR` to choose another destination. The Rust crate uses the Ame
UI source checkout from which `amec` was built, so change its path dependency
before moving the generated project to a different machine. Android SDK/NDK,
Rust Android targets, and `cargo-ndk` are required; Gradle itself is downloaded
by the checked-in Wrapper. Play signing and AAB publishing are not generated
yet. See [`android.md`](android.md).

For a native visual preview of a source file, run
`cargo run --bin amec -- preview path/to/app.ame`. Add `--watch` to recompile
on save and update the open window without restarting it. A failed compile is
shown in the terminal while the last valid preview remains on screen. The
watcher listens for native filesystem notifications on the source directory
and coalesces rapid save events before recompiling. It does not poll the file;
filesystems that do not deliver notifications may need a future polling
fallback. A failed compile leaves the last successful UI running and reports
the diagnostic in the terminal. Add `--metrics` to show an in-window HUD and
print frame timing and accounted cache usage every 30 presented frames; it
combines with `--watch`. The HUD and `FrameMetrics` break down tree build,
widget recording, Canvas host callback, and Vello render/submit/present CPU wall
time. They also report Canvas texture draw calls and referenced source bytes
(an estimate, not atlas-copy traffic), plus text, decoded image/SVG, and
app-asset cache bytes, cache entries, retained scenes, and text buffer count.
GPU execution time is not currently measured with timestamp queries. Cache bytes exclude allocator overhead, GPU
driver allocations, and text buffer contents, so they are cache diagnostics
rather than total process memory. The
HUD requests one follow-up paint at startup to replace its waiting label, then
updates only when the app is otherwise redrawn.
Add `--inspect` to outline the computed bounds of visible view nodes. Hover a
node or a row in the View Tree panel to highlight it and read its kind, display
label, logical x/y position, width, height, declared layout constraints where
available, effective scroll clip rectangle, structural identity path, and any
accessibility role/name/description attached to the node. Click a View Tree row
to pin the selection; use Up/Down to move the selection and Escape to unpin it.
The selected node is lightly tinted; a teal outline marks its effective clip
when scrolling clips part of it. Scroll the panel to browse longer trees.
Inspector mode disables retained scene
reuse so the debug outlines reflect the current layout; it can be combined
with `--watch` and `--metrics`.
`amec run path/to/app.ame` remains the non-watching launch command.

Format a source file in place with `cargo run --bin amec -- fmt path/to/app.ame`.
Use `--check` to report formatting drift without changing the file. The current
formatter normalizes indentation and surrounding whitespace while preserving
the source's declarations and string contents.

Compile errors include the source line and a caret. When semantic errors occur
in separate UI branches or action assignments, the compiler reports up to 32
independent problems in one pass so they can be fixed together.

An early Language Server Protocol server is available as
`cargo run --bin amec-lsp`. Point an editor's `.ame` language-server command at
that executable. It publishes diagnostics while a document is open and offers
keyword/widget completion, basic hover help, and jumps to top-level state,
binding, action, component, and record declarations. It currently syncs whole
document contents and does not yet provide semantic completion or rename.

The first two commands are headless. The hybrid example opens the native
desktop window when you choose to run it. Rust hosts can call
`ame_ui::lang::compile`, inspect `states()`, dispatch
actions with `invoke_action`, and obtain `view_tree()` without touching JSON.
For incremental adoption, `AmeRuntime::embedded_view()` returns a tree that can
be mixed directly into an ordinary Rust `View`; the Rust app keeps its existing
window, toolbar, model, and services while one screen or panel moves to `.ame`.
The host routes `AmeEvent::ActionInvoked` by action name to its own application
logic, then updates a binding with `set_binding`. `take_pending_event` exposes
typed named events and their stable target `NodePath`; C hosts can set scalar or
record-list bindings through `ame_runtime_set_binding_json`. In this mode the Rust host's window
settings take precedence over the embedded source's top-level window
declaration.
C++ hosts include `include/ame_ui.h`; strings returned by the C ABI are owned
and released with `ame_string_free`, and runtime handles with
`ame_runtime_free`. The C ABI is an early integration contract, not yet a
compatibility guarantee. C++ can inspect and update typed Int/Bool/String and
`List<Record>` JSON bindings, dispatch and poll named actions, inspect the selected light/dark theme
and window settings through
the direct API; the view tree remains available as versioned JSON for hosts
that render it with another backend. Java, JavaScript, Go, and Python can bind
through the C ABI or the existing versioned host protocol. The Go, Java, and
JavaScript adapters include program-mode startup and typed binding updates;
Python exposes the same update record through `JsonHost.send_binding`.

- `ViewTree` v22 adds a fixed-row-height `VirtualList`; the renderer computes a stable-keyed visible window with configurable overscan.
- `.ame` `VirtualList` lowering now emits only the requested visible rows and overscan. ViewTree v30 carries `total_count`, `start_index`, and an instance-specific source identifier, so separate lists over the same binding keep independent scroll windows while preserving the full content height.
- ViewTree v50 adds a composited opacity wrapper with optional easing, available through Rust and `.ame`. v49 adds ZStack layering and edge-positioned overlays; v48 adds optional SplitPane ratio animation timing/easing. ViewTree v47 adds optional delayed button tooltips. ViewTree v46 adds the checkbox mixed state for aggregate selection. ViewTree v45 carries vertical `ScrollView` follow-bottom state and one-shot offset requests. Component `slot` content is expanded before ViewTree serialization, preserving caller bindings and structural identity without adding a wire node.

### Optional scalar values

`Int?`, `Float?`, `Bool?`, and `String?` share one generic optional value
representation. `null` represents no value, and `??` provides a fallback of
the wrapped type (`subtitle ?? "Untitled"`, `score ?? 0`). A plain scalar can
initialize or update an optional scalar; JSON hosts pass either the matching
JSON value or `null`. Optional values render as their wrapped value, while
`null` displays as empty text. Optional scalar types are also allowed in record
fields, component parameters, and function parameters or return types. Record
fields must still be present in each record value; use `null` for an absent
value. Passing a plain scalar to an optional parameter wraps it automatically.
Optional chaining is not supported; use `??` to provide a fallback.
Optional values can be checked with `== null` and `!= null`; those comparisons
are type-aware and only equality operators are allowed for Optional operands.

```ame
bind subtitle: String? = null;
view {
  Text(subtitle ?? "Untitled")
}
```

### File imports

An application can import declaration fragments from relative `.ame` files.
Imports before the root `app` declaration are expanded immediately inside the
app block. An import may also appear inside the root app after its state and
action declarations; this lets imported components refer to those declarations
while they are compiled. Imported files contain `enum`, `component`, `record`,
or `action` declarations and do not declare another app. Names are currently
shared in one app namespace.

```ame
import "components/toolbar.ame";

app Editor {
  window { title: "Editor" size: 960, 640 min_size: 520, 400 }
  view { Toolbar() }
}
```

`amec` resolves imports relative to each importing file. A trailing `//`
comment is allowed after an import. Cycles, missing files,
and imported app declarations are reported as compile errors. Import graphs
are limited to 256 distinct files, 32 nested levels, and 8 MiB of source.
This first
version provides file organization without module namespaces or public/private
visibility.

### Pure functions

Named functions can extract reusable scalar calculations. Declare a function
before the code that calls it; the body is one typed expression and has no
state writes or other side effects.

```ame
fn twice(value: Int): Int { value * 2 }
fn greeting(name: String): String { "Hello, " + name }
fn score_or_zero(value: Int?): Int { value ?? 0 }

app Counter {
  window { title: "Counter" size: 640, 480 min_size: 400, 300 }
  state count: Int = 3;
  view { Text(twice(count)) }
}
```

Functions accept scalar or optional scalar parameters, return scalar or
optional scalar values, and may call previously declared functions. Declare a
function before its first use; forward references receive a specific
diagnostic. Recursive calls are unavailable, and each expanded expression is
limited to 32,768 nodes. UI actions remain the place for state changes.

### Desktop window presentation

`window` accepts optional `titlebar: hidden|visible`, `transparent: true|false`,
and `always_on_top: true|false` settings. They are initial native-window hints;
the operating system may constrain transparency or topmost behavior. Hiding the
titlebar removes native decorations, so the application must provide its own
window controls and a window-drag region. It does not provide macOS full-size
content view or titlebar accessory integration.

### Custom canvas slots

Declare a host-rendered canvas as a normal leaf in the layout tree. Use `Grow(1)` or `Frame` around it to size the viewport. The host implements `App::draw_canvas` and receives the canvas ID, logical bounds, scale factor, active clip rectangle, and a `CanvasContext` while the scene is recorded in tree order. Rust hosts can draw Vello vectors or register and draw same-device `Rgba8Unorm` GPU textures. Vello copies registered textures into its GPU image atlas; zero-copy composition and automatic canvas-only frame scheduling are not implemented yet. See [`examples/gpu_canvas.rs`](../examples/gpu_canvas.rs) for a minimal wgpu texture example.

```ame
HStack(spacing: 8) {
  Canvas("preview").grow(1)
  PropertiesPanel()
}
```

Canvas IDs must be 1–128 characters. They are host-resolved slot names, not GPU handles or serialized callbacks.

### Accessibility semantics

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

The versioned view tree carries the same `role`, `name`, and `description`
fields for language frontends. Equivalent semantic builder syntax is not yet
available in every host SDK. Native screen-reader interaction still needs
validation on Windows, macOS, and Linux.
