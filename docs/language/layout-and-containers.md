# Layout and containers

Part of the [Ame language reference](../ame-language.md).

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

- `ViewTree` v21 adds the versioned grid container to the shared runtime tree.
  The schema remains an intermediate runtime contract. It does not define the
  `.ame` grammar, type system, or error messages.
- Window dimensions are logical pixels. Initial `size` must be at least
  `min_size`; both must be positive and within the desktop runtime's limits.
