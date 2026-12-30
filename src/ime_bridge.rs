//! REQ-511: unified IME bridge core (Web `wasm32` × desktop).
//!
//! This is the **target-independent** slice shared by both hosts. A browser
//! host reads a hidden DOM `<textarea>`'s `compositionstart` /
//! `compositionupdate` / `compositionend` events (plus `selectionStart` for the
//! caret) and feeds the primitive values into these pure helpers; a desktop
//! host feeds the equivalent preedit/commit callbacks from its window backend.
//! The result of a completed composition is a [`CompositionCommit`] that a
//! host applies to its bound text field through [`BoundTextField::apply_commit`].
//!
//! Everything here is allocation-light, uses only `std`, and never touches the
//! DOM, JS, widgets or the window runtime. All floating-point inputs are
//! sanitised (NaN/infinity never escape a geometry helper) and all byte indices
//! are snapped to valid UTF-8 character boundaries, so hostile or partial
//! event streams cannot panic the bridge.
//!
//! Residual (intentionally out of scope for this pure module): the actual DOM
//! listener / `web-sys` wiring and the desktop window-callback wiring are not
//! implemented here. Those hosts must translate their native events into the
//! `start` / `update` / `end` calls below.

use unicode_segmentation::UnicodeSegmentation;

/// Default logical-pixel height of the candidate window anchored under a caret.
pub const DEFAULT_CANDIDATE_HEIGHT: f64 = 24.0;

/// Smallest usable width/height for a synthesised caret or candidate rectangle.
const MIN_RECT_EXTENT: f64 = 1.0;

/// Fallback caret height used when the supplied value is not finite.
const DEFAULT_CARET_HEIGHT: f64 = 16.0;

/// Returns `value` when it is finite, otherwise `fallback`.
fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

/// Snaps a byte index into `text` down to the nearest valid UTF-8 boundary.
///
/// Out-of-range indices clamp to `text.len()`. DOM `selectionStart` is
/// expressed in UTF-16 code units; the host is responsible for converting that
/// to a UTF-8 byte offset before passing it here.
pub fn clamp_byte_boundary(text: &str, byte: usize) -> usize {
    let mut end = byte.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Converts a UTF-16 code-unit offset inside `text` to a UTF-8 byte boundary.
/// Offsets landing inside a UTF-16 surrogate pair snap back to the character
/// start instead of panicking or splitting a code point.
pub fn utf16_to_utf8_boundary(text: &str, utf16_offset: usize) -> usize {
    let mut seen = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        if seen >= utf16_offset {
            return byte_idx;
        }
        let next = seen.saturating_add(ch.len_utf16());
        if next > utf16_offset {
            return byte_idx;
        }
        seen = next;
    }
    text.len()
}

/// Converts a UTF-8 byte offset inside `text` (clamped to a valid char
/// boundary) to its UTF-16 code-unit offset.
pub fn utf8_to_utf16_offset(text: &str, byte_offset: usize) -> usize {
    let clamped = clamp_byte_boundary(text, byte_offset);
    text[..clamped].encode_utf16().count()
}

/// Snaps a byte index into `text` down to the nearest extended grapheme-cluster
/// boundary so combining marks and emoji ZWJ sequences are never split.
pub fn clamp_grapheme_boundary(text: &str, byte: usize) -> usize {
    let end = clamp_byte_boundary(text, byte);
    for (index, grapheme) in text.grapheme_indices(true) {
        if index + grapheme.len() > end {
            return index;
        }
    }
    end
}

/// Visual x of a caret inside a preedit string.
///
/// `origin_x` is the logical x where the preedit starts, `caret_byte` is the
/// (UTF-8 byte) caret offset inside `text`, and `advance` is the width of one
/// grapheme cluster. The caret x is `origin_x + advance * graphemes_before_caret`,
/// which makes it track the caret as the user edits or moves inside the
/// composition without counting combining marks or ZWJ emoji as separate cells.
/// Non-finite inputs yield a finite result.
pub fn caret_x(origin_x: f64, text: &str, caret_byte: usize, advance: f64) -> f64 {
    let origin = finite_or(origin_x, 0.0);
    let advance = finite_or(advance, 0.0).max(0.0);
    let caret = clamp_grapheme_boundary(text, caret_byte);
    let graphemes_before = text[..caret].graphemes(true).count() as f64;
    finite_or(origin + advance * graphemes_before, origin)
}

/// Logical-pixel caret rectangle used to anchor the IME candidate window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretGeometry {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Logical-pixel rectangle for the IME candidate window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CandidateRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl CaretGeometry {
    /// Converts this caret rectangle into [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        vello::kurbo::Rect::new(self.x, self.y, self.x + self.width, self.y + self.height)
    }

    /// Creates a [`CaretGeometry`] from [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self {
            x: rect.x0,
            y: rect.y0,
            width: rect.width(),
            height: rect.height(),
        }
    }
}

impl From<CaretGeometry> for vello::kurbo::Rect {
    fn from(rect: CaretGeometry) -> Self {
        rect.to_kurbo()
    }
}

impl From<vello::kurbo::Rect> for CaretGeometry {
    fn from(rect: vello::kurbo::Rect) -> Self {
        Self::from_kurbo(rect)
    }
}

impl CandidateRect {
    /// Converts this candidate rectangle into [`vello::kurbo::Rect`].
    pub fn to_kurbo(self) -> vello::kurbo::Rect {
        vello::kurbo::Rect::new(self.x, self.y, self.x + self.width, self.y + self.height)
    }

    /// Creates a [`CandidateRect`] from [`vello::kurbo::Rect`].
    pub fn from_kurbo(rect: vello::kurbo::Rect) -> Self {
        Self {
            x: rect.x0,
            y: rect.y0,
            width: rect.width(),
            height: rect.height(),
        }
    }
}

impl From<CandidateRect> for vello::kurbo::Rect {
    fn from(rect: CandidateRect) -> Self {
        rect.to_kurbo()
    }
}

impl From<vello::kurbo::Rect> for CandidateRect {
    fn from(rect: vello::kurbo::Rect) -> Self {
        Self::from_kurbo(rect)
    }
}

/// Builds the candidate-window anchor rectangle from caret geometry.
///
/// The candidate window sits directly below the caret (`y = caret.y +
/// caret.height`) and is horizontally aligned with it (`x = caret.x`), so it
/// tracks the caret whenever the caret geometry changes. Widths/heights are
/// clamped to a 1-pixel minimum and non-finite inputs fall back to safe
/// defaults, keeping the result finite.
pub fn candidate_rect(caret: CaretGeometry, candidate_height: f64) -> CandidateRect {
    let x = finite_or(caret.x, 0.0);
    let y = finite_or(caret.y, 0.0);
    let caret_height = finite_or(caret.height, DEFAULT_CARET_HEIGHT).max(MIN_RECT_EXTENT);
    let width = finite_or(caret.width, MIN_RECT_EXTENT).max(MIN_RECT_EXTENT);
    let height = finite_or(candidate_height, DEFAULT_CANDIDATE_HEIGHT).max(MIN_RECT_EXTENT);
    CandidateRect {
        x,
        y: finite_or(y + caret_height, y),
        width,
        height,
    }
}

/// Builds the candidate-window anchor rectangle and keeps it inside the screen.
///
/// The base [`candidate_rect`] sits below the caret; near the bottom edge it
/// flips above the caret, and on every axis the rectangle is clamped so it
/// never hangs off the screen. Non-finite screen dimensions collapse to zero
/// and still yield a finite rectangle.
pub fn candidate_rect_within(
    caret: CaretGeometry,
    candidate_height: f64,
    screen_width: f64,
    screen_height: f64,
) -> CandidateRect {
    let candidate = candidate_rect(caret, candidate_height);
    let sw = finite_or(screen_width, 0.0).max(0.0);
    let sh = finite_or(screen_height, 0.0).max(0.0);
    let caret_y = finite_or(caret.y, 0.0);
    let mut y = candidate.y;
    if y + candidate.height > sh {
        let above = caret_y - candidate.height;
        if above >= 0.0 {
            y = above;
        }
    }
    let max_x = (sw - candidate.width).max(0.0);
    let max_y = (sh - candidate.height).max(0.0);
    CandidateRect {
        x: candidate.x.clamp(0.0, max_x),
        y: y.clamp(0.0, max_y),
        ..candidate
    }
}

/// The finalised result of one composition: text to insert plus the field
/// range to replace and the caret position afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompositionCommit {
    /// Final composed text to write into the bound field.
    pub text: String,
    /// Byte offset in the field where the composition started.
    pub replace_start: usize,
    /// Byte length of the preedit being replaced at `replace_start`.
    pub replace_len: usize,
    /// Caret byte offset in the field after applying this commit.
    pub caret: usize,
}

/// One IME composition timeline, driven by hidden-textarea DOM events.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CompositionState {
    #[default]
    Idle,
    Composing {
        /// Field byte offset where the composition was anchored.
        anchor: usize,
        /// Current preedit text (the composed string so far).
        text: String,
        /// Caret byte offset inside `text` (from DOM `selectionStart`).
        cursor: usize,
    },
}

impl CompositionState {
    /// `compositionstart`: anchor a new composition at `anchor` with initial
    /// data `data` and caret `cursor`. Returns `true` when state changed.
    pub fn start(&mut self, anchor: usize, data: &str, cursor: usize) -> bool {
        let next = CompositionState::Composing {
            anchor,
            text: data.to_owned(),
            cursor: clamp_byte_boundary(data, cursor),
        };
        let changed = *self != next;
        *self = next;
        changed
    }

    /// `compositionupdate`: replace the in-progress preedit text/caret.
    /// Returns `false` (and does nothing) when idle or unchanged.
    pub fn update(&mut self, data: &str, cursor: usize) -> bool {
        let CompositionState::Composing {
            text, cursor: old, ..
        } = self
        else {
            return false;
        };
        let cursor = clamp_byte_boundary(data, cursor);
        if text.as_str() == data && *old == cursor {
            return false;
        }
        *text = data.to_owned();
        *old = cursor;
        true
    }

    /// `compositionend`: finalise the composition and produce a commit.
    ///
    /// `data` is the DOM `compositionend.data` (the final composed string).
    /// Passing `None` treats the last preedit text as final. The replaced field
    /// range is `[anchor, anchor + last_preedit_len)`, so the bound field ends
    /// up showing the committed text with the caret placed right after it.
    /// Returns `None` when no composition was in progress.
    pub fn end(&mut self, data: Option<&str>) -> Option<CompositionCommit> {
        let CompositionState::Composing { anchor, text, .. } = self else {
            return None;
        };
        let replace_len = text.len();
        let final_text = data.unwrap_or(text.as_str()).to_owned();
        let commit = CompositionCommit {
            caret: anchor.saturating_add(final_text.len()),
            text: final_text,
            replace_start: *anchor,
            replace_len,
        };
        *self = CompositionState::Idle;
        Some(commit)
    }

    /// Aborts an in-progress composition without committing anything.
    pub fn cancel(&mut self) -> bool {
        if matches!(self, CompositionState::Composing { .. }) {
            *self = CompositionState::Idle;
            true
        } else {
            false
        }
    }

    /// Whether a composition is currently in progress.
    pub fn is_composing(&self) -> bool {
        matches!(self, CompositionState::Composing { .. })
    }

    /// Current preedit text, if composing.
    pub fn preedit_text(&self) -> Option<&str> {
        match self {
            CompositionState::Composing { text, .. } => Some(text),
            CompositionState::Idle => None,
        }
    }

    /// Visual caret x inside the current preedit, given its origin x and a
    /// per-character advance. Idle states report the origin unchanged.
    pub fn caret_x(&self, origin_x: f64, advance: f64) -> f64 {
        match self {
            CompositionState::Composing { text, cursor, .. } => {
                caret_x(origin_x, text, *cursor, advance)
            }
            CompositionState::Idle => finite_or(origin_x, 0.0),
        }
    }

    /// Candidate rect anchored at the current composition caret.
    ///
    /// `origin_x` is the preedit origin, `y` the caret's top edge,
    /// `caret_height` the caret height and `advance` the per-character width.
    pub fn candidate_rect(
        &self,
        origin_x: f64,
        y: f64,
        caret_height: f64,
        candidate_height: f64,
        advance: f64,
    ) -> CandidateRect {
        candidate_rect(
            CaretGeometry {
                x: self.caret_x(origin_x, advance),
                y,
                width: MIN_RECT_EXTENT,
                height: caret_height,
            },
            candidate_height,
        )
    }

    /// Candidate rect anchored at the composition caret and clamped to the
    /// provided screen rectangle (flipping above the caret at the bottom edge).
    #[allow(clippy::too_many_arguments)]
    pub fn candidate_rect_within(
        &self,
        origin_x: f64,
        y: f64,
        caret_height: f64,
        candidate_height: f64,
        advance: f64,
        screen_width: f64,
        screen_height: f64,
    ) -> CandidateRect {
        candidate_rect_within(
            CaretGeometry {
                x: self.caret_x(origin_x, advance),
                y,
                width: MIN_RECT_EXTENT,
                height: caret_height,
            },
            candidate_height,
            screen_width,
            screen_height,
        )
    }
}

/// Minimal model of the text field a composition is bound to.
///
/// Hosts mirror their real `TextField`/`TextArea` binding into this value (or
/// apply the same range replacement directly). It is intentionally just a
/// `String` plus a byte caret so the commit semantics remain testable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoundTextField {
    pub text: String,
    pub caret: usize,
}

impl BoundTextField {
    /// Creates a field with a caret clamped to a valid UTF-8 boundary.
    pub fn new(text: impl Into<String>, caret: usize) -> Self {
        let text = text.into();
        let caret = clamp_byte_boundary(&text, caret);
        Self { text, caret }
    }

    /// Applies a finished composition: replaces `[replace_start,
    /// replace_start + replace_len)` with `commit.text` and syncs the caret.
    pub fn apply_commit(&mut self, commit: &CompositionCommit) {
        let start = clamp_byte_boundary(&self.text, commit.replace_start);
        let end = clamp_byte_boundary(&self.text, start.saturating_add(commit.replace_len));
        let mut next = String::new();
        next.push_str(&self.text[..start]);
        next.push_str(&commit.text);
        next.push_str(&self.text[end..]);
        self.caret = clamp_byte_boundary(&next, commit.caret);
        self.text = next;
    }

    /// Applies a [`CompositionCommit`] to a host buffer that did NOT already
    /// contain the preedit text, inserting `commit.text` at `commit.replace_start`
    /// without deleting any existing suffix characters.
    pub fn apply_commit_inserting(&mut self, commit: &CompositionCommit) {
        let start = clamp_byte_boundary(&self.text, commit.replace_start);
        let mut next = String::new();
        next.push_str(&self.text[..start]);
        next.push_str(&commit.text);
        next.push_str(&self.text[start..]);
        self.caret = clamp_byte_boundary(&next, start.saturating_add(commit.text.len()));
        self.text = next;
    }

    /// Inserts text directly at the caret (e.g. a paste without composition).
    pub fn insert(&mut self, text: &str) {
        let caret = clamp_byte_boundary(&self.text, self.caret);
        let mut next = String::new();
        next.push_str(&self.text[..caret]);
        next.push_str(text);
        next.push_str(&self.text[caret..]);
        self.caret = caret.saturating_add(text.len());
        self.text = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_composition_sequence_commits_composed_text_to_bound_field() {
        // "既存" = 6 bytes; "にほん"/"日本語" = 9 bytes. The composition is
        // anchored at the end of the existing field text.
        let mut field = BoundTextField::new("既存", 6);
        let mut state = CompositionState::default();

        assert!(state.start(field.caret, "にほん", 9));
        assert_eq!(state.preedit_text(), Some("にほん"));
        assert!(state.update("日本語", 9));
        assert_eq!(state.preedit_text(), Some("日本語"));

        let commit = state
            .end(Some("日本語"))
            .expect("compositionend produces a commit");
        assert_eq!(commit.text, "日本語");
        assert_eq!(commit.replace_start, 6);
        assert_eq!(commit.replace_len, 9);
        assert_eq!(commit.caret, 15);

        field.apply_commit(&commit);
        assert_eq!(field.text, "既存日本語");
        assert_eq!(field.caret, 15);
        assert!(!state.is_composing());
    }

    #[test]
    fn pin_candidate_position_tracks_composition_caret() {
        let mut state = CompositionState::default();
        // Caret after the first character (3 UTF-8 bytes) of "あい".
        assert!(state.start(0, "あい", 3));

        let first = state.candidate_rect(100.0, 200.0, 18.0, 24.0, 10.0);
        assert!((first.x - 110.0).abs() < f64::EPSILON, "x={}", first.x);
        assert!((first.y - 218.0).abs() < f64::EPSILON, "y={}", first.y);
        assert!((first.width - MIN_RECT_EXTENT).abs() < f64::EPSILON);
        assert!((first.height - 24.0).abs() < f64::EPSILON);

        // Moving the caret one character right moves the candidate one advance
        // right while the vertical anchor stays below the caret.
        assert!(state.update("あいう", 6));
        let moved = state.candidate_rect(100.0, 200.0, 18.0, 24.0, 10.0);
        assert!((moved.x - 120.0).abs() < f64::EPSILON, "x={}", moved.x);
        assert!((moved.y - first.y).abs() < f64::EPSILON);
        assert!(moved.x > first.x);

        // Free-function path from explicit caret geometry agrees.
        let direct = candidate_rect(
            CaretGeometry {
                x: moved.x,
                y: 200.0,
                width: 1.5,
                height: 18.0,
            },
            24.0,
        );
        assert_eq!(direct.x, moved.x);
        assert!((direct.y - 218.0).abs() < f64::EPSILON);
        assert!((direct.width - 1.5).abs() < f64::EPSILON);
    }

    #[test]
    fn pin_geometry_helpers_are_finite_safe() {
        let rect = candidate_rect(
            CaretGeometry {
                x: f64::NAN,
                y: f64::INFINITY,
                width: f64::NAN,
                height: -3.0,
            },
            f64::NAN,
        );
        assert!(rect.x.is_finite() && rect.y.is_finite());
        assert!(rect.width.is_finite() && rect.height.is_finite());
        assert!(rect.width >= MIN_RECT_EXTENT && rect.height >= MIN_RECT_EXTENT);

        let x = caret_x(f64::NAN, "あい", usize::MAX, f64::NAN);
        assert!(x.is_finite());

        // Out-of-range / mid-codepoint byte offsets are clamped, never panic.
        assert_eq!(clamp_byte_boundary("あい", 0), 0);
        assert_eq!(clamp_byte_boundary("あい", 1), 0);
        assert_eq!(clamp_byte_boundary("あい", 4), 3);
        assert_eq!(clamp_byte_boundary("あい", usize::MAX), 6);
    }

    #[test]
    fn pin_cancel_and_idle_end_do_not_commit() {
        let mut state = CompositionState::default();
        assert!(state.end(None).is_none());
        assert!(!state.cancel());

        assert!(state.start(0, "途中", 6));
        assert!(state.cancel());
        assert!(!state.is_composing());
        assert_eq!(state.preedit_text(), None);
        assert!(state.end(None).is_none());
    }

    #[test]
    fn pin_empty_commit_and_direct_insert() {
        let mut state = CompositionState::default();
        let mut field = BoundTextField::new("abc", 3);
        assert!(state.start(3, "xyz", 6));
        // A compositionend with empty data removes the preedit range.
        let commit = state.end(Some("")).expect("empty data still commits");
        assert_eq!(commit.text, "");
        assert_eq!(commit.replace_len, 3);
        assert_eq!(commit.caret, 3);
        field.apply_commit(&commit);
        assert_eq!(field.text, "abc");

        // Paste without a composition inserts directly at the caret.
        field.insert("日本");
        assert_eq!(field.text, "abc日本");
        assert_eq!(field.caret, 9);
    }

    #[test]
    fn pin_utf16_boundary_helpers_handle_surrogate_pairs_safely() {
        let sample = "a😀b";
        assert_eq!(utf16_to_utf8_boundary(sample, 0), 0);
        assert_eq!(utf16_to_utf8_boundary(sample, 1), 1);
        // Offset 2 falls inside the emoji surrogate pair -> snap to char start.
        assert_eq!(utf16_to_utf8_boundary(sample, 2), 1);
        assert_eq!(utf16_to_utf8_boundary(sample, 3), 5);
        assert_eq!(utf16_to_utf8_boundary(sample, 99), sample.len());

        assert_eq!(utf8_to_utf16_offset(sample, 0), 0);
        assert_eq!(utf8_to_utf16_offset(sample, 1), 1);
        assert_eq!(utf8_to_utf16_offset(sample, 2), 1);
        assert_eq!(utf8_to_utf16_offset(sample, 5), 3);
        assert_eq!(utf8_to_utf16_offset(sample, 6), 4);
    }

    #[test]
    fn multi_segment_cjk_composition_and_combining_marks_track_grapheme_carets() {
        // Multi-segment Japanese conversion: "にほん" -> "にほんご" -> "日本語"
        // -> "日本語の" -> "日本語の確認", with mid-composition cursor movement.
        let mut state = CompositionState::default();
        assert!(state.start(0, "にほん", 9));
        assert!(state.update("にほんご", 12));
        assert!(state.update("日本語", 9));
        assert!(state.update("日本語の", 12));
        assert!(state.update("日本語の確認", 18));
        assert_eq!(state.preedit_text(), Some("日本語の確認"));
        // Caret at the very end is 6 graphemes to the right of the origin.
        assert!((state.caret_x(10.0, 8.0) - 58.0).abs() < 1e-9);
        // Moving the cursor back between "日本語" and "の" is 3 graphemes.
        assert!(state.update("日本語の確認", 9));
        assert!((state.caret_x(10.0, 8.0) - 34.0).abs() < 1e-9);
        let commit = state.end(Some("日本語の確認")).expect("commit");
        assert_eq!(commit.text, "日本語の確認");
        assert_eq!(commit.caret, 18);

        // Combining marks stay attached to their base: "e" + U+0301 is one
        // grapheme, so the caret after it advances by one cell, not two.
        let combining = "e\u{301}x";
        assert_eq!(combining.chars().count(), 3);
        assert_eq!(clamp_grapheme_boundary(combining, 1), 0);
        assert_eq!(clamp_grapheme_boundary(combining, 2), 0);
        assert_eq!(clamp_grapheme_boundary(combining, 3), 3);
        assert!((caret_x(0.0, combining, 3, 9.0) - 9.0).abs() < 1e-9);
        assert!((caret_x(0.0, combining, combining.len(), 9.0) - 18.0).abs() < 1e-9);

        // ZWJ emoji family and skin-tone modifier are single grapheme cells.
        let family = "👨\u{200d}👩\u{200d}👧\u{200d}👦";
        assert_eq!(family.graphemes(true).count(), 1);
        assert!((caret_x(0.0, family, family.len(), 14.0) - 14.0).abs() < 1e-9);
        let thumbs = "👍🏽!";
        assert!((caret_x(0.0, thumbs, 8, 14.0) - 14.0).abs() < 1e-9);
        assert!((caret_x(0.0, thumbs, thumbs.len(), 14.0) - 28.0).abs() < 1e-9);
    }

    #[test]
    fn candidate_window_clamps_and_flips_near_screen_edges() {
        // Right edge: caret sits at the far right of an 800px screen.
        let state = CompositionState::default();
        let right = state.candidate_rect_within(798.0, 200.0, 18.0, 24.0, 10.0, 800.0, 600.0);
        assert!(right.x + right.width <= 800.0 + 1e-9);
        assert!((right.x - 798.0).abs() < 1e-9);
        assert!((right.y - 218.0).abs() < 1e-9);

        // Beyond the right edge clamps to the last screen pixel column.
        let past_right =
            state.candidate_rect_within(1200.0, 200.0, 18.0, 24.0, 10.0, 800.0, 600.0);
        assert!((past_right.x - 799.0).abs() < 1e-9);

        // Bottom edge: the candidate flips above the caret instead of hanging
        // off-screen.
        let bottom = state.candidate_rect_within(100.0, 590.0, 18.0, 24.0, 10.0, 800.0, 600.0);
        assert!((bottom.y - (590.0 - 24.0)).abs() < 1e-9);
        assert!(bottom.y + bottom.height <= 600.0 + 1e-9);

        // Negative origin clamps horizontally to the left edge and stays
        // below the (off-screen) caret line.
        let top_left = state.candidate_rect_within(-40.0, -10.0, 18.0, 24.0, 10.0, 800.0, 600.0);
        assert_eq!((top_left.x, top_left.y), (0.0, 8.0));

        // Degenerate / non-finite screen bounds still produce finite output.
        let degenerate = candidate_rect_within(
            CaretGeometry {
                x: f64::NAN,
                y: f64::INFINITY,
                width: 1.0,
                height: f64::NAN,
            },
            24.0,
            f64::NAN,
            f64::INFINITY,
        );
        assert!(degenerate.x.is_finite() && degenerate.y.is_finite());
        assert!(degenerate.width >= MIN_RECT_EXTENT && degenerate.height >= MIN_RECT_EXTENT);
    }
}
