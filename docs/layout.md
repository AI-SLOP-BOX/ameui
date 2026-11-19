# Layout Container Sizing and Expansion in AmeUI

This document details how layout containers expand to available space, how intrinsic sizing interacts with layout primitives, and how coordinates relate to native window and viewport insets.

---

## 1. Coordinate Space & Viewport Insets

AmeUI renders into the client area of the desktop window:

1. **Title Bar Reservation:** On macOS, the top 28 logical pixels are reserved for the title bar / window controls.
   - The drawable content area starts at `y = 28.0`.
   - Layout computations and pointer events automatically map to this content area.
2. **Platform Insets (`App::viewport_insets`):** Apps can specify safe insets (`EdgeInsets { top, right, bottom, left }`). These insets pad the root container while preserving absolute child coordinate mapping.

---

## 2. Layout Containers & Expansion Rules

AmeUI uses a Taffy flexbox-backed layout system. Container expansion follows predictable rules:

### `VStack` and `HStack` / `Stack`
- **Direction:** `VStack` stacks vertically (`FlexDirection::Column`), `HStack` stacks horizontally (`FlexDirection::Row`).
- **Main Axis Sizing:** Intrinsic to the sum of children's heights/widths plus spacing. They do **not** expand along the main axis unless wrapped in `Grow` or placed in a container with a fixed or filling size.
- **Cross Axis Sizing:** Defaults to stretch (`align_items: STRETCH`). Children will fill the available cross-axis width (in `VStack`) or height (in `HStack`) unless constrained with alignment (`Align(Start)`, `Align(End)`, `Align(Center)`) or explicit `Frame`/`MaxWidth`.

### `Grow`
- **Behavior:** Applies `flex_grow: weight` and `flex_shrink: 1.0` to the child node.
- **Usage:** In a `VStack`, a `Grow` container will expand vertically to fill remaining parent height. In an `HStack`, it expands horizontally to fill remaining row width.
- **Intrinsic Sizing Interaction:** If a sibling has an intrinsic size (e.g. an icon or label) and another sibling is wrapped in `Grow(1)`, the intrinsic sibling retains its natural size while the `Grow` sibling claims all remaining space.

### `Center`
- **Behavior:** Establishes `align_items: CENTER` and `justify_content: CENTER`.
- **Usage:** Centers child content within its allocated layout bounds. Does not artificially inflate parent bounds beyond what the parent provides.

### `Frame` & `LayoutLimits`
- **`Frame(width, height)`:** Imposes an explicit logical width and/or height constraint (`Some(u32)` or `None`). When an axis is `None`, intrinsic sizing applies along that axis.
- **`MaxWidth(width)`:** Clamps maximum width while allowing the child to shrink intrinsically. Ideal for dashboard cards or settings columns that should not over-stretch.
- **`LayoutLimits(min_w, max_w, min_h, max_h)`:** Declares hard minimum and maximum bounds for flexible responsive components.

### `ScrollView` & `HorizontalScrollView`
- **Vertical `ScrollView(height)`:** Establishes a fixed-height scroll viewport with automatic vertical clipping (`active_clips`). Content taller than `height` can be smoothly scrolled.
- **Nested Scrolling:** Nested inside responsive sidebars or card columns, scroll containers report their exact viewport bounding boxes for clipping and hit testing, ensuring events never leak outside the visible container.

### `Overlay`
- **Modal Positioning:** Displays a foreground over a full-size base view.
- **Centering & Title Bar:** The foreground is centered inside the content viewport (`width` x `height - 28.0`), clearing the native macOS title bar (`y >= 28.0`).
- **Intrinsic Sizing:** The foreground retains its requested intrinsic or maximum dimensions (e.g. `Card` with `MaxWidth(480)` or bounded `ScrollView`) rather than stretching to the full screen.
- **Backdrop Dismissal:** Clicks outside the foreground boundary automatically invoke `dismiss_action_id` (or Escape key), while clicks inside the foreground content are dispatched exclusively to child controls.

---

## 3. Responsive Patterns Reference

### Responsive Sidebar / Content Split
```rust
HStack(spacing: 0) {
    // Fixed or bounded navigation column
    Frame(Some(240), None) {
        VStack(spacing: 4) {
            NavigationItem("Dashboard", icon, 240, selected: true, ...)
            NavigationItem("Settings", icon, 240, selected: false, ...)
            Spacer()
        }
    }
    // Content area expanding to fill window
    Grow(1) {
        ScrollView(viewport_height) {
            // Dashboard cards with bounded max width
            MaxWidth(800) {
                Card {
                    // Content
                }
            }
        }
    }
}
```

### Unboxed Navigation Rows
Use `View::navigation_item` or `View::navigation_item_compact`:
- Full-width clickable hit area without unwanted button fills or outlines.
- Selected state paints a subtle surface hover fill and a 3px accent rail at the leading edge.

---

## 10. Implementation Order (internal note)

`src/layout.rs` is intentionally small: it is the Taffy-backed boundary, not the
behavior catalog. The frontend (`src/lang.rs` + `src/lang/`) owns surface syntax
semantics; the renderer (`src/widgets/`) owns paint and hit targets; `src/layout.rs`
owns only the layout tree construction and result read-out from Taffy.

Order of remaining layout work, in priority:

1. **text wrap/size correctness** (TextArea intrinsic height completeness — see
   REQ-019), 2. **incremental layout / dirty tracking** (shared with REQ-231's
   incremental re-lowering), 3. **variable-height virtual lists** (excluding
   from 1.0 scope; tracked in roadmap-status), 4. **RTL BiDi mirroring**
   (tracked separately). This ordering is authoritative for layout feature work;
   anything outside it is post-1.0.
