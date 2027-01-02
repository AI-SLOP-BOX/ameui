# Right-to-left and BiDi text

Part of the [Ame language reference](../ame-language.md).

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
