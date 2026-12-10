//! REQ-688: touch long-press word selection and selection handle geometry.
#![allow(dead_code)]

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

/// Computes the `(start, end)` UTF-8 byte range of the word surrounding
/// `byte_offset` for touch long-press selection.
pub fn word_range_at(text: &str, byte_offset: usize) -> (usize, usize) {
    if text.is_empty() {
        return (0, 0);
    }
    let mut idx = byte_offset.min(text.len());
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    if idx == text.len() && idx > 0 {
        idx = text[..idx].char_indices().next_back().map_or(0, |(i, _)| i);
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let Some(ch) = text[idx..].chars().next() else {
        return (idx, idx);
    };
    if !is_word(ch) {
        return (idx, idx + ch.len_utf8());
    }
    let start = text[..idx]
        .char_indices()
        .rev()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(idx, |(i, _)| i);
    let end = text[idx..]
        .char_indices()
        .take_while(|(_, c)| is_word(*c))
        .last()
        .map_or(idx + ch.len_utf8(), |(i, c)| idx + i + c.len_utf8());
    (start, end)
}

/// Updates a `(start, end)` selection when dragging either handle to `target_byte`,
/// preventing the two handles from crossing past a non-empty selection.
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
}
