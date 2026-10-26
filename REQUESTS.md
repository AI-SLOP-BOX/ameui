# AmeUI requests for Kagari

These are requests for the AmeUI workstream. Kagari will adapt around the current API; please do not treat this file as permission to change AmeUI from the Kagari repository.

## Priority requests

- **Modal positioning:** `Overlay` content currently appears at the top edge of the native window and can be clipped. Center the foreground inside the content viewport, accounting for the macOS title bar, and keep backdrop dismissal and focus behavior intact.
- **Responsive sizing:** add predictable min/max sizing and proportional or fractional widths for cards and columns. Layouts should remain balanced while the window is resized down to the declared minimum size.
- **Text metrics:** expose reliable font size, line height, and baseline controls. Japanese text should not clip, and labels should align consistently with icons and controls.
- **SVG assets:** keep inline SVG support and add a stable way to load SVG files from the app asset store, preserve aspect ratio, and tint icons for default, hover, selected, and disabled states.
- **Accent color tuning:** the current AmeUI orange reads too saturated and heavy in Kagari. Allow a lighter, softer accent tone while preserving clear contrast and distinct hover/pressed states.
- **File and folder selection:** provide native open/save and directory-picker actions that return paths to the host app, so project and cache settings do not need placeholder routes or path text entry.
- **Text-field sizing:** allow fields to fill a bounded column or set a maximum width. Long paths should be readable and editable without making settings rows overflow.
- **Section separators:** provide a responsive horizontal divider with theme-aware color and thickness for dashboard sections and tables.

## Follow-up

- Make scroll containers report and clip their viewport bounds consistently when nested in a responsive sidebar/content layout.
- Provide a compact icon-only navigation mode at small widths, with an accessible label or tooltip and a clear selected state.
- Document which layout containers expand to available space and how intrinsic sizing interacts with `Grow`, `Center`, `Frame`, `ScrollView`, and `Overlay`.
- **Navigation row styling:** expose a full-width navigation item that composes an SVG icon and label, with independent icon/label colors, a dark selected surface, and a narrow accent rail. Current `Button` tones force large orange or gray fills, while `Card` adds an outline, so the sidebar cannot retain Kagari's existing selected-row appearance without custom rendering.
- **Precise layout alignment:** provide predictable horizontal and vertical alignment controls for children inside rows, plus a way to align a screen to the content viewport edges. The current navigation row can be the right size yet remain offset from the target, and `Grow` does not make the sidebar/footer fill the visible window as expected. Include stable row/icon/label baselines and explain how viewport insets affect coordinates.
- **Composable hit areas:** let a single clickable row compose SVGs, text, and other child views while making the entire row respond to pointer input and exposing one accessible label/action. Today Kagari has to layer a nearly transparent button over the icon and keep a separate text button; the layered button's actual hit bounds do not reliably cover the full row, so the visual and interactive areas can diverge.
- **Dashboard card sizing:** support bounded card widths and predictable horizontal image/details layouts. With only one recent project, the card should keep a useful maximum width instead of stretching across the whole dashboard; the preview should keep its aspect ratio and not claim most of the card when the details need room. Make image fit behavior explicit (contain/cover) so the app can reproduce the reference layout consistently.
- **Asset image visibility:** a host-provided, valid WebP `AssetImage` currently occupies its layout area but appears as a solid black rectangle in Kagari's AmeUI home screen. Ensure asynchronous decode completion schedules a repaint and draws the decoded image; expose a visible loading/error state or diagnostic instead of leaving an indistinguishable blank block.
