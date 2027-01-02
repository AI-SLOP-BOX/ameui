use super::*;
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn line_end_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    let (_, start) = line_at_byte(value, index);
    let end = start
        + value[start..]
            .find('\n')
            .unwrap_or(value.len().saturating_sub(start));
    if end == index && value[index..].starts_with('\n') {
        let next_start = index + 1;
        next_start
            + value[next_start..]
                .find('\n')
                .unwrap_or(value.len().saturating_sub(next_start))
    } else {
        end
    }
}

pub(super) fn vertical_line_target(value: &str, cursor: usize, down: bool) -> usize {
    let cursor = clamp_boundary(value, cursor);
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

/// Word-movement class for one grapheme:
/// - `Separator` — anything that delimits a word (whitespace, punctuation, control codes);
/// - `Cjk` — every Han/Hiragana/Katakana/Hangul codepoint (each is its own word unit;
///   these scripts do not use whitespace for separation, so pinning one grapheme per
///   step is the correct Japanese/Chinese/Korean editing behavior);
/// - `Alphabetic` — letters, digits and `_` (these form maximal runs).
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordClass {
    Separator,
    Cjk,
    Alphabetic,
}

fn classify_grapheme(grapheme: &str) -> WordClass {
    // A grapheme cluster owns its base character plus any combining marks,
    // variation selectors, or joiners. Classification must follow the base:
    // checking every scalar would turn decomposed text such as "e\u{301}"
    // or "か\u{3099}" into a separator and make word movement stall.
    let Some(base) = grapheme.chars().next() else {
        return WordClass::Separator;
    };
    if matches!(
        base.script(),
        Script::Han | Script::Hiragana | Script::Katakana | Script::Hangul
    ) {
        WordClass::Cjk
    } else if base.is_alphanumeric() || base == '_' {
        WordClass::Alphabetic
    } else {
        WordClass::Separator
    }
}

pub(super) fn is_word_grapheme(grapheme: &str) -> bool {
    matches!(
        classify_grapheme(grapheme),
        WordClass::Cjk | WordClass::Alphabetic
    )
}

pub(super) fn previous_word_boundary(value: &str, index: usize) -> usize {
    let mut cursor = clamp_boundary(value, index);
    // Phase 1: skip separators backwards.
    while cursor > 0 {
        let previous = previous_boundary(value, cursor);
        if classify_grapheme(&value[previous..cursor]) == WordClass::Separator {
            cursor = previous;
        } else {
            break;
        }
    }
    if cursor == 0 {
        return 0;
    }
    let previous = previous_boundary(value, cursor);
    // Phase 2: if the grapheme to the left is CJK, move one unit only;
    // otherwise consume the whole alphabetic run. Termination at the start
    // of an Alphabetic run is caught by the `cursor == 0` case above.
    if classify_grapheme(&value[previous..cursor]) == WordClass::Cjk {
        return previous;
    }
    while cursor > 0 {
        let previous = previous_boundary(value, cursor);
        if classify_grapheme(&value[previous..cursor]) == WordClass::Alphabetic {
            cursor = previous;
        } else {
            break;
        }
    }
    cursor
}

pub(super) fn next_word_boundary(value: &str, index: usize) -> usize {
    let mut cursor = clamp_boundary(value, index);
    // Phase 1: skip separators forwards.
    while cursor < value.len() {
        let next = next_boundary(value, cursor);
        if classify_grapheme(&value[cursor..next]) == WordClass::Separator {
            cursor = next;
        } else {
            break;
        }
    }
    if cursor >= value.len() {
        return value.len();
    }
    let next = next_boundary(value, cursor);
    // Phase 2: CJK atoms are single graphemes; alphabetic runs consume
    // until a non-alphabetic boundary (script seam or separator).
    if classify_grapheme(&value[cursor..next]) == WordClass::Cjk {
        return next;
    }
    while cursor < value.len() {
        let next = next_boundary(value, cursor);
        if classify_grapheme(&value[cursor..next]) == WordClass::Alphabetic {
            cursor = next;
        } else {
            break;
        }
    }
    cursor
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
    let content_width = if content_width.is_finite() {
        content_width.max(1.0)
    } else {
        1.0
    };
    let text_width = if text_width.is_finite() {
        text_width.max(0.0)
    } else {
        0.0
    };
    let maximum = (text_width - content_width).max(0.0);
    let (lo, hi) = if rtl { (-maximum, 0.0) } else { (0.0, maximum) };
    let current = if current.is_finite() { current } else { 0.0 };
    let mut scroll = current.clamp(lo, hi);
    if keep_caret_visible && caret_x.is_finite() {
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
/// order, which Parley handles internally.
pub(super) fn paragraph_level_is_rtl(text: &str) -> bool {
    unicode_bidi::InitialInfo::new(text, None)
        .paragraphs
        .first()
        .is_some_and(|paragraph| paragraph.level.is_rtl())
}

#[cfg(test)]
mod scroll_nan_tests {
    use super::visible_text_scroll_dir;

    #[test]
    fn non_finite_scroll_inputs_fail_closed_to_zero() {
        assert_eq!(
            visible_text_scroll_dir(f32::NAN, 0.0, 10.0, 5.0, false, false),
            0.0
        );
        assert_eq!(
            visible_text_scroll_dir(f32::INFINITY, 0.0, 10.0, 5.0, false, false),
            0.0
        );
        let scrolled = visible_text_scroll_dir(0.0, f32::NAN, f32::NAN, f32::NAN, true, false);
        assert!(scrolled.is_finite());
    }
}
