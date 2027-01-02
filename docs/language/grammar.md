# Grammar subset

Part of the [Ame language reference](../ame-language.md).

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
locale discovery are not implemented yet. See [Right-to-left and BiDi text](bidi.md#right-to-left-and-bidi-text) for paragraph-level direction behaviour.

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

## Language editions and version reporting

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
