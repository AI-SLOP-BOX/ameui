# Desktop interaction model

Ame UI must provide reusable interaction primitives. An application chooses
what its objects mean; the framework owns consistent input delivery, focus,
text editing, pointer capture, scrolling, accessibility semantics, and platform
services. A Todo app is a demanding sample, not a source of Todo-only APIs.

## Recommended Todo sample behavior

| Situation | Behavior |
| --- | --- |
| Single click a row | Select the row. Clicking its checkbox toggles completion. |
| Edit task text | F2 or double-click enters inline editing; text is selected only in edit mode. |
| Text selection | Double-click selects a Unicode word segment; triple-click selects the line. A drag confines the pointer after it moves beyond the click slop. |
| Click elsewhere while editing | Commit the edit, then apply the new target's action. |
| Enter in a single-line editor | Commit; Enter in the add field creates a task. IME composition Enter only confirms composition. |
| Shift+Enter | Insert a newline in multiline task editing. |
| Escape while editing | Revert to the value from edit start and leave edit mode. |
| Window deactivation | Keep the draft and focus identity; disable the OS IME session until focus returns. |
| Long pasted text | Task editor grows to a reasonable maximum, then scrolls internally. |
| Resize while editing | Reflow text while preserving cursor and selection by grapheme boundary. |
| Tab navigation | Checkbox, task title, row actions, then next row; hidden actions remain keyboard reachable. |
| Focus leaves the viewport | Scroll the focused control into view, including sliders, splitters, and draggable rows. |
| Arrow keys | Navigate rows when the list owns focus; move the caret when an editor owns focus. |
| Ctrl/Cmd+A | Select editor text in an editor; select all rows when the list owns focus. |
| Copy | Copy selected task titles as plain text; editor selection copies text only. |
| Undo | Text edits and task operations share the app's undo history; platform modifier is Ctrl on Windows/Linux, Cmd on macOS. |
| Delete | Delete selected rows when the list owns focus; edit text when an editor owns focus. |
| Multi-select | Shift-click / Shift+Arrow extends a range; Ctrl/Cmd-click toggles one row. |
| Context menu | Row commands appear on a row; text editing commands take precedence over selected-row commands. |
| Reorder | Drag a dedicated row handle; edge hover scrolls the list. Preserve stable-key selection and scroll anchor. |
| Scrolling | Wheel and touchpad retain device delta information; Ctrl/Cmd+wheel zoom is opt-in. |
| Click during scroll inertia | The first primary press inside the moving scroll region stops the glide; it does not activate content beneath the pointer. |
| Diagonal trackpad scroll | A short-lived dominant-axis lock suppresses minor cross-axis drift and can switch when the other axis clearly takes over. |
| Cancel a drag | Escape restores a slider or SplitPane to its drag-start value and cancels a pending drop. |
| Canvas pan | While the pointer is over a canvas, holding Space marks canvas pointer events with `space_pressed`; the app owns the pan gesture. |
| Narrow window | Collapse navigation before shrinking the content column; keep primary actions visible. |
| DPI/display change | Recompute physical surfaces and hit regions from logical layout dimensions. |
| Closing | Persist app data before close; restore window and list position when practical. |
| Unsaved changes | The app vetoes the first close request, shows its own confirmation UI, and requests exit after Save or Discard. |
| Mouse side buttons | Back and Forward arrive as pointer buttons `Other(4)` and `Other(5)`; apps assign navigation or history semantics. |

These are product defaults for the sample. Apps can choose different policies
without changing the shared tree or renderer.

## Apple Reminders reference observed on this Mac

The Japanese macOS app opens as a split view: a left navigation area with
prominent smart-list tiles (Today, Scheduled, All, Flagged, Urgent, Completed)
and user lists, and a right content area for the selected list. The toolbar
groups sharing, section creation, adding a reminder, and search. The Edit menu
exposes undo/redo, clipboard actions, due-date presets, and indent/outdent;
commands are disabled when their target context is unavailable. This is a
useful interaction reference, not a mandate to copy Apple's visual design.

The account currently has no visible active reminder rows, so row editing,
multi-selection, drag reordering, and reminder detail behavior have not been
observed. Do not create sample data in the user's account just to inspect them.

## Framework responsibilities

1. **Input and commands:** normalize key identity and platform shortcut modifier;
   deliver press/release, repeats, pointer buttons, wheel device and deltas;
   provide command routing with focused-widget, app, and window scopes.
2. **Focus and selection:** stable focus identity across rebuilds, explicit
   focusability/tab order, keyboard-visible focus, pointer capture, and generic
   single/multiple selection models keyed by stable item identity.
3. **Editing:** single-line and multiline editors, IME-safe commit, selection,
   clipboard, undo grouping, escape/submit policies, and resize-stable cursor
   positions. A widget exposes editing events; the app decides when a domain
   object is committed.
4. **Layout and scrolling:** logical-pixel constraints, responsive sizing,
   text wrapping, clipping, scroll anchoring, auto-scroll during drag, and
   device-aware wheel/touchpad behavior.
5. **Desktop services:** accessibility tree and actions, system theme/text scale,
   monitor scale changes, native clipboard/context menus, notifications, and
   durable storage hooks. Cloud synchronization and conflict resolution belong
   to an app's data layer, not the UI tree.

## Current implementation status

Implemented: stable `NodePath` state, buttons and single-line/multiline text
fields with clipping and scrolling, physical-pixel-aligned text image placement,
Japanese IME preedit/commit, keyboard and
double/triple-click text selection, Tab/Shift+Tab traversal, focus rings, Enter/Space button activation
with pressed feedback, pointer press/release activation, system text clipboard
shortcuts, bounded undo/redo, min/max/fill layout, cross-axis alignment, scroll
clipping, mouse wheel scrolling, logical window resize handling, and a desktop
AccessKit bridge for semantic roles, labels, values, bounds, focus requests,
button/checkbox/select activation, slider adjustment, and text replacement.
Clipboard, IME, and screen-reader behavior still need interactive checks on
native hosts.

Still missing: OS-level pointer capture, scroll anchoring, accessible table/tree
semantics, full screen-reader focus and text-selection synchronization, system
theme/text scale and monitor DPI transitions, native application-menu
integration on Linux, persistence and notification service abstractions.
`App::native_menus()` installs application
menu groups on macOS and Windows and routes selected item IDs to
`on_native_menu_action()`; native accelerators are not integrated and the menu
API is not yet expressible in `.ame`.

`App::on_close_requested()` can veto a native close request; the app can then
show an unsaved-changes dialog and return `true` from `exit_requested()` after
the user confirms Save or Discard. The default close policy exits immediately.
Override `App::window_modified()` to add a trailing `*` to the native window
title while the document has unsaved changes. The host owns saved state and
the close-confirmation UI.
Mouse Back and Forward are normalized to `PointerButton::Other(4)` and
`PointerButton::Other(5)` and are available to `App::on_event()`; Ame does not
assign application-specific navigation semantics.

`App::system_tray()` installs a static RGBA icon and command menu at desktop
event-loop startup. Left activation restores and focuses the main window;
`close_to_tray()` hides it instead of exiting, and tray menu actions return to
the host. Linux uses the KSNI/StatusNotifier backend, whose availability depends
on the desktop shell. Dynamic menu updates, login startup registration,
notifications, and `.ame` tray declarations are not implemented.

## Headless Rust UI interaction

`UiTestHarness` creates and lays out a Rust `App` at a chosen logical viewport
without opening a native window or creating a GPU surface. It supports
coordinate or target-based button clicks, Tab focus traversal, Enter activation
and text submission, committed text insertion into the focused editor, and
slider dragging. Local Rust callbacks run through the normal action registry;
portable action events are delivered to `App::on_event`. After each completed
interaction the harness rebuilds the view, so assertions can inspect
`harness.app()` and `harness.tree()`.

This is an early interaction harness. It does not simulate OS key repeat,
clipboard, IME composition, native accessibility, or renderer presentation.

## Multi-pane Rust composition

Rust apps can use `multi_split_pane(axis, panes, weights, on_change)` to compose
three or more panes from the existing constrained SplitPane nodes. Weights are
relative pane sizes and each pane must occupy at least five percent of the
total. Divider callbacks receive the divider index and its local ratio. This
keeps each divider independently resizable while preserving the current shared
tree contract; `.ame` still expresses multi-pane layouts by nesting `SplitPane`.
