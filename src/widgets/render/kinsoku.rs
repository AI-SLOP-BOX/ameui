//! Japanese kin-soku line breaking (REQ-416).
//!
//! Closing brackets and sentence punctuation may not start a wrapped line.
//! cosmic-text breaks with UAX #14 (unicode-linebreak), which happily puts
//! `。` or `」` at the head of a line; inserting a zero-width U+2060 WORD
//! JOINER before each prohibited character glues it to its predecessor without
//! changing the visible text. Split out of `render/text.rs` so that file stays
//! inside the 800-line budget.

use std::borrow::Cow;

/// Japanese prohibited line-start characters (kin-soku): closing brackets
/// and punctuation may not begin a wrapped line (REQ-416).
pub(crate) const KINSOKU_NO_LINE_START: &str = "、。，．：；？！）］｝〉》」』】〕";

/// Inserts a U+2060 WORD JOINER before each prohibited line-start character
/// so UAX #14 line breaking (unicode-linebreak, used by cosmic-text) cannot
/// place it at the start of a wrapped line. The joiner is zero-width and does
/// not affect rendering.
pub(crate) fn kinsoku_bind(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|c| KINSOKU_NO_LINE_START.contains(c)) {
        return Cow::Borrowed(text);
    }
    const WORD_JOINER: char = '\u{2060}';
    let mut out = String::with_capacity(text.len() + 8);
    let mut previous = None;
    for c in text.chars() {
        if KINSOKU_NO_LINE_START.contains(c) && previous != Some(WORD_JOINER) {
            out.push(WORD_JOINER);
        }
        out.push(c);
        previous = Some(c);
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_borrowed_unchanged() {
        assert!(matches!(kinsoku_bind("plain latin"), Cow::Borrowed(_)));
    }

    #[test]
    fn prohibited_line_starts_get_one_joiner_each() {
        let bound = kinsoku_bind("終わり。次」");
        assert!(bound.contains("\u{2060}。"));
        assert!(bound.contains("\u{2060}」"));
        // Idempotent: an already-bound string is not double-joined.
        let twice = kinsoku_bind(&bound);
        assert_eq!(twice.matches('\u{2060}').count(), 2);
    }
}
