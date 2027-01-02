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

Presentation-local actions support `if`/`else` blocks for updating related UI
state together. Conditions must be `Bool`; branch assignments are evaluated
against the updates already made earlier in that action, and the resulting
state changes are committed as one action:

```ame
state is_ready: Bool = false;
state status: String = "Waiting";
state button_label: String = "Start";

action set_ready {
  is_ready = true;
  if is_ready {
    status = "Ready";
    button_label = "Run";
  } else {
    status = "Waiting";
    button_label = "Start";
  }
}
```

Expression trees are limited to 32,768 nodes and 128 nested levels. This also
bounds long flat operator chains before recursive type checking or evaluation.
String concatenation and rendered template output are each limited to 1 MiB;
larger results return a runtime diagnostic instead of growing without a bound.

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
window        = "window" "{" title size min-size option* "}"
title         = "title" ":" string
size          = "size" ":" integer "," integer
min-size      = "min_size" ":" integer "," integer
option        = "titlebar" ":" "hidden" | "titlebar" ":" "visible"
              | "transparent" ":" bool
              | "always_on_top" ":" bool
              | "cursor" ":" string   // name of a host-registered custom cursor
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
parameter     = identifier ":" (type | "List" "<" record-type ">")
widget        = primary-widget {modifier}
primary-widget = stack | wrap | grid | grid-span | card | overlay | padding | indent | tree | max-width | align | scroll-view | spacer | divider | text | markdown | selectable-text | title-widget | caption
                | button | text-field | text-area | checkbox | switch | slider | tabs | icon | svg | conditional | component-call | for-each
modifier      = ".padding" "(" (integer | padding-axes) ")"
                | ".padding" "(" "horizontal:" integer "," "vertical:" integer ")"
                | ".safe_area" "(" [side ("," side)*] ")" // sides: top|right|bottom|left, optional ": true|false"
                | ".card" "(" ")"
                | ".max_width" "(" integer ")"
                | ".min_width" "(" integer ")"
                | ".grow" "(" integer ")"
                | ".align" "(" ("start" | "center" | "end" | "stretch" | "baseline") ")"
                | ".font_size" "(" integer ")"       // Text only
                | ".color" "(" ("#RRGGBB" | "#RRGGBBAA") ")" // Text only; explicit text color override
                | ".line_height" "(" integer ")"    // Text only; explicit line-box height in logical px (1-512)
                | ".cursor" "(" string ")"         // Any widget; marks the subtree as a named custom cursor region
                | ".weight" "(" ("regular" | "medium" | "semibold" | "bold") ")" // Text only
                | ".letter_spacing" "(" integer ")" // Text only; -10..100 logical pixels
                | ".font_family" "(" string ")" // Text only; system or app-registered family
                | ".contrast" "(" ("high" | "medium" | "low") ")" // Text only
                | ".secondary" "(" ")"  // Text only
                | ".accent" "(" ")"     // Text only
                | ".frame" "(" ("width:" integer | "height:" integer | "width:" integer "," "height:" integer) ")"
                | ".opacity" "(" identifier ")" // Float binding; wraps the current widget
                | ".dialog" "(" expression "," "action" ":" identifier ")" "{" widget* "}"
                | ".tooltip" "(" string ")"  // Button only; delayed hover hint
                | ".animate" "(" "duration_ms:" integer "," "easing:" easing-name ")" // SplitPane, opacity, scale, and frame wrappers
                | ".material" "(" identifier ")"      // wraps the current widget in a declared material
                | ".pointer_lighting" "(" ["true" | "false"] ")" // pointer-following highlight
                | ".shimmer" ["(" ["duration_ms:" integer] ")"] // skeleton loading band
                | ".shadow" ["(" ["elevation" | "blur:" number "," "y:" number "," "alpha:" number] ")"] // soft two-layer elevation shadow
                | ".liquid" "(" ")" // animated gooey surface
                | ".pendulum" ["(" ["frequency_hz:" integer] ["," "amplitude_rad:" number] ["," "damping_seconds:" number] ")"] // hanging swing
                | ".press_scale" ["(" number ")"] // spring-scale on press (default 0.96)
                | ".ripple" ["(" ["duration_ms:" integer] ")"] // expanding tap ripple ring
                | ".drag_inertia" ["(" ["stiffness:" number] ["," "damping:" number] ["," "max_offset:" number] ")"] // rubber-band drag + spring-back
                | ".spring_back" ["(" ["stiffness:" number] ["," "damping:" number] ["," "max_offset:" number] ")"] // alias for .drag_inertia
                | ".snap_to_children" ["(" ["true" | "false"] ["," "threshold:" number] ["," "alignment:" "start" | "center" | "end"] ")"] // scroll-snap to child boundaries
                | ".snap_to_others" ["(" ["true" | "false"] ["," "threshold:" number] ")"] // magnetic snap + alignment guides
                | ".marquee" ["(" ["true" | "false"] ")"] // rubber-band multi-select surface
                | ".nudge" ["(" ["step:" number] ["," "fine_step:" number] ["," "shift_multiplier:" number] ")"] // arrow-key nudge
                | ".scroll_driven" "(" "start:" number "," "end:" number "," "property:" "opacity" | "translate_x" | "translate_y" | "scale" "," "from:" number "," "to:" number ")" // scroll-linked property
                | ".caret_motion_duration" "(" integer ")" // caret glide duration in ms
                | ".stagger" "(" "interval_ms:" integer "," "duration_ms:" integer "," "easing:" "linear" | "ease_in" | "ease_out" | "ease_in_out" "," "rise:" number ")" // sequential child entrance
                | ".text_stagger" "(" "interval_ms:" integer "," "duration_ms:" integer "," "slide:" number ")" // per-character text reveal
                | ".border_tracer" ["(" ["speed:" number] ")"] // light chases the edge
                | ".reveal" ["(" ["duration_ms:" integer] ")"] // left-to-right wipe
                | ".haze" "(" ")" // heat-haze displacement
                | ".glow" "(" ")" // pulsing halo
                | ".float" "(" ")" // floating card with breathing shadow
                | ".tilt" "(" ")" // pointer-following card tilt
                | ".orbit" "(" ")" // ferris-wheel rotation
                | ".radiate" "(" ")" // children fly out from the center
                | ".typewriter" "(" ")" // char-by-char text reveal with caret
                | ".motion_blur" "(" ")" // directional ghost trail
                | ".page_curl" "(" ")" // corner page curl
                | ".chain" "(" ")" // children sway phase-offset like a chain
                | ".collide" "(" ")" // bounce on impact with squash
                | ".flock" "(" ")" // flocking dots orbiting a wandering target
                | ".height_reveal" ["(" ["duration_ms:" integer] ")"] // top-to-bottom wipe
                | ".minimize" ["(" ["duration_ms:" integer] ")"] // shrink to dock slot on mount
                | ".rolling_number" ["(" ["value:" integer] ")"] // count up from 0 on mount
                | ".chart_line" ["(" ["duration_ms:" integer] ")"] // polyline draw-on
                | ".progress_morph" ["(" ["duration_ms:" integer] ")"] // bar morphs into a check
                | ".offset" "(" expression "," expression ")" // shifts paint and hit bounds; siblings keep their slots
                | ".on_hover" "(" ["enter:" identifier ","] ["exit:" identifier ","]
                  ["exit_delay_ms:" integer ","] ["group:" identifier] ")" // pointer enter/exit actions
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
multi-split   = "MultiSplit" "(" ("Horizontal" | "Vertical") ","
                "action" ":" identifier "," "ratios" ":" "[" identifier {"," identifier} "]" ")"
                "{" widget widget+ "}"
animation-options = "duration_ms:" integer "," "easing:" easing-name
                ["," "delay_ms:" integer] ["," "keyframes:" "[" keyframe {"," keyframe} "]"]
easing-name     = "linear" | "ease_in" | "ease_out" | "ease_in_out"
                | "ease_in_out_cubic" | "ease_out_cubic" | "ease_out_back"
                | "spring" "(" integer ")"
                | "spring_physics" "(" integer "," integer "," integer ")"
keyframe        = "(" integer "," number ["," keyframe-easing] ")"
keyframe-easing = "linear" | "ease_out" | "ease_out_cubic" | "ease_out_back"
grid          = "Grid" "(" "columns" ":" integer "," "spacing" ":" integer ")"
grid-span     = "GridSpan" "(" ["column" ":" integer ","] ["row" ":" integer ","] "columns" ":" integer "," "rows" ":" integer ")" "{" widget "}"
color-picker  = "ColorPicker" "(" identifier ["," "action" ":" identifier] ")"
date-picker   = "DatePicker" "(" identifier ["," "action" ":" identifier] ")"
accordion     = "Accordion" "(" string ["," "expanded" ":" expression] ")" "{" widget "}"
stepper       = "Stepper" "(" identifier "," "step" ":" number "," "min" ":" number ","
                "max" ":" number ["," "action" ":" identifier] ")"
pagination    = "Pagination" "(" identifier "," identifier ["," "action" ":" identifier] ")"
timeline      = "Timeline" "(" identifier "," "duration" ":" number
                ["," "height" ":" integer] ["," "ruler_height" ":" integer]
                ["," "header_indent" ":" integer]
                ["," "bpm" ":" number] ["," "time_signature" ":" time-signature]
                ["," "beats_domain" ":" time-signature]
                ["," "zoom" ":" number] ["," "offset" ":" identifier]
                ["," "markers" ":" identifier]
                ["," "loop_start" ":" identifier] ["," "loop_end" ":" identifier]
                ["," "selection_start" ":" identifier] ["," "selection_end" ":" identifier]
                ["," "action" ":" identifier] ")"
time-signature = string | "[" integer "," integer "]"   // e.g. "4/4" or [6, 8]
adaptive-grid = "AdaptiveGrid" "(" "min_item_width" ":" integer ","
                "max_columns" ":" integer "," "spacing" ":" expression
                ["," "max_item_width" ":" integer] ")" "{" widget* "}"
                "{" widget* "}"
card          = "Card" "{" widget* "}"
overlay       = "Overlay" ["(" "action:" identifier ")"] "{" widget widget "}"  // base then foreground
modal         = "Modal" "(" "is_open:" identifier "," "on_close:" identifier ")"
                "{" "base:" widget "content:" widget "}" // modal with Escape/backdrop dismissal
padding       = "Padding" "(" integer ")" "{" widget* "}"
indent        = "Indent" "(" expression ")" "{" widget "}"
tree          = "Tree" "(" identifier "," tree-option {"," tree-option} ")"
tree-option   = ("key" | "depth" | "label" | "has_children" | "expanded" | "selected"
                | "select_action" | "toggle_action") ":" identifier
              | ("height" | "row_height" | "overscan") ":" integer
              | "where" ":" expression
              | "sort_by" ":" path          // scalar record field
              | "sort_order" ":" ("ascending" | "descending")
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
form-field    = "FormField" "(" string ["," "error" ":" identifier] ")" "{" widget "}"
horizontal-scroll-view = "HorizontalScrollView" "(" integer ")" "{" widget* "}"
context-menu = widget ".context_menu()" "{" ("Item" "(" string "," "action:" identifier ")")+ "}"
spacer        = "Spacer"
divider       = "Divider" ["(" divider-arg* ")"]
divider-arg   = "thickness" ":" integer
text          = "Text" "(" (template ["," "size" ":" integer] | expression) ")"
selectable-text = "SelectableText" "(" (template | expression) ")"
markdown      = "Markdown" "(" template ")"
title-widget  = "Title" "(" template ")"
caption       = "Caption" "(" template ")"
icon          = "Icon" "(" string "," integer ["," "color:" string] ")" // color is #RRGGBB
progress-bar  = "ProgressBar" "(" (integer | identifier) ")"
button        = "Button" "(" template ")" "{" assignment* "}"
              | "Button" "(" template "," "action" ":" identifier
                ("," button-option)* ")" ["{" widget+ "}"]
button-option = "tone" ":" ("primary" | "secondary" | "destructive" | "ghost" | "overlay")
              | "size" ":" ("small" | "regular" | "large")
              | "disabled" ":" expression
              | "loading" ":" expression
text-field    = "TextField" "(" identifier "," string
                ["," "action" ":" identifier]
                ["," "submit_action" ":" identifier] ["," "invalid" ":" expression] ")"
text-area     = "TextArea" "(" identifier "," string "," integer
                ["," "action" ":" identifier] ["," "submit_action" ":" identifier] ")"
checkbox      = "Checkbox" "(" string "," identifier "," "action" ":" identifier ")"
rating        = "Rating" "(" ["bind" ":"] identifier "," "max" ":" integer
                ["," "action" ":" identifier] ")"
slider        = "Slider" "(" identifier "," "min" ":" number "," "max" ":" number
                ["," "action" ":" identifier]
                ["," "track_color" ":" string] ["," "active_color" ":" string]
                ["," "thumb_color" ":" string]
                ["," "track_thickness" ":" number] ["," "height" ":" number] ")"
drag-value    = "DragValue" "(" identifier "," "min" ":" number "," "max" ":" number "," "action" ":" identifier ")"
select        = ("Select" | "DropdownButton") "(" identifier
                ["," "action" ":" identifier]
                ["," "searchable" ":" ("true" | "false")]
                ")" "{" option+ "}"
option        = "Option" "(" string "," string ")"
command-palette = "CommandPalette" "(" "action" ":" identifier
                  ["," "placeholder" ":" string] ")" "{" command+ "}"
command       = "Command" "(" string "," string ["," "hint" ":" string] ")"
diff          = "Diff" "(" string "," string ["," "mode" ":" ("split" | "unified")] ")"
font-picker   = "FontPicker" "(" identifier ["," "action" ":" identifier] ")"
gradient-picker = "GradientPicker" "(" identifier "," "action" ":" identifier ")"
curve-editor   = "CurveEditor" "(" identifier "," "action" ":" identifier ")"
tabs          = "Tabs" "(" identifier "," "action" ":" identifier ")" "{" tab+ "}"
tab           = "Tab" "(" string "," string ")" "{" widget* "}"
navigation-item = "NavigationItem" "(" string "," "width" ":" integer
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
              | "action" identifier "{" action-statement* "}"  // presentation-local action
action-statement = assignment | "if" expression "{" action-statement* "}"
                   ["else" ("{" action-statement* "}" | action-statement)]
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
that fallback. Translation expansion has a fixed depth limit. Locale negotiation and OS
locale discovery are not implemented yet. See [Right-to-left and BiDi text](#right-to-left-and-bidi-text) for paragraph-level direction behaviour.

Plural-aware selection is built in. A catalog value can be a `plural { }` block
with the full CLDR category set: `zero`, `one`, `two`, `few`, `many`, `other`
(`other` is the only required branch; the rest fall back to it when absent).
Reference the entry with `{t.key[count_binding]}` where `count_binding` is an
`Int` or `Float` state or binding; the branch is selected at render time using
CLDR plural rules for the active locale: `ja zh ko vi th lo km my id ms`
(`other` for every count), `fr` (`one` for 0 and 1), `pl` (`one` for 1,
`few` for 2–4 except 12–14, `many` for 0/1/5–9 and 12–14), `ru uk`
(one/few/many by the Slavic rules), `bs hr sr` (one/few/otherwise as by Serbian
rules), `ar` (zero/one/two/few/many/other), `cy` (zero/one/two/few/many/other),
`ga` (one/two/few/many/other), `lt` (one/few/other), `lv` (zero/one/other),
`mk` (one for 1). Unknown locales use the CLDR root rule (`one` for integral
1, `other` otherwise). `translations_plural.ame` shows the basic form. Non-
plural entries ignore the `[count]` argument.

```ame
bind locale: String = "en";
bind count: Int = 1;
translations(locale: locale, fallback: "en") {
  locale "en" {
    cart_total: plural { one: "{count} item in the cart"; other: "{count} items in the cart"; };
  }
  locale "ja" { cart_total: "{count} 個のアイテム"; }
}

view {
  Text("{t.cart_total[count]}")
}
```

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
Its locale catalog is kept separately in `examples/strings.ame`, imported after
the `locale` and interpolation bindings are declared.

### Language editions and version reporting

An `ame.toml` project manifest pins the language edition independently from the
AmeUI runtime release and the ViewTree/host protocol versions:

```toml
[language]
edition = "2026"
```

Use `edition = "legacy"` to pin the original grammar explicitly while still
using a project manifest.

`amec check FILE.ame` searches the source directory and its parents for the
nearest `ame.toml`, then reports the selected edition. If there is no manifest,
or the nearest manifest has no `[language]` table, source uses the legacy
dialect. Rust embedders compiling a source string or in-memory modules can
select a dialect with `lang::compile_with_edition` or
`lang::compile_with_sources_and_edition`; existing compile APIs retain legacy
behavior. C hosts can use `ame_runtime_new_with_edition` with
`AME_EDITION_LEGACY` or `AME_EDITION_2026`; `ame_runtime_new` remains a legacy
alias. Edition 2026 accepts an optional
semicolon after each widget in a widget block, so declarations and view children
can use consistent separators:

```ame
view {
  VStack {
    Text("Name");
    Text(title);
  }
}
```

The legacy edition keeps rejecting semicolons between widgets, preserving the
existing grammar for unversioned projects. Future breaking language changes
will be introduced under a new edition. Unsupported edition values are reported
before the source is compiled. `amec --version` prints the compiler, current
language edition, ViewTree version, and host protocol version. New projects
created by `amec new` include an explicit 2026 edition manifest. Unknown keys
inside `[language]` are errors, so misspelling `edition` cannot silently select
the legacy dialect; other manifest sections are left to their own tools.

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

## Two-way controls and local state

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

## Right-to-left and BiDi text

BiDi handling is live but incremental. What ships today:

- Mixed-direction single-line `TextField` and multiline `TextArea` move the caret in
  **visual glyph order** for ArrowLeft/ArrowRight (mixed Latin/Hebrew/Arabic), preserving
  Parley `Affinity` (`Before`/`After`) across undo/redo and snapshots.
- Word-wise movement (`Ctrl`/`Option+Arrow`) follows the visual boundary list for
  RTL-containing text instead of logical byte offsets.
- Single-line fields scroll horizontally in the direction of their paragraph:
  pure RTL paragraphs (first strong character is RTL per `unicode_bidi::InitialInfo`)
  scroll into negative offsets and paint the right-edge-anchored window;
  LTR-headed lines keep the existing positive scroll range.
- Paragraph-level direction is detected from the first strong character. Pure RTL lines
  paint right-aligned by the Parley default (`BufferLine::set_align(None)`), verified
  pixel-level by `tests/rtl_text.rs`.
- Selection paint: the single-line and multiline selection highlight are computed from
  `LayoutRun::highlight` spans — logically adjacent selections over an RTL run split into
  disjoint spans, pinned at span level and at pixel level for single-line fields.
  Password fields keep a prefix-measure path (bullet runs are directionally neutral).
- IME composition round-trips RTL and mixed LTR/RTL text through the binding layer
  (harness-pinned); real native IME behaviour is NOT verified — that needs a live host.

What is NOT implemented yet:

- No application-wide direction override or `.ame` declaration (e.g. `direction: rtl`),
  no built-in widget mirroring, no RTL-aware alignment control, no RTL-aware line-breaking
  configuration, no RTL-aware word segmentation inside IME composition, no RTL-aware
  canvas/drag-drop mirroring, no RTL-aware collection direction.
- Wrapped mixed-direction rows: Parley 0.13 resolves the boundary cursor into the
  preceding visual row (its `LayoutRun::cursor_glyph` fallback claims `cursor.index ==
  glyph.end` for the row containing the glyph), so row-monotone caret claims hold only
  for one-visual-row-per-logical-line paragraphs. Text direction semantics for wrapped
  mixed lines should be verified on a native host; this environment pins non-monotonic
  behaviour honestly rather than asserting Parley claims it never makes.
- OS-level RTL locale detection, locale negotiation, translation of bidi punctuation
  handling, and full accessibility high-contrast mirroring are all host/platform work
  outside this repo's current scope.

## Semantics and boundaries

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
  value. See [`examples/form_validation_runtime.rs`](../examples/form_validation_runtime.rs)
  (with `examples/form_validation_runtime.ame`) for the end-to-end pattern: the
  host maps `FormState` errors onto `invalid:` borders and `FormField error:` captions.
  At the default 16px body text size, TextField, Select, and Checkbox use a
  shared compact line-box height of 25.6px. Larger theme text expands the row
  enough to keep its glyphs visible. Card children use an 8px vertical gap.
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
  values it writes. See [`examples/task_search.ame`](../examples/task_search.ame) for the
  complete host-tracked pattern (`bind_task_status` + `bind_task_result` from a
  `TaskManager` worker).
  The declarative Future/Stream pattern pairs `Async(status)` (branch selection) with a
  bound list for streams: the host feeds `List<Record>` into a `VirtualList(...)`, and
  `Async(status)` picks loading/error/cancelled/timeout/content. There is intentionally
  no dedicated `.ame` stream keyword — a host-driven binding plus `Async(status) { ... }`
  covers the same contract while keeping the wire surface small. See
  [`examples/stream_feed.ame`](../examples/stream_feed.ame).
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
  See [`examples/scale.ame`](../examples/scale.ame) for a complete binding-driven
  example.
  `IconButton(...).dock(max_scale: 1.8, radius: 120)` magnifies the wrapped
  subtree as the pointer approaches its center, which is the desktop dock
  pattern. `max_scale` is the zoom applied at the pointer position (in
  `[1.0, 8.0]`); `radius` is the proximity radius in logical pixels. The
  layout slot and hit area do not change, matching `.scale(...)`.
  See [`examples/dock_magnify.ame`](../examples/dock_magnify.ame).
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
  work in this mode as well. Host protocol v10 additionally accepts an optional
`"accent": "#RRGGBB"` on `set_theme`, which applies the same derived accent
ramp as the `.ame` theme block without replacing the whole palette.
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
  Parameters accept the scalar types plus `RecordType` (`component UserCard(user: User) { Text(user.name) }` — record field paths are in scope inside the body and are type-checked) and `List<RecordType>` (`component TaskList(items: List<ItemRow>) { ForEach(items, row, key: id) { ... } }` — the parameter is a valid `ForEach` source with its own row scope, exactly like a top-level list binding). `examples/component_parameters.ame` demonstrates both.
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
  fixed-row form when no filtering or sorting is needed.
  VirtualList also accepts `lazy: true`. Use it for host-windowed data with
  100,000+ rows: the host pushes only the visible slice and its absolute
  start through `AmeRuntime::set_virtual_list_window` (or `set_virtual_list_size`
  for a known total). A `lazy: true` list built before the host pushes its
  window fails lowering with a source-level diagnostic instead of silently
  rendering an empty list. For host-owned data that always rides on the lazy
  path, declare the backing binding with `= lazy` so the app compiles and
  boots before any window is staged: `bind layers: List<Layer> = lazy;`. The
  binding's runtime value is an empty list until the host pushes its window,
  and `VirtualList(..., lazy: true)` tolerates that state instead of erroring
  on lowering. Only `List<Record>` supports the `lazy` declaration; scalars
  and other types reject it. The host may attach the first window after
  boot; "empty-placeholder" is the declared contract, not a fallback.
  Variable-height rows are available two ways. `VirtualList(items, item,
  key: id, height: 200, row_height: 40, overscan: 1, variable_height: true)`
  treats `row_height` as an estimate: rows measure their natural height, the
  measured heights are cached per row, and the scroll extent plus window
  placement refine as rows become visible. Rows with an explicit
  `.frame(height:)` keep their declared height. For data-driven apps that
  already know every row's height, keep the estimate and supply heights in
  the host language instead.
  `HorizontalVirtualList(items, item, key: id, width: 900, height: 64, item_width: 160, overscan: 2) { ... }` — append `, lazy: true` to require a host-pushed window via `AmeRuntime::set_virtual_list_window` / `set_virtual_list_size` before the tree is built (diagnostic if missing). `item_width: auto` selects variable-width rows measured at render time.
  Both `VirtualList` and `HorizontalVirtualList` also accept `where: <expression>`,
  `sort_by: <field>`, and `sort_order: descending` (default ascending) clauses —
  the same surface the `ForEach` collection accepts. The lowerer filters the
  collection through the shared `foreach_selection` helper (which also detects
  duplicate keys), sorts by the declared field, and slices only the visible
  rows plus overscan; invisible rows never reach the tree. Same contract as
  `ForEach: `item\`-predicates type-check against the record's fields; `sort_by:` takes a
  bare path; `where:` takes any `Bool` expression. See
  `examples/virtual_list_filters/virtual_list_sort_filter.ame` for the minimal
  case and `lang::tests::virtual_list_where_and_sort_filter_apply_consistently_to_the_selected_indices`
  for the contract test.
  is the same contract across the x axis: it emits only the visible slice plus overscan, lays rows out in
  a Row-direction container, tracks the absolute scroll window via the usual `total_count`/`start_index`
  record on the `horizontal_virtual_list` view kind (ViewTree v71+), and paints only the mounted rows
  while the rest of the source never reaches the tree. `item_width` is either a fixed logical-pixel
  width or `item_width: auto`, which measures each row's natural width on mount and refines the horizontal
  scroll extent and the visible window placement from cached per-row measurements (same scheme as
  `variable_height`). Variable-width rows use intrinsic sizing from their content — give rows a
  `.frame(width:)` or padded button to keep measurements deterministic.
  Both `VirtualList` and grid-mode `ForEach` can lay their windows out as
  wrapping adaptive grids: append
  `min_item_width: 180, max_columns: 3, spacing: 10, [max_item_width: 260]`
  to the call. The window count multiplies by the resolved columns, items lay
  out in a taffy grid instead of fixed-height rows, and the scroll extent is
  rows-of-grid × estimated item height. The measurement report resolves the
  painted columns for tests.
- `If(flag) { ... } else { ... }` accepts a Bool expression. Comparisons can
  compare two `Int`, `Float`, or `String` values; `Bool` supports `==` and `!=`.
  Arithmetic expressions can be grouped and compared, for example
  `If((count + 1) * 2 >= 4) { ... }`, and react to updated state.
  The condition lowers to Ame's shared conditional node. The active branch gets its own structural
  identity, so branch-local UI state does not leak across a condition change.
  Conditions and branches are evaluated from the same typed view model on every
  host update; the construct has no OS-specific behavior.
  Only the active branch is lowered on each rebuild: the inactive branch's
  widgets are never evaluated, so their bindings are not read, their errors
  do not surface until the branch becomes active, and their windowed
  collections keep stable `ame-vl-{index}-{ordinal}` source IDs across
  branch flips (REQ-374/REQ-379).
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
- `Overlay { base foreground }` keeps a base view visible under a centered foreground and routes interaction only to the foreground while present. The centering layer fills the window, while its dialog child keeps its intrinsic height; only explicit size constraints such as `Frame(height: ...)` make it fixed-height. `Overlay(action: close_dialog) { ... }` invokes the named action on backdrop click or Escape; app state still decides whether the layer closes.
  `Modal(is_open: dialog_open, on_close: close_dialog) { base: ... content: ... }`
  is the explicit controller form: it keeps the base screen mounted, renders the
  centered modal only while the Bool is true, blocks background interaction, and
  sends backdrop or Escape dismissal through `close_dialog`. Focus returns to its
  prior control when the modal closes.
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
  to `Card { Padding(8) { Text("x") } }`. The Card's own theme inset is additional
  unless a direct `Padding` child is used. Styled cards can override local density,
  for example `Card(padding: 12, spacing: 8, hover_color: "#FF8844", hover_strength: 0.7) { ... }`;
  padding and spacing are integer logical pixels, hover colors use `#RRGGBB`,
  and hover strength is a number from `0.0` to `1.0`. `Surface(...) { ... }`
  also accepts `background: "#RRGGBB"`, `border: true|false`,
  `border_color: "#RRGGBB"`, and `radius` to style its fill and outline.
  `radius: full` produces a pill (half the shorter side), and numeric radii above
  the legacy 256 cap clamp to that same pill shape; per-corner radii accept `full` too.
  Both styled containers accept `hover_border_color: "#RRGGBB"` to tint the
  outline during pointer hover; keyboard focus retains the theme focus ring.
  `hover_duration_ms: 1..10000` and `hover_easing: linear|ease_in|ease_out|ease_in_out`
  override the shared hover transition for that surface. Defaults are 140ms and
  `ease_out`; retargeting mid-transition starts from the current sampled value.
  `hover_elevation: 0..64` controls the hover shadow in logical pixels; zero
  disables it. For `Card`, omission keeps the existing 3px default; for
  `Surface`, omission defaults to 0 (static panel).
  `Surface(...)` is a static, non-interactive container: its default is zero
  hover strength, zero hover elevation, and no focused-within halo (the panel
  never glows or lifts for pointer or inner focus). `Card` keeps the
  interactive hover affordance. To opt an explicit `Surface` into hover
  feedback, pass `hover_color` / `hover_strength` / `hover_elevation`; to opt
  a plain `Card` out, pass `hover_strength: 0.0, hover_elevation: 0.0`.
  Both `Card` and `Surface` also accept `hover_scale: 0.8..1.2`; the complete
  surface scales around its center on hover while its layout slot and hit bounds
  stay fixed. For example:
  `Surface(hover_color: "#344B68", hover_scale: 1.03) { Text("Hover me") }`.
  Dimensions are logical pixels. Omitted colors inherit the theme; outline width
  remains one logical pixel, and omitted values retain the existing defaults.
  `examples/card_density.ame` shows a standard and compact card side by side.
  `SettingsRow("Label", label_width: 180) { ... }` creates a two-column settings
  row: labels share a fixed logical-pixel column and the control area grows into
  the remaining width. The default label column is 180px; explicit widths must
  be 48–640px. `SettingsSection("Interface") { ... }` adds a section caption
  and indents each contained row by 12px, preserving alignment without manual
  padding. `AttachedButton("Browse…", action: choose_folder) { TextField(...) }`
  places a secondary action directly after a growing input while keeping the
  input and button as ordinary focusable controls. `SettingsCard("Preferences")`
  supplies a themed card with a title, 16px inset, and 12px content spacing.
  `UnitPicker(value, unit, min: 0.0, max: 10.0, value_action: ..., unit_action: ...)`
  treats unmatched initial unit bindings the same way `Select` treats them: falls back to the remembered effective option id (or the first declared option) and records a non-fatal diagnostic (`AmeRuntime::take_lowering_notes()`); unit bindings passed by the host go through the regular strict validation instead.
  combines a numeric drag field with a unit Select; declare its available units
  with `Option("id", "label")` entries in the body. The numeric and unit changes
  remain separate typed actions. `ValueSlider(memory_gb, min: 0.0, max: 16.0, unit: "GB", precision: 1)`
  pairs a growing slider with a percentage and, when a unit is supplied, a
  formatted current/maximum value. Precision is limited to 0–3 decimals and
  top-level bindings use the normal implicit binding update action.
  `AdaptiveLabel("Keyboard Shortcuts", compact: "Shortcuts", breakpoint: 240)`
  switches between full and compact text using the available width of its parent.
  `ColorSwatches(selected: accent_color) { Swatch("#E98245") ... }` draws a
  compact row of circular color choices. The selected hex color is a String
  binding; clicking a swatch updates it directly. Swatch colors must be unique
  `#RRGGBB` values, with 1–32 choices. Selection uses a double ring and hover
  adds an accent outline. See `examples/settings_row.ame`.
  `ShortcutEditor(category: category, search: query, reset_action: reset,
  import_action: import_bindings, export_action: export_bindings) { ... }`
  builds a two-pane category navigator and searchable shortcut groups. Declare
  entries as `ShortcutCategory("file", "File") { ShortcutGroup("Project") {
  Keybinding("save", "Save project", save_shortcut, record_action: record) } }`.
  The category and search are String bindings; key assignments are String
  bindings. Duplicate non-empty assignments are marked as conflicts. Activating a
  key row captures the next key chord in the runtime; Escape cancels and an
  unmodified Backspace/Delete clears the assignment. The declared `record_action`
  receives the stable row ID when capture starts and `row-id<TAB>shortcut` when it
  finishes (`row-id<TAB><canceled>` on Escape), so a host can persist or audit the
  result. `Reset all` restores keybinding String bindings to their `.ame`
  initial values, then emits the declared reset host action. Groups can be
  collapsed independently; matching groups stay expanded while a search query
  is active. Import and export buttons emit their host actions so the host can choose a file or storage
  location. Hosts can serialize current assignments with
  `AmeRuntime::export_shortcut_bindings()` and apply that versioned JSON with
  `AmeRuntime::import_shortcut_bindings(&json)`; import validates every binding
  name and shortcut before changing any value. The JSON has `version: 1` and a
  `bindings` object keyed by `.ame` binding name. See
  `examples/shortcut_editor.ame`.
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
  `density: compact|standard|comfortable` scales control heights, insets, and
  radii together without touching typography. Standard density keeps the
  compact desktop 36dp button height; comfortable density floors regular/large
  buttons, selects, text fields, checkboxes, and switches at 44dp for touch and
  mobile layouts. `amec measure --assert-touch-targets` checks the 44dp floor by
  default, and `--min-touch-target 36` relaxes the audit for desktop-density
  screens. Supported tokens include panel/control/input radii, panel padding, body/title/caption
  font sizes, semantic surface/text/border colors, and accent. The font scale applies to
  Text, Title, Caption, buttons, text inputs, Select and checkbox labels, menus, and drag previews.
  `accent` also re-derives `accent_hover`, `accent_pressed`, and the selection
  tint so a single hue keeps the control family coherent; `selection` and
  `focus_ring` override those two tokens directly when an app needs a tint that
  is *not* the accent hue (a monochrome or cinema-dark UI, for example).
  `selection` keeps the built-in 70/255 alpha tint and `focus_ring` is opaque.
  The derived hover/pressed steps are a flat +22/-25 in RGB, which saturates to
  white on a bright accent, so `accent_hover`, `accent_pressed`, and
  `accent_text` are tokens too. Tokens apply in declaration order: put `accent`
  before them or the derived values overwrite the pinned ones.
  Body and caption sizes accept 8–32px; title size accepts 8–72px;
  radii and padding are range-checked. Embedders can still provide a complete custom palette
  from the host language. The UI source is not forked by OS.
  A theme block can live in an imported `theme.ame` file, so multiple screens
  share the same palette, typography scale, radii, and panel density. See
  `examples/theme.ame` and `examples/proportional_layout.ame`.
  Layout wrappers can also be chained as postfix modifiers:
  `Text("Hello").font_size(20).padding(8).align(center)`.
  `Button("Save", action: save).cursor("pencil")` — marks the button (or any widget subtree)
  as a named custom cursor region. The host registers the image through
  `App::custom_cursors()`; Ame applies it while the pointer hovers the region.
  Names follow the cursor naming rules (1–64 chars of [a-zA-Z0-9_-]).
  Inner regions win over outer regions; unregistered names fall back to the
  pointer default. The window's default system cursor is unchanged unless the
  host installs a default via `window { cursor: "name" }`.
  `Text("Hello").line_height(18)` — explicit line-box height override. Text rasterization
  follows this height instead of the theme's 1.35× spacing; `1`–`512` (0 and >512 rejected).
  Chain `.line_height()` after `.font_size()` to match the chosen size. Payloads: `.ame`
  accepts the same values on `TextSecondarySized`/`TextAccentSized`; the wire
  carries `line_height?: integer` on `text_sized` and `text_weighted`.
  Inputs compose with the same wrappers: `TextField(query, "Search", action: query_changed).frame(width: 320)`
  sizes the field to a fixed 320-logical-pixel column, `.relative_width(width: 0.4, min_width: 140, max_width: 320)`
  scales to 40% of the surrounding viewport with bounds, and `.grow(1)` fills the remaining horizontal slot.
  The same wrappers apply to `TextArea(...)`. Padding can also be
  set independently with `.padding(horizontal: 16, vertical: 8)`, and `.frame(width: 320)`,
  `.frame(height: 180)`, or both dimensions constrain only the requested logical-pixel sizes.
  `.relative_frame(height: 0.5, min_height: 160, max_height: 420)` sizes a child to
  half of its parent's content height, clamped to the optional logical-pixel bounds.
  The parent must have a definite height for the fraction to resolve; it composes with
  `.grow()` in nested vertical layouts.
  `.relative_width(width: 0.35, min_width: 80, max_width: 280)` sizes a child to
  a fraction of its parent's content width, with the same optional pixel bounds.
  The parent must have a definite width; it composes with `.grow()` in horizontal layouts.
  `.secondary()` and `.accent()` use theme semantic colors while keeping body-sized typography.
  `.contrast(high|medium|low)` selects the primary, secondary, or placeholder theme text color.
  `.color("#RRGGBB")` (or `#RRGGBBAA`) overrides the rendered text color without
  changing its role, size, weight, or decoration, so light text stays readable on
  dark surfaces even in a light theme.
  `.weight(regular|medium|semibold|bold)` selects an explicit text weight; its
  measured width and rendered glyphs use the same font weight.
  `Text(...)`, `Title(...)`, `Caption(...)`, `.secondary()`, and `.accent()` text
  support `.italic()` and `.underline()` inline styles; the two may be chained in
  either order. Role-based text keeps its theme size and semantic color when decorated.
  `.letter_spacing(-1)` through `.letter_spacing(100)` adjusts spacing in logical
  pixels and can be chained with those inline styles.
  `.font_family("Noto Sans JP")` selects a system-installed or app-registered
  family for one text run; ordinary text continues to use the platform UI font.
  For app-wide script selection, put a `fonts { ... }` block in an imported
  file such as `examples/fonts.ame`. Set `default` for the common family, then
  map `latin`, `japanese`, `chinese`, `korean`, `arabic`, `hebrew`, `cyrillic`,
  `greek`, `devanagari`, or `thai` to a family. Each script entry can set
  `height: 0.5..2.0` to tune its glyph height; `1.0` keeps the requested text
  size. Japanese Han characters use the Japanese family when the same text
  contains Hiragana or Katakana; otherwise Han uses the Chinese family.
  Import the profile before the app with `import "fonts.ame";`. Families may
  be OS-installed or registered from app-owned font files with `FontRegistry`.
  Text color and size modifiers can be chained. Modifiers apply from
  left to right; `.font_size(...)` and `.weight(...)` apply to `Text`, while layout
  modifiers wrap any widget. `.max_width(...)`, `.min_width(...)`, `.grow(...)`,
  and `.align(...)` use the same shared layout behavior as their block forms;
  `.card()` applies the built-in surface treatment around a widget.
  `.safe_area()` pads a widget by the runtime's safe-area insets on all four sides;
  pass explicit sides such as `.safe_area(top: true, bottom: true)` (or bare
  `.safe_area(top, bottom)`) to opt out of other edges. The live insets are also
  exposed to expressions as `safe_area_top`/`safe_area_right`/`safe_area_bottom`/
  `safe_area_left` and the shorter aliases `safe_top`/`safe_right`/`safe_bottom`/
  `safe_left`.
- `Align(start) { ... }` positions a subtree at the start of its parent's
  cross-axis. Use `start`/`top`/`leading`, `center`, `end`/`bottom`/`trailing`,
  or `stretch`; direction-sensitive aliases keep the same source readable in
  horizontal and vertical stacks. This lowers to the shared tree's existing
  alignment node.
- `Grid(columns: 3, spacing: 12) { ... }` uses Taffy's grid layout with equal
  fractional columns, row auto-sizing, and row-major placement. Column count is
  limited to 1–16 and spacing to 0–256 logical pixels. It is available from
  `.ame`, Rust `View::grid`, the `view!` macro, and the Python tree builder.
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
- `AdaptiveGrid(min_item_width: 120, max_columns: 4, spacing: 12, max_item_width: 160)`
  resolves its column count from the measured container width during layout:
  wide windows show more, narrower columns, while items never shrink below
  `min_item_width` or grow past the optional `max_item_width`. Children keep
  stable identities across reflow. Use the headless measurement report
  (`adaptive_grid`) to assert the resolved columns and item width in tests.
  The same windowing options compose with `where:`/`sort_by:`/`sort_order:`: a
  `ForEach(..., where: ..., sort_by: ..., height: ..., row_height: ..., overscan: ...,
  min_item_width: ..., max_columns: ...)` cell applies the filter and sort to the full
  collection before windowing, then lays out the visible rows in the adaptive grid —
  see `examples/adaptive_grid_sorted_tasks.ame`.
- `GridSpan(columns: 2, rows: 1) { ... }` spans tracks and keeps automatic
  row-major placement. Add `column: 2, row: 3` before the span fields to place
  the item at explicit 1-based grid lines. Column positions/spans are limited
  to 1–16 and row positions/spans to 1–256. Rust exposes `View::grid_span`
  and `View::grid_item`; `view!` accepts both automatic and explicit placement.
  Python exposes `grid_span(..., column=2, row=3)`.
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
  See [`examples/task_loading_button.rs`](../examples/task_loading_button.rs)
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
  See [`examples/animated_mesh_gradient.ame`](../examples/animated_mesh_gradient.ame).
- `.pointer_lighting(true)` adds a soft radial highlight that follows the
  pointer while it is over the widget.
- `.shimmer()` sweeps a translucent diagonal highlight across the subtree
  continuously (default 1,800 ms); `.shimmer(duration_ms: 2400)` sets the
  cycle. The band is paint-only and intended for skeleton/loading
  placeholders. See [`examples/shimmer.ame`](../examples/shimmer.ame).
- `.liquid()` renders an animated gooey surface behind the subtree — three
  same-hue blurred blobs drifting and fusing against the panel, the
  organic-hero look. Paint-only, no layout impact. See
  [`examples/liquid.ame`](../examples/liquid.ame).
- `.press_scale(0.94)` gives a control a spring-driven tap squash: it sinks to
  the given scale while pressed and springs back with a subtle overshoot on
  release. `.press_scale()` defaults to `0.96`.
- `.ripple()` paints an expanding ripple ring from the tap point and fades it
  out (480 ms default); `.ripple(duration_ms: 600)` sets the ring lifetime.
- `.drag_inertia()` lets a subtree stretch elastically under a drag and spring
  back with inertia when released. Tune with
  `.drag_inertia(stiffness: 180, damping: 14, max_offset: 96)`;
  `.spring_back()` is an alias. See
  [`examples/tactile_motion.ame`](../examples/tactile_motion.ame).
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
  See [`examples/pendulum.ame`](../examples/pendulum.ame).
- `.border_tracer()` runs a bright band around the rounded border of the
  subtree continuously (clockwise, 0.6 cycles/sec). `.border_tracer(speed: 1.4)`
  sets the pace. Paint-only. See
  [`examples/border_tracer.ame`](../examples/border_tracer.ame).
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
- `.reveal()` wipes the subtree in from the left (900 ms by default);
  `.reveal(duration_ms: 600)` sets the sweep. Any subtree works — titles,
  images, buttons — matching the mockist “text discovers itself” pop.
  See [`examples/reveal.ame`](../examples/reveal.ame).
- `.offset(x, y)` shifts a widget's painted and hit-test bounds by the given
  logical pixels without reflowing its siblings; the flow slot is unchanged.
- `.on_hover(enter: show, exit: hide, exit_delay_ms: 420, group: "panel")`
  fires named actions when the pointer enters or leaves the widget. The exit
  action honors its millisecond delay and is cancelled when the pointer
  returns first. A shared `group` keeps the whole group "entered" while any
  member is hovered, so a panel revealed by one card does not hide while the
  pointer crosses a sibling. Actions must be declared in the app; updates
  arrive through the same `AmeEvent::ActionInvoked` path as clicks.
- `NavigationItem("Home", width: 240, selected: page == \"home\", group: \"sidebar\", key: \"home\", action: go_home) { AssetImage(\"app.nav.home\", 1, 20, 20) }` builds a reusable, accessible navigation control. The application supplies its own icon view, so SVGs and registered assets stay app-owned. The standard row composes icon and label with a shared selection background and accent rail; compact mode keeps the icon hit target and exposes the label to assistive technology. Selection keeps the label in the regular text color. `width` is a positive integer on current revisions; `selected` (a Bool expression) and optional `compact` must be Bool. Keys must be unique within a selection group. The keyword lowers to the same `View::navigation_item(...)` constructor the Rust API exposes.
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

### Backup / version history primitives

`ame_ui::backup::BackupHistory` is the framework ledger for snapshots and restore
points: `BackupTrigger` (`manual` / `auto_save` / `scheduled` / `pre_restore`),
`BackupState` (`pending` → `verifying` → `completed` / `failed`), bounded FIFO
retention with a byte budget (in-flight entries are never evicted,
`prune_to_budget` returns the evicted entries so hosts can reclaim their
backing stores), and `latest_successful` for the restore target of last resort.
Hosts usually drive it through the `App` trait:
`AmeRuntime::record_backup` / `complete_backup` (optionally with
`set_backup_failure_notify(true)` so failures propose an error toast), then
`backup_history()` / `latest_backup()` / `backup_counts()` for the badge/rows.

The recommended restore flow — a **pre-restore safety copy** — is
ability-verified in [`examples/backup_restore_runtime.rs`](../examples/backup_restore_runtime.rs)
(screen: `examples/backup_restore_runtime.ame`): the screen lists snapshots from
host-owned rows (record + state), a row's `Restore` button dispatches the shared
host action with the row key in the event path; the host resolves the key,
takes a `pre-restore` snapshot (`Trigger::PreRestore`) of the target's current
state, and only then performs its own restore. Completed-only restore targets,
in-flight rows are rejected; failure proposal through `AmeEvent` opt-in.
Rust tests (`cargo test --example backup_restore_runtime`) exercise the full
flow, including through `App::on_event` with the real painted tree.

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

`amec-lsp` speaks the Language Server Protocol over stdio: publish-on-type
diagnostics, widget catalogue completion, hover, go-to-definition, the
document symbol outline, component rename (declaration plus every call
site), and whole-document formatting. Point any LSP client at
`target/debug/amec-lsp` with `.ame` files to get editor integration:

```sh
cargo build --bin amec
# or the standalone wrapper:
cargo build --bin amec-lsp
```
The minimal VS Code/Cursor extension in `editors/vscode/` starts
`amec lsp --stdio` automatically; set `ame.amecPath` when `amec` is not on
`PATH`. See [`../editors/README.md`](../editors/README.md) for the other
editors.

`amec new NAME --android` creates an Android Studio NativeActivity project.
Use `--output DIR` to choose another destination. The Rust crate uses the Ame
UI source checkout from which `amec` was built, so change its path dependency
before moving the generated project to a different machine. Android SDK/NDK,
Rust Android targets, and `cargo-ndk` are required; Gradle itself is downloaded
by the checked-in Wrapper. Play signing and AAB publishing are not generated
yet. See [`android.md`](android.md).

`amec new NAME --web` creates a browser starter with `web/index.html` and
`web/main.ame`. It wires pointer, wheel, keyboard, IME composition, clipboard,
and drag/drop DOM events into the wasm `WebHost` and repaints on
`requestAnimationFrame`. See [`web-wasm.md`](web-wasm.md) for build steps and
the Playwright smoke test.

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
`amec preview --layout-motion` enables the layout-motion interpolation opt-in
(`set_layout_motion_interpolation`) for this preview run: descendant layout
moves of nodes with matching stable identities retarget into a 200 ms ease-out
cubic tween instead of jumping (width/height changes still snap; positions
only; respects reduced motion; existing `accessibility { layout_motion: true }`
the same gate can be declared in the app source).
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
that render it with another backend. Java, JavaScript, Go, Python, Kotlin, and Swift can bind
through the C ABI or the existing versioned host protocol. The Go, Java, JavaScript, Kotlin, and
Swift adapters include program-mode startup and typed binding updates;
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
while they are compiled. Imported files can contain `const`, `enum`, `component`,
`record`, `action`, `translations`, a `theme` block, or a `fonts` profile block
and do not declare another app.
Names are currently shared in one app namespace.

```ame
import "components/toolbar.ame";
import "layout.ame";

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

### Custom `Pressable` control

`Pressable(action: action_name, label: "Accessible name", tone: ghost) { ... }` lowers to an
action-bearing Button internally so the full Button interaction contract applies: keyboard focus,
Enter/Space activation, hover feedback, hit-testing, the shared focus ring path, and the accessibility
name from `label:`. Unlike `Button(...)`, Pressable takes a single custom child view (e.g. icon +
caption rows and hand-rolled cards) as its contents, so you do not need a transparent hit area
under the custom layout. Add `tone:` / `size:` / `disabled:` / `loading:` same as Button — defaults
are `ghost` / `regular`. The child is required; an empty content block is a diagnostic.
See `examples/pressable.ame` (`amec check` green).

### Haptic feedback hook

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

### Material declarations

Material specifications can be parsed and inspected as project metadata, but
the native renderer does not yet apply them to a view. `amec check` rejects a
view that wraps content in `Material(name)` instead of silently rendering the
child without the requested effect. In particular,
`blur`, `refraction`, and grain effects do not currently have a drawing path.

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

Dynamic status text can declare its announcement level with
`View::accessible(child, AccessibilityRole::Status, "Rendering finished")
.with_live(AccessibilityLive::Assertive)`; the live region reaches AccessKit
(`off`, `polite`, or `assertive`) instead of relying on role defaults, and
plain `Status` rows keep their polite default.

### Accessibility adaptations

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
