//! REQ-688: touch long-press word selection and selection handle geometry.
#![allow(dead_code)]

use unicode_segmentation::UnicodeSegmentation;

/// Which touch selection handle is currently being dragged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchSelectionHandle {
    Start,
    End,
}

/// Logical-pixel anchor positions for start/end touch selection handles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchHandleGeometry {
    pub start_xy: [f32; 2],
    pub end_xy: [f32; 2],
    pub hit_radius: f32,
}

impl TouchHandleGeometry {
    pub fn hit_test(&self, x: f32, y: f32) -> Option<TouchSelectionHandle> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let r2 = self.hit_radius.max(8.0).powi(2);
        let d_start = (x - self.start_xy[0]).powi(2) + (y - self.start_xy[1]).powi(2);
        let d_end = (x - self.end_xy[0]).powi(2) + (y - self.end_xy[1]).powi(2);
        if d_start <= r2 && d_start <= d_end {
            Some(TouchSelectionHandle::Start)
        } else if d_end <= r2 {
            Some(TouchSelectionHandle::End)
        } else {
            None
        }
    }
}

/// Snaps `byte_offset` down to the nearest valid extended grapheme cluster
/// boundary in `text` (always a valid UTF-8 char boundary).
pub fn snap_to_grapheme_boundary(text: &str, byte_offset: usize) -> usize {
    let clamped = byte_offset.min(text.len());
    if clamped == text.len() {
        return text.len();
    }
    text.grapheme_indices(true)
        .map(|(i, _)| i)
        .take_while(|&i| i <= clamped)
        .last()
        .unwrap_or(0)
}

/// Computes the `(start, end)` UTF-8 grapheme-aligned byte range of the word
/// (or grapheme cluster for punctuation/emoji/whitespace) surrounding
/// `byte_offset` for touch long-press selection.
pub fn word_range_at(text: &str, byte_offset: usize) -> (usize, usize) {
    if text.is_empty() {
        return (0, 0);
    }
    let mut idx = snap_to_grapheme_boundary(text, byte_offset);
    if idx == text.len() && idx > 0 {
        idx = text
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i);
    }
    // Find the containing grapheme cluster so combining marks, ZWJ emojis, and
    // regional indicator flags are never split.
    let (g_start, g_end) = text
        .grapheme_indices(true)
        .find(|(i, g)| idx >= *i && idx < *i + g.len())
        .map_or((idx, text.len()), |(i, g)| (i, i + g.len()));
    let grapheme = &text[g_start..g_end];
    let is_word_grapheme = grapheme.chars().any(|c| c.is_alphanumeric() || c == '_');
    if !is_word_grapheme {
        return (g_start, g_end);
    }

    // Use Unicode word boundaries, then expand to enclosing grapheme clusters
    // if a word boundary ever splits a combining mark or ZWJ sequence.
    let (w_start, w_end) = text
        .split_word_bound_indices()
        .find(|(i, w)| g_start >= *i && g_start < *i + w.len())
        .map_or((g_start, g_end), |(i, w)| (i, i + w.len()));
    let start = snap_to_grapheme_boundary(text, w_start);
    let end = text
        .grapheme_indices(true)
        .map(|(i, g)| i + g.len())
        .find(|&e| e >= w_end)
        .unwrap_or(text.len());
    (start, end)
}

/// Updates a `(start, end)` selection when dragging either handle to `target_byte`,
/// preventing the two handles from crossing past a non-empty selection.
///
/// Prefer [`drag_selection_handle_in_text`] when the text buffer is available
/// so multi-byte UTF-8 and grapheme boundaries are enforced.
pub fn drag_selection_handle(
    handle: TouchSelectionHandle,
    current: (usize, usize),
    target_byte: usize,
    text_len: usize,
) -> (usize, usize) {
    let target = target_byte.min(text_len);
    match handle {
        TouchSelectionHandle::Start => (target.min(current.1), current.1),
        TouchSelectionHandle::End => (current.0, target.max(current.0)),
    }
}

/// Grapheme-boundary-safe variant of [`drag_selection_handle`]. Never returns
/// an invalid UTF-8 byte boundary or splits a combining/ZWJ grapheme cluster.
pub fn drag_selection_handle_in_text(
    text: &str,
    handle: TouchSelectionHandle,
    current: (usize, usize),
    target_byte: usize,
) -> (usize, usize) {
    let cur_start = snap_to_grapheme_boundary(text, current.0);
    let cur_end = snap_to_grapheme_boundary(text, current.1).max(cur_start);
    let target = snap_to_grapheme_boundary(text, target_byte);
    match handle {
        TouchSelectionHandle::Start => (target.min(cur_end), cur_end),
        TouchSelectionHandle::End => (cur_start, target.max(cur_start)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_long_press_selects_word_and_handles_drag_without_crossing() {
        let text = "hello world_2 test";
        let (s, e) = word_range_at(text, 8);
        assert_eq!(&text[s..e], "world_2");

        let handles = TouchHandleGeometry {
            start_xy: [40.0, 24.0],
            end_xy: [100.0, 24.0],
            hit_radius: 14.0,
        };
        assert_eq!(
            handles.hit_test(42.0, 26.0),
            Some(TouchSelectionHandle::Start)
        );
        assert_eq!(
            handles.hit_test(98.0, 22.0),
            Some(TouchSelectionHandle::End)
        );
        assert_eq!(handles.hit_test(200.0, 24.0), None);

        assert_eq!(
            drag_selection_handle(TouchSelectionHandle::Start, (s, e), 15, text.len()),
            (e, e)
        );
        assert_eq!(
            drag_selection_handle(TouchSelectionHandle::End, (s, e), 2, text.len()),
            (s, s)
        );
    }

    #[test]
    fn word_range_and_handle_drag_preserve_grapheme_and_utf8_boundaries() {
        let text = "e\u{301} 👩\u{200d}💻 🇯🇵";
        let (s0, e0) = word_range_at(text, 0);
        assert_eq!(&text[s0..e0], "e\u{301}");

        // Byte 4 is inside the ZWJ emoji sequence; must select the entire emoji.
        let (se, ee) = word_range_at(text, 4);
        assert_eq!(&text[se..ee], "👩\u{200d}💻");
        assert!(text.is_char_boundary(se) && text.is_char_boundary(ee));

        // Regional indicator flag must stay intact.
        let flag_start = text.find('🇯').expect("flag present");
        let (sf, ef) = word_range_at(text, flag_start);
        assert_eq!(&text[sf..ef], "🇯🇵");

        // Multi-byte Japanese text: invalid interior byte index snaps safely.
        let jp = "日";
        assert_eq!(
            drag_selection_handle_in_text(jp, TouchSelectionHandle::Start, (0, jp.len()), 1),
            (0, jp.len())
        );
        assert_eq!(
            drag_selection_handle_in_text(jp, TouchSelectionHandle::End, (0, jp.len()), 2),
            (0, 0)
        );
    }
}
