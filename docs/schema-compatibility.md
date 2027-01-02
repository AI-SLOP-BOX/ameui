# View tree schema compatibility

The view-tree schema is a wire contract shared by Ame's language frontends and
the native renderer. Its integer `version` identifies the JSON shape and
semantics; it is separate from the Rust crate version and the host protocol
version.

## Current pre-1.0 policy

- View tree **v80 is the only version accepted by the current runtime**. v80 is additive over v79: the v79 surface is carried unchanged and v80 adds five optional style properties to the `slider` value object (`track_color`, `active_color`, `thumb_color` as `#RRGGBB` strings; `track_thickness` 2–24; `height` 16–96). They were already accepted by the Rust `View::Slider` API since REQ-661/REQ-714; v80 puts them on the wire so a JSON host can style a slider without forking the theme. v79 is additive over v78: the v78 surface is carried unchanged and v79 adds the `backdrop_blur` container kind (a REQ-273 frosted-panel marker: a unit kind-with-`value` whose `radius` integer names the blur radius; the renderer captures the scene behind the panel, blurs it on a downsampled grid, and composites it under the panel's content). v78 is additive over v77: the v77 surface is carried unchanged and v78 adds the `gesture_surface` container kind (a REQ-397 range-based gesture claim whose optional `{pinch, pan_x, pan_y}` payload names `.ame` Float bindings). v77 adds the `animated_visibility` container kind (a unit kind with exactly one child that opts a vanished branch into the REQ-357 exit-presence ghost path). v76 is additive over v74: the v74 surface is carried unchanged. v74 added the optional `reading_order` integer on accessibility properties (explicit reading order for assistive-technology traversal). v76 adds `debounce_ms?: integer` to the TextField value object so hosts can coalesce rapid keystrokes into a single action dispatch, and the `keep_alive` container kind that mounts every child while displaying the `selected` slot only — hidden children stay in the tree so the view-state store keeps their state across tab switches (REQ-234).
- v72 is archived under `schemas/archive/` for reference; it is not accepted by the current runtime.
- The v1-v79 schema files are historical records of development and live under `schemas/archive/` (v69-v79) or
  `docs/history/schemas/` (v1-v68). They are not supported input formats, and no automatic migration from them is provided.
- Before Ame UI 1.0, schema changes may be breaking. A schema bump must update
  `ViewTree::CURRENT_VERSION`, the current schema, its producer/consumer, and
  the compatibility notes together.
- Old schema files stay in the repository for review and history; their
  presence does not imply compatibility.

## View tree v76 to v77

v77 adds the `animated_visibility` container kind (a unit kind with exactly one child): a per-node marker that opts a vanished branch into the REQ-357 exit-presence ghost path without enabling the whole-app presence gate. No required fields added or removed; no structural moves. `view-tree-v77.json` is the fixture; pre-1.0 consumers must reject unknown kinds.

## View tree v79 to v80

v80 adds five optional properties to the `slider` value object: `track_color`, `active_color`, `thumb_color` (`#RRGGBB`), `track_thickness` (`2`–`24` logical pixels) and `height` (`16`–`96` logical pixels). All are optional and `None` keeps the shipped 6px bar / 8px thumb / 32px box byte-for-byte, so v79 producers keep working. The v80 schema also carries the already-accepted `command_palette.autofocus` and `checkbox.strikethrough` optional boolean properties. `view-tree-v80.json` is the fixture; pre-1.0 consumers must reject unknown kinds and unknown slider properties (`additionalProperties: false`).

## View tree v78 to v79

v79 adds the `backdrop_blur` unit kind (a frosted panel marker: exactly one child, `radius` integer in the range 1–128): over the frosted panel, the renderer renders the scene to an offscreen target, downsamples and blurs it with a box filter over a downsampled grid, and draws the blurred image under the panel before its children paint. No required fields added or removed; no structural moves. `view-tree-v79.json` is the fixture; pre-1.0 consumers must reject unknown kinds.

## View tree v77 to v78

v78 adds the `gesture_surface` container kind (a REQ-397 range-based gesture claim): a unit kind-with-`value` whose `{"pinch", "pan_x", "pan_y"}` optional payload names `.ame` Float bindings. Over the surface, OS pinch/pan gestures accumulate their deltas directly into those bindings through the runtime's `__ame_add_float_<binding>` accumulator actions, with no Rust host. `view-tree-v78.json` is the fixture; pre-1.0 consumers must reject unknown kinds.

## View tree v73 to v76 (carrying through v75)

The v75 bump kept the v74 surface untouched: `reading_order` on accessibility properties
from v74 is carried forward verbatim. The v76 bump adds two additive members and one new
container kind:

- `text_field` value gains the optional `debounce_ms?: integer` (0–5000). It is the host's
  declared quiet window for the bound action: the runtime dispatches the action at most once
  per quiet period, even when the field value changes every keystroke. The `.ame` TextField
  additionally accepts `debounce_ms: N` in its options list (bounded 0–5000). (Landed at v75;
  kept in v76.)
- The `keep_alive` kind mounts every child; `value.selected` (integer) picks the visible child
  index. Hidden children are painted with zero-size bounds and register no interaction targets,
  but stay in the tree so the view-state store retains their identity and state across selection
  changes. `.ame` exposes it as `Tabs(binding, action: action, keep_alive: true) { ... }` (REQ-234).
- No required fields added or removed; one additive kind; no structure moved.

Pre-v76 readers reject unknown fields and kinds (`deny_unknown_fields`), so this bump is breaking
for pre-1.0 consumers. The v74 → v75 → v76 migrations renamed the fixture file to
`view-tree-v76.json` with every case bumped to 76.

## View tree v72 to v73

v73 adds the `ledger` kind used for the Backup History and Saved Search panes. The header band
pains a category caption on the left and a `title` string on the right; row entries are composed
children and paint with the ordinary widget pipeline. Pre-v73 readers reject ledger nodes as
unknown view kinds. The v72 fixture file was renamed to `view-tree-v73.json` with every
case version bumped to 73.


## View tree v58 to v59

v59 adds optional viewport IDs to horizontal scroll nodes and the `sync_scroll`
container node. Hosts can now synchronize identified horizontal scroll regions,
including the header and virtualized body of an `.ame Table`. Existing v58 trees
remain historical and are not accepted by the current runtime.

## View tree v60 to v61

v61 adds optional `auto_height` to `scroll_view`. Overlay foregrounds use this
mode inside their centered viewport: short dialogs keep intrinsic height, while
long content is capped and scrolls through the normal scroll interaction path. Earlier trees remain
historical and are not accepted by the current runtime.

## View tree v61 to v62

v62 adds optional `hover_scale` to styled cards and surfaces. The renderer
interpolates the complete painted subtree from scale 1.0 to the requested value
when hovered, while leaving layout and pointer bounds unchanged. Earlier trees
remain historical and are not accepted by the current runtime.

## View tree v62 to v63

v63 adds the optional `hover_border_color` property to styled cards and
surfaces. It controls the interpolated pointer-hover outline while keyboard
focus continues to use the theme focus ring. Earlier trees remain historical
and are not accepted by the current runtime.

## View tree v63 to v64

v64 adds optional `hover_duration_ms` and `hover_easing` properties to styled
cards and surfaces. They override the shared hover preset for that surface;
omitted values retain the default transition. Earlier trees remain historical
and are not accepted by the current runtime.

## View tree v64 to v65

v65 adds optional `hover_elevation` to styled cards and surfaces. It controls
the shadow size during pointer hover; zero disables the shadow, while an omitted
value preserves the existing default. Earlier trees remain historical and are
not accepted by the current runtime.

## View tree v59 to v60

v60 adds the `relative_frame` layout wrapper. It sizes a child to a fraction of
its parent content height and can clamp that height with optional pixel bounds.
Earlier trees remain historical and are not accepted by the current runtime.

## View tree v38 to v39

v39 adds a selectable single-child wrapper for compound rows, so Table rows can
share the same host-owned selection intents as Tree rows and selectable buttons.
Table opts in with both `selected: field` and `select_action: action`; the field
must be Bool and the action receives the stable row key plus selection mode.

## View tree v40 to v41

v41 adds a `wrap` node with item and line spacing for responsive horizontal
flow layout. The container wraps children into additional rows when its
available width is exhausted. v40 trees remain historical and are not accepted
by the current runtime.

## View tree v41 to v42

v42 adds a `selectable_text` leaf for read-only labels that support pointer
selection and copy. It shares ordinary text layout and accessibility labeling,
while edit and IME input remain disabled. v41 trees remain historical and are
not accepted by the current runtime.

## View tree v42 to v43

v43 adds a required `invalid` boolean to text-field nodes. Hosts and `.ame`
frontends can use it to show theme-aware validation feedback while keeping
validation rules and error text in the application. v42 trees remain historical
and are not accepted by the current runtime.

## View tree v43 to v44

v44 adds a `markdown` text node containing bounded inline spans with plain,
strong, emphasis, code, or link styling. Link targets are retained for host
interpretation. v43 trees remain historical and are not accepted by the current
runtime.

## View tree v44 to v45

v45 adds optional follow-bottom behavior and a one-shot scroll command to
vertical `scroll_view` nodes. The command `-1` targets the current bottom;
non-negative values target a logical-pixel offset. Component child slots are
expanded by the `.ame` compiler before serialization and therefore do not add a
wire node. v44 trees remain historical and are not accepted by the current
runtime.

## View tree v45 to v46

v46 adds an `indeterminate` boolean to checkbox values. It exposes the
accessible mixed state for aggregate selection controls; activating a mixed
checkbox emits `true`, allowing the host to select all items. v45 trees remain
historical and are not accepted by the current runtime.

## View tree v46 to v47

v47 adds an optional `tooltip` string to button values. It is shown after a
short hover delay and is limited to 512 characters. Existing buttons omit the
field and retain their previous behavior. v46 trees remain historical and are
not accepted by the current runtime.

## View tree v47 to v48

v48 adds an optional `animation` object to `split_pane` values. It specifies
the duration and easing used when the controlled ratio changes; pointer
resizing remains direct. Existing trees omit the field and keep immediate
updates. v47 trees remain historical and are not accepted by the current
runtime.

## View tree v39 to v40

v40 adds a leaf `canvas` node with a stable `canvas_id` string. It reserves a
normal layout rectangle and delegates drawing to the host's `App::draw_canvas`
callback. The callback receives logical bounds and records Vello vector content
at that point in tree order; it cannot yet import an arbitrary external wgpu
texture. Existing trees without canvas nodes keep the same behavior.

## View tree v37 to v38

v38 adds optional selection group/key metadata to buttons. Selectable controls
emit host-owned `replace`, `toggle`, or `extend` selection intents. Hosts apply
the request to their full data set, which keeps range selection correct when
the visible rows are virtualized. Existing buttons are unchanged.

## 1.0 and later

Before the 1.0 release, freeze the schema and publish the supported contract.
After 1.0, additive optional fields may remain within a schema version only if
older readers can safely ignore them. Changes to required fields, node meaning,
event payloads, or validation rules require a new version and a documented
migration path. Each release must state which prior version it accepts; the
runtime must reject every other version explicitly.

There is intentionally no migration implementation yet: the current schemas
are pre-release development snapshots, not released compatibility promises.

## Host protocol v3 to v4

Protocol v4 adds structured values for same-window drop actions. A drop target's
`action_invoked.data.value` is now `{ "payload": "…", "position": "before" |
"inside" | "after" }`; source-start actions and all other action values keep
their previous scalar forms. The `ready.protocol_version` must be `4`. Hosts
that parse drop actions should accept this object and use the stable
`target_path` to identify the destination. Protocol v3 remains documented by
[`schemas/archive/ame-host-protocol-v3.schema.json`](../schemas/archive/ame-host-protocol-v3.schema.json) and retains its scalar-only action contract.

## Host protocol v4 to v5

Protocol v5 adds `file_drag_entered`, `file_drag_exited`, and `file_dropped`
events from the native window system. Entered and dropped events carry one
`path` per event and optional logical window coordinates `x` and `y`. Paths are
serialized as lossy UTF-8 so non-Unicode platform paths may not round-trip
exactly; applications that require exact non-Unicode path bytes need a
platform-specific file service. Dropping onto a declared `DropTarget` also
emits the existing `action_invoked` drop value with that path as its payload.
The `ready.protocol_version` must be `5`. The v4 schema remains the reference
for hosts that do not consume native file events.

## Host protocol v6 to v7

v7 adds serialized pinch, pan, and rotation gesture events and updates the
ready handshake to view tree v47. iOS forwards winit's native gesture
recognizers; Android derives two-finger pinch, centroid pan, and rotation from
touch points while keeping the existing first-touch widget path for single
finger controls. Android pinch deltas are relative distance changes, positive
for zoom-in. Hosts can receive these platform gestures without taking over
touch recognition. v6 remains historical and is not accepted by the current
runtime.

## View tree v48 to v49

v49 adds `z_stack` and a single-child `positioned` wrapper. The first ZStack child establishes the stack size; subsequent ordinary children fill that box, while Positioned children use optional top/right/bottom/left logical-pixel insets. Offsets are bounded to 32768.

## View tree v49 to v50

v50 adds an `opacity` wrapper node around exactly one child. Its opacity is a
finite value from 0 to 1. An optional animation object specifies duration and
easing for target changes; omitting it applies opacity immediately. v49 trees
remain historical and are not accepted by the current runtime.

## Host protocol v9 to v10

Protocol v10 pairs with view-tree v80. It keeps the v9 event shapes and adds
two things that had already shipped in the runtime but were not advertised on
the wire: the four-edge docking drop positions (`left` / `right` / `top` /
`bottom`) and `image/gif` in asset responses. Hosts must report
`protocol_version: 10` and `tree_version: 80` in their `ready` record; the
verified contract is [`schemas/ame-host-protocol-v10.schema.json`](../schemas/ame-host-protocol-v10.schema.json)
with fixtures in `tests/fixtures/host-protocol-v10.json`.

`set_theme` gains an optional `accent` field (`#RRGGBB`). It is additive: a v9
record without the field keeps working, and the runtime derives the hover /
pressed / selection / accent-text ramp from it. Unknown fields are rejected,
because the protocol schema uses `additionalProperties: false`.

The six shipped adapters (JS, Go, Java, Kotlin, Swift, Python) pin both
numbers. `scripts/check_adapter_versions.py` compares their constants with
`CURRENT_VERSION` / `HOST_PROTOCOL_VERSION` on every push so a future bump
cannot leave an adapter silently rejecting every real runtime handshake.

## Host protocol v8 to v9

Protocol v9 retains the same event shape and accepts the current view-tree v50
contract. It does not add event kinds or change host-to-runtime update records.
Hosts must report `protocol_version: 9` and `tree_version: 50`; protocol v8
remains the historical contract for view tree v49.

## Host protocol v5 to v6

Protocol v6 adds `app_resumed` and `app_suspended` lifecycle events, plus a
`touch` event carrying the active touch pointer ID, phase, and logical window
coordinates. The native window layer routes the first active touch through the
same primary-pointer interactions used by mouse input. Secondary Android
touches contribute to the v7 app-level gesture events; they are not emitted as
independent raw `touch` events. The
`ready.protocol_version` must be `6`. Protocol v5 remains the reference for
hosts that do not consume lifecycle or touch events.

## Migration note template

For every future schema version that changes an already released contract, add
one entry using this format:

```markdown
### vNN — short change title

- Released in: Ame UI X.Y.Z
- Change: what changed in the serialized contract.
- Impact: which producers, consumers, and stored files are affected.
- Migration: exact steps or an explicit statement that no migration is needed.
- Before: minimal old JSON or `.ame` example.
- After: equivalent new JSON or `.ame` example.
- Support window: versions that can still read or write the old form.
```

Do not add a schema snapshot without updating this document and the matching
compatibility checks. Historical schemas are reference artifacts unless a
runtime support window is explicitly stated.


## View tree v29 to v30

Virtual-list metadata now carries `total_count` and `start_index`, with an optional `source_id`. This preserves full scroll geometry while a language frontend emits only the currently requested row window. Producers that send a complete list use `total_count = children.length` and `start_index = 0`; windowed producers set the global start index and total row count. Consumers must reject child windows that extend past `total_count`.


## View tree v30 to v31

Adds the `select` node with a controlled string `selected` ID, up to 256
`{id, label}` options, a disabled flag, and an optional action ID. Selection
actions carry the selected stable ID as a string. `.ame` producers use
`Select(binding, action: name) { Option("id", "Label") }`. This is a
pre-1.0 schema change; v31 readers reject v30 trees.


## View tree v31 to v32

Adds `split_pane`, a two-child container with an axis, a first-pane ratio from
0.05 to 0.95, and an optional numeric resize action ID. Divider drags emit the
new ratio as a number; the host writes its accepted ratio back in the next tree.
This is a pre-1.0 schema change; v32 readers reject v31 trees.


## View tree v32 to v33

Adds `horizontal_scroll_view` with a fixed logical-pixel viewport width. The
renderer clips its children, preserves a per-view horizontal offset, accepts
horizontal wheel or touchpad deltas (and Shift+vertical wheel), and applies the
platform scroll physics already used by vertical scroll views. This is a
pre-1.0 schema change; v33 readers reject v32 trees.


## View tree v33 to v34

Adds `drag_source` and `drop_target` single-child wrappers. Crossing the
pointer drag threshold invokes the source's named action with its stable string
payload. Releasing over the topmost drop target invokes that target's named
action with the same payload; its target node identity identifies the drop
location. This is an in-window pointer interaction; leaving the window cancels
it. Native cross-window drops, file drops, drag previews, and keyboard DnD are
not part of this version. This is a pre-1.0 schema change; v34 readers reject
v33 trees.


## View tree v34 to v35

Adds the `grid_span` wrapper with one child and bounded `columns` (1–16) and `rows` (1–256) spans. Grid auto-placement continues to choose the starting cell in row-major order. This is a pre-1.0 schema change; v35 readers reject v34 trees.


## View tree v35 to v36

GridSpan values now include nullable `column` and `row` fields. When provided, they place the item at 1-based grid lines; omitted positions retain automatic row-major placement. Span fields and single-child structure are unchanged. This is a pre-1.0 schema change; v36 readers reject v35 trees.


## View tree v36 to v37

Adds a single-child `context_menu` wrapper with stable named actions, labels,
and disabled state. Secondary-clicking its child opens a menu at the pointer;
Escape dismisses it, outside clicks close it, and pointer or keyboard selection
dispatches `ActionInvoked` with the wrapper node as target. This is a pre-1.0
schema change; v37 readers reject v36 trees.

## View tree v52 to v53

Adds an optional `loading` boolean to button values. When true, hosts show the
button's busy indicator and suppress activation; the application remains the
owner of task lifecycle and must clear the value when the operation finishes or
is cancelled. This is a pre-1.0 schema change; v53 readers reject v52 trees.

## View tree v55 to v56

v56 adds optional table-sort binding metadata to button nodes. A Table header
button updates the bound sort field and toggles its bound direction when the
same column is selected again, while still dispatching the declared host action.
v55 trees remain historical and are not accepted by the current runtime.

## View tree v54 to v55

v55 adds optional `hover_color` (`#RRGGBB`) and `hover_strength` (`0.0..=1.0`)
values to `card_styled` nodes. Cards inherit the theme hover color and full
strength when these values are omitted. v54 trees remain historical and are
not accepted by the current runtime.

## View tree v53 to v54

v54 adds the `card_styled` node with optional `padding` and `spacing` values.
Both are logical pixels in the range 0–256; omitted values retain the theme's
existing card inset and child spacing. v53 trees remain historical and are not
accepted by the current runtime.
