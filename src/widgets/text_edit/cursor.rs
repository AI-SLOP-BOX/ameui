//! Grapheme-safe caret, selection, and IME composition helpers.

use super::*;

#[derive(Clone, Copy)]
pub(in crate::widgets) enum TextSelectionUnit {
    Word,
    Line,
}

pub(in crate::widgets) fn word_selection_range(
    value: &str,
    cursor: usize,
) -> std::ops::Range<usize> {
    if value.is_empty() {
        return 0..0;
    }
    let cursor = clamp_boundary(value, cursor);
    let probe = if cursor == value.len() {
        value
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(start, _)| start)
    } else {
        cursor
    };
    let mut fallback = None;
    for (start, segment) in value.split_word_bound_indices() {
        let end = start + segment.len();
        if probe < start || probe >= end {
            continue;
        }
        if segment.chars().any(char::is_alphanumeric) {
            return start..end;
        }
        fallback = Some(start..end);
        break;
    }
    fallback.unwrap_or_else(|| {
        value
            .grapheme_indices(true)
            .find(|(start, grapheme)| probe >= *start && probe < *start + grapheme.len())
            .map_or(probe..probe, |(start, grapheme)| {
                start..start + grapheme.len()
            })
    })
}

pub(in crate::widgets) fn line_selection_range(
    value: &str,
    cursor: usize,
) -> std::ops::Range<usize> {
    let cursor = clamp_boundary(value, cursor);
    let start = value[..cursor].rfind('\n').map_or(0, |index| index + 1);
    let end = value[cursor..]
        .find('\n')
        .map_or(value.len(), |index| cursor + index + 1);
    start..end
}

pub(in crate::widgets) fn selection_range(editor: &TextEditorState, value: &str) -> (usize, usize) {
    let cursor = clamp_boundary(value, editor.cursor);
    let anchor = clamp_boundary(value, editor.anchor);
    (cursor.min(anchor), cursor.max(anchor))
}

pub(in crate::widgets) fn line_at_byte(value: &str, index: usize) -> (usize, usize) {
    let index = clamp_boundary(value, index);
    let line = value[..index].bytes().filter(|byte| *byte == b'\n').count();
    let start = value[..index].rfind('\n').map_or(0, |newline| newline + 1);
    (line, start)
}

pub(in crate::widgets) fn line_end_boundary(value: &str, index: usize) -> usize {
    let (_, start) = line_at_byte(value, index);
    start
        + value[start..]
            .find('\n')
            .unwrap_or(value.len().saturating_sub(start))
}

pub(in crate::widgets) fn text_cursor(value: &str, index: usize) -> Cursor {
    let index = clamp_boundary(value, index);
    let (line, line_start) = line_at_byte(value, index);
    Cursor::new(line, index.saturating_sub(line_start))
}

pub(in crate::widgets) fn text_cursor_with_affinity(
    value: &str,
    index: usize,
    affinity: Affinity,
) -> Cursor {
    let mut cursor = text_cursor(value, index);
    cursor.affinity = affinity;
    cursor
}

pub(in crate::widgets) fn vertical_line_target(value: &str, cursor: usize, down: bool) -> usize {
    let (line, line_start) = line_at_byte(value, cursor);
    let current_column = value[line_start..cursor].grapheme_indices(true).count();
    let target_line = if down {
        line.saturating_add(1)
    } else {
        line.saturating_sub(1)
    };
    let mut target_start = 0;
    for (index, segment) in value.split('\n').enumerate() {
        if index == target_line {
            let target = segment
                .grapheme_indices(true)
                .nth(current_column)
                .map_or(segment.len(), |(offset, _)| offset);
            return target_start + target;
        }
        target_start += segment.len() + 1;
    }
    cursor
}

pub(in crate::widgets) fn clamp_boundary(value: &str, index: usize) -> usize {
    let mut index = index.min(value.len());
    while !value.is_char_boundary(index) {
        index -= 1;
    }
    if index == value.len() {
        return index;
    }
    value
        .grapheme_indices(true)
        .map(|(boundary, _)| boundary)
        .take_while(|boundary| *boundary <= index)
        .last()
        .unwrap_or(0)
}

pub(in crate::widgets) fn previous_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    value[..index]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(index, _)| index)
}

pub(in crate::widgets) fn next_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    value[index..]
        .graphemes(true)
        .next()
        .map_or(value.len(), |grapheme| index + grapheme.len())
}

pub(in crate::widgets) fn previous_word_boundary(value: &str, index: usize) -> usize {
    let mut cursor = clamp_boundary(value, index);
    while cursor > 0 {
        let previous = previous_boundary(value, cursor);
        let grapheme = &value[previous..cursor];
        if grapheme.chars().all(char::is_whitespace) || !is_word_grapheme(grapheme) {
            cursor = previous;
        } else {
            break;
        }
    }
    while cursor > 0 {
        let previous = previous_boundary(value, cursor);
        if is_word_grapheme(&value[previous..cursor]) {
            cursor = previous;
        } else {
            break;
        }
    }
    cursor
}

pub(in crate::widgets) fn next_word_boundary(value: &str, index: usize) -> usize {
    let mut cursor = clamp_boundary(value, index);
    while cursor < value.len() {
        let next = next_boundary(value, cursor);
        if is_word_grapheme(&value[cursor..next]) {
            cursor = next;
        } else {
            break;
        }
    }
    while cursor < value.len() {
        let next = next_boundary(value, cursor);
        if !is_word_grapheme(&value[cursor..next]) {
            cursor = next;
        } else {
            break;
        }
    }
    cursor
}

pub(in crate::widgets) fn is_word_grapheme(grapheme: &str) -> bool {
    grapheme
        .chars()
        .any(|character| character.is_alphanumeric() || character == '_')
}

pub(in crate::widgets) fn compose_preedit(
    value: &str,
    editor: &TextEditorState,
) -> (String, usize) {
    let (start, end) = selection_range(editor, value);
    let cursor_offset = editor
        .preedit_cursor
        .map(|(_, end)| clamp_boundary(&editor.preedit, end))
        .unwrap_or(editor.preedit.len());
    let mut display = String::with_capacity(value.len() + editor.preedit.len());
    display.push_str(&value[..start]);
    display.push_str(&editor.preedit);
    display.push_str(&value[end..]);
    (display, start + cursor_offset)
}

pub(in crate::widgets) fn visible_text_scroll(
    current: f32,
    caret_x: f32,
    text_width: f32,
    content_width: f32,
    keep_caret_visible: bool,
) -> f32 {
    let content_width = content_width.max(1.0);
    let maximum = (text_width - content_width).max(0.0);
    let mut scroll = current.clamp(0.0, maximum);
    if keep_caret_visible {
        if caret_x < scroll {
            scroll = caret_x;
        } else if caret_x > scroll + content_width {
            scroll = caret_x - content_width;
        }
    }
    scroll.clamp(0.0, maximum)
}
