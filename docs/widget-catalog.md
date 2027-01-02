# `.ame` Widget Catalog

Every built-in `.ame` widget, grouped by the role it plays in a screen. The
authoritative keyword set is `RESERVED_WIDGET_NAMES` in
[`src/lang/parser.rs`](../src/lang/parser.rs); a `tests/docs_entry_point.rs`
check keeps this page in sync with it. For arguments, modifiers, and semantics
see [ame-language.md](ame-language.md), and for a machine-readable catalog
(widget names, argument order, modifiers, theme and accessibility keys) run:

```sh
amec schema
```

Rust-native apps have the same widgets through `View` constructors in
[`src/view/`](../src/view/); `.ame` and Rust `view!` lower to the same
`ViewTree`.

## Text

| Widget | Purpose |
| --- | --- |
| `Text` | Primary body text leaf. |
| `Title` | Section or window title typography. |
| `Caption` | Secondary small text. |
| `Label` | Label text for an associated control or group. |
| `Markdown` | Single wrapping text node with inline `**strong**`, `*emphasis*`, `` `code` ``, and styled links. |
| `SelectableText` | Text leaf whose content can be selected and copied. |
| `AdaptiveLabel` | Label that adapts its emphasis to the surrounding context. |

## Buttons & actions

| Widget | Purpose |
| --- | --- |
| `Button` | Primary/secondary/destructive action button with tone, size, icon, tooltip, and disabled state. |
| `IconButton` | Icon-only action button. |
| `DropdownButton` | Button that opens a menu of actions. |
| `AttachedButton` | Button attached to exactly one input or content child. |
| `Pressable` | Custom pressable control with host- or `.ame`-declared press behavior. |

## Inputs & value controls

| Widget | Purpose |
| --- | --- |
| `TextField` | Single-line text input bound to a `String` binding. |
| `TextArea` | Multiline text input. |
| `EditableText` | Inline editable text leaf. |
| `CompositeInput` | Group of input children that validates and commits as one field. |
| `FormField` | Labeled field wrapper with validation and error text. |
| `Checkbox` | Boolean checkbox bound to a `Bool` binding. |
| `Switch` | Boolean toggle bound to a `Bool` binding. |
| `Slider` | Numeric slider bound to a `Float` binding. |
| `ValueSlider` | Slider with a visible numeric value readout. |
| `Stepper` | Increment/decrement numeric control. |
| `Knob` | Rotary numeric control. |
| `DragValue` | Scrubbable numeric value with an explicit action. |
| `Rating` | Star rating input. |
| `Select` | Single-select dropdown; may be searchable. |
| `Option` | Choice entry inside a `Select`. |
| `DatePicker` | Date field with a calendar picker. |
| `ColorPicker` | Color field with a picker. |
| `ColorSwatches` | Palette of predefined color choices. |
| `Swatch` | Single color swatch. |
| `FontPicker` | Font-family picker. |
| `UnitPicker` | Picker for a unit-suffixed value. |

## Display & feedback

| Widget | Purpose |
| --- | --- |
| `Icon` | Built-in or registered vector icon. |
| `Badge` | Small status/count marker. |
| `Chip` | Compact tag or filter token. |
| `Avatar` | User or entity avatar. |
| `ProgressBar` | Determinate progress indicator. |
| `Skeleton` | Loading placeholder with an optional shimmer. |
| `EmptyState` | `empty:`/`content:` branch wrapper for an empty collection. |
| `Divider` | Horizontal/vertical separator rule. |

## Media & assets

| Widget | Purpose |
| --- | --- |
| `Image` | Raster image from a path, asset, URL, or data URI, with fit modes. |
| `AssetImage` | Raster image resolved through the host asset provider. |
| `Bitmap` | Raw bitmap image leaf. |
| `Svg` | Vector image from a source, with fit modes. |
| `SvgAsset` | Vector image resolved through the host asset provider. |

## Layout & surfaces

| Widget | Purpose |
| --- | --- |
| `VStack` | Vertical stack with spacing and cross-axis alignment. |
| `HStack` | Horizontal stack with spacing and cross-axis alignment. |
| `ZStack` | Overlapping stack; children default to centered fill. |
| `Column` | Vertical layout container. |
| `Horizontal` | Horizontal layout container. |
| `Vertical` | Vertical layout container. |
| `Grid` | Fixed-column grid with spacing. |
| `NamedGrid` | Grid addressed by named areas. |
| `GridSpan` | Child that spans multiple grid tracks. |
| `AdaptiveGrid` | Grid that adapts its column count to available width. |
| `Adaptive` | Breakpoint-driven layout choosing compact/regular/wide children. |
| `Responsive` | Breakpoint-driven layout (alias family of `Adaptive`). |
| `Wrap` | Flow layout that wraps children onto new lines. |
| `Align` | Align one child on the cross axis. |
| `AlignGroup` | Shared label/content alignment across grouped rows. |
| `Center` | Center a child in both axes. |
| `Padding` | Inset a child by a fixed amount. |
| `Indent` | Horizontal indentation wrapper. |
| `Spacer` | Flexible empty space. |
| `Grow` | Flex-grow weight wrapper. |
| `MaxWidth` | Cap a child's width. |
| `MinWidth` | Floor a child's width. |
| `Card` | Card surface with padding and elevation styling. |
| `Surface` | Styled surface container. |
| `frosted` | Frosted-glass surface variant (translucent fill with blur fallback). |
| `Overlay` | Stacking overlay container. |
| `Positioned` | Child placed at explicit offsets in its parent. |
| `SplitPane` | Two-pane resizable split. |
| `MultiSplit` | Three-or-more pane resizable split. |
| `HitArea` | Accessible hit target with an action and optional role. |

## Scrolling & virtualization

| Widget | Purpose |
| --- | --- |
| `ScrollView` | Vertical scroll container. |
| `HorizontalScrollView` | Horizontal scroll container. |
| `VirtualList` | Row-virtualized list backed by a binding. |
| `HorizontalVirtualList` | Column-virtualized horizontal list. |
| `SyncScroll` | Synchronizes scrolling across a list of scroll views. |
| `ZoomLod` | Zoom-level-of-detail wrapper between `min_scale` and `max_scale`. |

## Navigation & disclosure

| Widget | Purpose |
| --- | --- |
| `Tabs` | Tab set with a bound selection and optional `keep_alive: true`. |
| `Tab` | One page inside `Tabs`. |
| `Breadcrumb` | Trail of navigation items. |
| `NavigationItem` | One entry in a navigation area. |
| `Pagination` | Page selector. |
| `Accordion` | Collapsible disclosure section. |
| `DeckSwitcher` | Card-deck switcher with configurable card size and spacing. |
| `AutoHide` | Auto-hiding chrome wrapper around a single child. |

## Overlays & commands

| Widget | Purpose |
| --- | --- |
| `Modal` | Modal dialog over a base view. |
| `BottomSheet` | Sheet anchored to the bottom edge. |
| `ManagedOverlay` | Overlay with managed modal, escape, and focus-return policy. |
| `CommandPalette` | Searchable command launcher. |
| `Command` | One command entry inside a palette. |

## Settings & shortcuts

| Widget | Purpose |
| --- | --- |
| `SettingsCard` | Titled card grouping settings rows. |
| `SettingsRow` | One labeled settings row. |
| `SettingsSection` | Section grouping settings cards. |
| `ShortcutCategory` | Grouping for shortcut bindings. |
| `ShortcutEditor` | Editable keyboard-shortcut assignment. |
| `ShortcutGroup` | Group of related shortcuts. |
| `Keybinding` | Single recorded key binding. |

## Data & visualization

| Widget | Purpose |
| --- | --- |
| `Table` | Virtualized data table with columns and stable keys. |
| `Tree` | Hierarchical tree view. |
| `Timeline` | Editable timeline track view. |
| `TimelineView` | Read-only timeline view. |
| `Ledger` | Backup/saved-search ledger list. |
| `Diff` | Diff summary row. |
| `DiffView` | Side-by-side text diff viewer. |
| `CurveEditor` | Editable curve widget. |

## Docking

| Widget | Purpose |
| --- | --- |
| `DockSpace` | Whole docking workspace. |
| `DockPanel` | Dockable panel. |
| `DockWorkspace` | Split/tab workspace inside a dock space. |
| `DockSplit` | Resizable split between dock panes. |
| `DockTabs` | Tab group between dock panes. |
| `DockPane` | Leaf pane inside dock tabs. |

## Drag, drop & gestures

| Widget | Purpose |
| --- | --- |
| `DragSource` | Item that can be dragged. |
| `DropTarget` | Drop destination accepting Ame payloads or OS files. |
| `GestureSurface` | Surface that accumulates pinch/pan deltas into float bindings. |

## Canvas & native content

| Widget | Purpose |
| --- | --- |
| `Canvas` | Host-rendered slot for custom GPU content (`id` 1–128 chars). |
| `NativeSurface` | Host-native surface slot (`id` 1–128 chars). |

## Control flow & async state

| Widget | Purpose |
| --- | --- |
| `If` | Conditional branch widget. |
| `ForEach` | Keyed repeated child generation over a binding. |
| `Async` | Branch widget for an async binding: `loading`, `error`, `cancelled`, `timeout`, `content`. |
| `AsyncBoundary` | Alias form of `Async` for async state boundaries. |
| `AnimatedVisibility` | Presence-animated show/hide wrapper. |

## Modifiers

Widgets are customized with chained modifiers (`.padding(...)`,
`.frame(...)`, `.animate(...)`, `.accessibility(...)`, `.scroll_driven(...)`,
and the feel modifiers `.snap_to_children`, `.snap_to_others`, `.marquee`,
`.nudge`, `.caret_motion_duration`, `.scroll_fling`). The full modifier list is
published by `amec schema` and specified in
[ame-language.md](ame-language.md#grammar-subset).

## Related

- [ame-language.md](ame-language.md) — grammar, semantics, and lowering.
- [layout.md](layout.md) — layout sizing and expansion rules.
- [motion.md](motion.md) — animation and feel primitives.
- [canvas-and-gestures.md](canvas-and-gestures.md) — Canvas slots and gestures.
