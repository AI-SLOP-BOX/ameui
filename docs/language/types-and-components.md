# Types, components, and imports

Part of the [Ame language reference](../ame-language.md).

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

## Optional scalar values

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

## File imports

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

## Pure functions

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
