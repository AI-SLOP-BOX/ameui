# Professional UI Design Archetypes & Visual Ground Truth (REQ-310)

This guide defines the standard UI archetypes, component conventions, layout structures, and design tokens for building zero-shot, professional-grade desktop creative and studio applications in AmeUI.

AI agents and human developers should follow these established patterns to construct interfaces that match industry-standard creative suites (Photoshop, After Effects, Figma, DAWs) without manual guess-and-check.

---

## 1. Core Design Archetypes

Desktop creative applications typically fall into two fundamental structural archetypes:

```
┌────────────────────────────────────────────────────────────────────────┐
│                   ARCHETYPE A: Full-Screen Document                    │
│                 (Photoshop, Figma, Illustrator, DAW)                    │
├────────────────────────────────────────────────────────────────────────┤
│ [Top Global MenuBar] (File, Edit, Image, Layer, View, Window, Help)   │
├────────┬───────────────────────────────────────────────┬───────────────┤
│ [Left] │ [Center Viewport]                             │ [Right]       │
│ Tools  │ - Infinite or Padded Canvas / Document Area   │ - Properties  │
│ Rail   │ - Drop Zone / Visual Artwork / Zoom Control   │ - Layers Tree │
│ (36px) │ - Document Tabs bar                           │ - Color Picker│
│        │                                               │ - History     │
├────────┴───────────────────────────────────────────────┴───────────────┤
│ [Bottom Status Bar] (Document Dimensions, Zoom %, Color Space, Saved)  │
└────────────────────────────────────────────────────────────────────────┘

┌────────────────────────────────────────────────────────────────────────┐
│                 ARCHETYPE B: Modal / Startup Workspace                 │
│              (After Effects, Premiere, Project Launchers)              │
├────────────────────────────────────────────────────────────────────────┤
│ [Top Navigation Bar] (Logo, App Title, Workspace Switcher, Preferences)│
├────────────────────────────────────────────────────────────────────────┤
│ [Dimmed Outer Backdrop (#171A1F)]                                      │
│   ┌──────────────────────────────────────────────────────────────────┐ │
│   │ [Floating Modal Dialog Surface / Card (#24252A, rx: 10)]         │ │
│   │ - Window Title Bar with Close/Cancel Action                      │ │
│   │ - Tab Navigation Bar (General, Advanced, 3D Renderer)            │ │
│   │ - Form Controls Grid / Sunken Input Fields / Pill Buttons        │ │
│   │ - Right Side Aspect Ratio / Monitor Preview Card                 │ │
│   │ - Sticky Footer Actions (Cancel, Primary Confirm OK)             │ │
│   └──────────────────────────────────────────────────────────────────┘ │
└────────────────────────────────────────────────────────────────────────┘
```

---

## 2. Structural Patterns by Archetype

### Archetype A: Full-Screen Document & Workspace (Photoshop / DAW Pattern)
1. **Top Global MenuBar (`MenuBar`)**:
   - Height: 28px – 36px.
   - Access keys formatted as `ファイル(F)`, `編集(E)`, `表示(V)` or `&File`.
   - Keyboard shortcuts right-aligned (e.g. `Ctrl+N`, `Ctrl+O`, `Ctrl+S`).
2. **Left Tool Palette (`Toolbar`)**:
   - Fixed width (36px – 48px).
   - High-density tool buttons with active toggle state (`tone: primary` vs `tone: secondary`).
   - Grouped into selection, manipulation, vector, and navigation tools.
3. **Center Viewport**:
   - Top document tab strip showing active document title (`document.psd ×`) and color mode (`RGB/8`).
   - Interactive canvas area (`View::canvas` / `PreviewCanvas`) surrounded by rulers or safe drop zones.
4. **Right Inspector / Dock Panels (`DockWorkspace` / `VStack`)**:
   - Width: 240px – 320px.
   - Accordion-foldable sections: Properties, Layer Tree with visibility checkboxes and blend modes, Color Palette.
5. **Bottom Status Bar**:
   - Height: 22px – 28px.
   - Informational captions: zoom level, active tool hint, memory/performance status.

### Archetype B: Floating Modal & Startup Launcher (After Effects Pattern)
1. **Centered Container**:
   - Wrapped inside `View::Center` over an outer dark backdrop (`#171A1F` – `#18191D`).
   - Dialog bounds clamped to 88%–92% viewport width/height to avoid edge clipping.
2. **Surface Card (`DialogSurface`)**:
   - Interior background: `#24252A` or `#1E2024`.
   - Subtle authentic border: `#34353A` (1.2px) and corner radius `rx: 8 – 10`.
   - Elevation drop shadow separating dialog from background.
3. **Form Controls Layout**:
   - Left column (60%): Sunken inputs (`TextField` with dark background `#1A1B1F` and border `#34373D`), dropdowns (`SelectOption`), lockable aspect ratio chains.
   - Right column (40%): Monitor / ratio preview box with wireframe guides and metadata table.
4. **Action Buttons**:
   - Cancel button: secondary tone (`#393B41`, neutral text).
   - Confirm OK button: vibrant primary accent (`#F68E20` orange or `#1473E6` blue, bold white text).

---

## 3. Standard Design Tokens & Visual Values

### Color Hierarchy (Dark Creative Theme)
| Token Role | Hex Color | Usage |
|---|---|---|
| **Outer Backdrop** | `#171A1F` / `#18191D` | Canvas workspace, modal backdrop, window root |
| **Surface Level 1** | `#1E2024` / `#24252A` | Cards, side panels, floating dialog body |
| **Surface Level 2** | `#272B2E` / `#2C2F35` | Title bars, active tab indicator row, card headers |
| **Sunken Input** | `#1A1B1F` | Text fields, numeric spinboxes, sunken canvas borders |
| **Border Subtle** | `#2B2D35` / `#34353A` | Panel dividers, card outlines, header separator lines |
| **Border Active** | `#3D4047` / `#5E5F61` | Focused inputs, hovered cards |
| **Accent Primary** | `#EB9339` / `#FF7F00` | After Effects / Kagari vibrant orange highlight |
| **Accent Action** | `#1473E6` / `#2D71D2` | Photoshop primary action button, selection links |
| **Text High Contrast**| `#FFFFFF` / `#F0F2F5` | Main titles, selected button text, dialog headers |
| **Text Body** | `#CED1D8` / `#EFF2F4` | Form labels, standard buttons, table cell text |
| **Text Dimmed** | `#8F96A4` / `#95999C` | Captions, secondary metrics, shortcut badges |

### Typography & Sizing Rules
- **Window / Modal Title:** 18px – 20px, medium/bold weight.
- **Section Heading:** 14px – 16px, semibold weight.
- **Control & Button Text:** 12px – 14px, regular/medium weight.
- **Microcopy & Metadata:** 10px – 11px, regular weight.
- **Button Heights:** Small = 28px, Standard = 36px, Hero Action = 46px – 86px.
- **Input Field Height:** 36px – 40px (Sunken, 4px border radius).

---

## 4. Reusable Standard Composable Components

AmeUI provides high-level composables in `src/view.rs` that embody these archetypes:

- **`AppHeroLauncher`**: Centers title, subtitle, prominent action buttons, and secondary links for studio home screens (REQ-338).
- **`MenuBar` / `MenuBarMenu` / `MenuBarItem`**: Standard top-level desktop menu bar with access keys, shortcuts, and context menu dropdowns (REQ-341).
- **`Breadcrumb` / `BreadcrumbItem`**: Step-based navigation trail using small secondary buttons and current-leaf caption (REQ-049〜057).
- **`amec export-assets`**: CLI command to extract and synchronize all SVG and raster graphics to local `assets/` directories (REQ-339).

When writing `.ame` DSL or Rust view trees, compose these standard primitives rather than hardcoding manual coordinate offsets or raw SVG drawings.

