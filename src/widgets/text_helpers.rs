use super::*;
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn line_end_boundary(value: &str, index: usize) -> usize {
    let (_, start) = line_at_byte(value, index);
    start
        + value[start..]
            .find('\n')
            .unwrap_or(value.len().saturating_sub(start))
}

pub(super) fn text_cursor(value: &str, index: usize) -> Cursor {
    let index = clamp_boundary(value, index);
    let (line, line_start) = line_at_byte(value, index);
    Cursor::new(line, index.saturating_sub(line_start))
}

pub(super) fn text_cursor_with_affinity(
    value: &str,
    index: usize,
    affinity: cosmic_text::Affinity,
) -> Cursor {
    let mut cursor = text_cursor(value, index);
    cursor.affinity = affinity;
    cursor
}

pub(super) fn vertical_line_target(value: &str, cursor: usize, down: bool) -> usize {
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

pub(super) fn clamp_boundary(value: &str, index: usize) -> usize {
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

pub(super) fn mask_password_value(value: &str) -> String {
    // Count graphemes rather than bytes so combining marks and emoji each
    // reveal only one mask glyph and never leak their original shape.
    "•".repeat(value.graphemes(true).count())
}

pub(super) fn previous_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    value[..index]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(index, _)| index)
}

pub(super) fn next_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    value[index..]
        .graphemes(true)
        .next()
        .map_or(value.len(), |grapheme| index + grapheme.len())
}

pub(super) fn previous_word_boundary(value: &str, index: usize) -> usize {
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

pub(super) fn next_word_boundary(value: &str, index: usize) -> usize {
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

pub(super) fn is_word_grapheme(grapheme: &str) -> bool {
    grapheme
        .chars()
        .any(|character| character.is_alphanumeric() || character == '_')
}

pub(super) fn compose_preedit(value: &str, editor: &TextEditorState) -> (String, usize) {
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

/// Test-only shim retaining the pre-BiDi assertion points in unit tests.
/// Production callers use `visible_text_scroll_dir` directly.
#[cfg(test)]
pub(super) fn visible_text_scroll(
    current: f32,
    caret_x: f32,
    text_width: f32,
    content_width: f32,
    keep_caret_visible: bool,
) -> f32 {
    visible_text_scroll_dir(
        current,
        caret_x,
        text_width,
        content_width,
        keep_caret_visible,
        false,
    )
}

/// RTL-aware variant of the LTR scroll window used by single-line fields.
/// For LTR/mixed-LTR paragraphs the behaviour is byte-identical to the
/// pre-BiDi implementation; pure RTL paragraphs scroll into negative offsets
/// (the scrollable range is `[-maximum, 0.0]`) and the paint origin shifts
/// right when the caret leaves the right-aligned window. One uniform
/// `- horizontal_scroll` paint convention serves both cases.
pub(super) fn visible_text_scroll_dir(
    current: f32,
    caret_x: f32,
    text_width: f32,
    content_width: f32,
    keep_caret_visible: bool,
    rtl: bool,
) -> f32 {
    let content_width = content_width.max(1.0);
    let maximum = (text_width - content_width).max(0.0);
    let (lo, hi) = if rtl { (-maximum, 0.0) } else { (0.0, maximum) };
    let mut scroll = current.clamp(lo, hi);
    if keep_caret_visible {
        if caret_x < scroll {
            scroll = caret_x;
        } else if caret_x > scroll + content_width {
            scroll = caret_x - content_width;
        }
    }
    scroll.clamp(lo, hi)
}

/// Paragraph-level direction for a single-line field: true when the first
/// strong-directional character (or default paragraph level) is RTL. Used
/// to pick the negative scroll range for RTL paragraphs — not for glyph
/// order, which cosmic-text handles internally.
pub(super) fn paragraph_level_is_rtl(text: &str) -> bool {
    unicode_bidi::InitialInfo::new(text, None)
        .paragraphs
        .first()
        .is_some_and(|paragraph| paragraph.level.is_rtl())
}
