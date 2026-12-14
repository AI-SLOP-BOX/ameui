//! Pure word-token matching for REQ-360 fluid reflow.
//!
//! When a text layout is re-wrapped at a new width, the token sequence is
//! usually unchanged even though every token's `(x, y)` moves. This module
//! pairs tokens between the old and new layouts by a stable identity key —
//! the token string plus its ordinal among occurrences of that same string —
//! and reports which new tokens were inserted and which old tokens vanished.
//!
//! This is the algorithm/policy slice only. Wiring the result into paint-time
//! interpolation (and driving it at 120 Hz) is still pending, so the helpers
//! below are currently consumed only by the unit tests in this module.
#![allow(dead_code)] // paint interpolation wiring pending; only tests consume these today

use std::collections::{HashMap, VecDeque};

/// One wrapped word and the rectangle it occupied in a layout frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TokenRect {
    pub token: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl TokenRect {
    /// Converts this token's layout bounds into [`vello::kurbo::Rect`].
    pub fn to_kurbo(&self) -> vello::kurbo::Rect {
        let x0 = f64::from(self.x);
        let y0 = f64::from(self.y);
        vello::kurbo::Rect::new(
            x0,
            y0,
            x0 + f64::from(self.width),
            y0 + f64::from(self.height),
        )
    }
}

impl From<&TokenRect> for vello::kurbo::Rect {
    fn from(rect: &TokenRect) -> Self {
        rect.to_kurbo()
    }
}

/// Result of pairing two wrapped layouts.
///
/// `matched` holds `(old_index, new_index)` pairs in **new layout order**.
/// `inserted` and `removed` are ascending indices into `new` and `old`
/// respectively; they are never included in `matched`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ReflowMatch {
    pub matched: Vec<(usize, usize)>,
    pub inserted: Vec<usize>,
    pub removed: Vec<usize>,
}

/// Match `old` and `new` token streams by `(token string, ordinal)`.
///
/// Each distinct string gets a FIFO queue of its old indices in traversal
/// order. Walking `new` front-to-back and popping that queue pairs the k-th
/// occurrence in `new` with the k-th occurrence in `old`, which is exactly the
/// `(token, ordinal)` identity key. A new token with no remaining old
/// occurrence is an insertion; any old occurrence never popped is a removal.
///
/// Positions (`x`/`y`/`width`/`height`) are deliberately ignored: re-wrapping
/// moves every rectangle, so geometry is not a stable identity.
pub(crate) fn match_reflow_tokens(old: &[TokenRect], new: &[TokenRect]) -> ReflowMatch {
    // Per-token FIFO queues of old indices. Pushing in traversal order makes
    // the front of each queue the current ordinal for that token string.
    let mut old_by_token: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (index, rect) in old.iter().enumerate() {
        old_by_token
            .entry(rect.token.as_str())
            .or_default()
            .push_back(index);
    }

    let mut matched = Vec::new();
    let mut inserted = Vec::new();
    let mut matched_old = vec![false; old.len()];

    for (new_index, rect) in new.iter().enumerate() {
        let old_index = old_by_token
            .get_mut(rect.token.as_str())
            .and_then(VecDeque::pop_front);
        match old_index {
            Some(old_index) => {
                matched_old[old_index] = true;
                matched.push((old_index, new_index));
            }
            None => inserted.push(new_index),
        }
    }

    // Unpopped old indices are removals; emit them in old traversal order.
    let removed = (0..old.len())
        .filter(|&index| !matched_old[index])
        .collect();

    ReflowMatch {
        matched,
        inserted,
        removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a frame from wrapped lines. `x` is the column position within a
    /// line and `y` the line's baseline, so two frames with different wraps
    /// give the same words different positions.
    fn frame(lines: &[&[&str]]) -> Vec<TokenRect> {
        let mut rects = Vec::new();
        for (row, words) in lines.iter().enumerate() {
            for (column, word) in words.iter().enumerate() {
                rects.push(TokenRect {
                    token: (*word).to_owned(),
                    x: column as f32 * 48.0,
                    y: row as f32 * 24.0,
                    width: word.len() as f32 * 8.0,
                    height: 18.0,
                });
            }
        }
        rects
    }

    fn tokens(rects: &[TokenRect]) -> Vec<&str> {
        rects.iter().map(|rect| rect.token.as_str()).collect()
    }

    /// PIN (REQ-360): re-wrapping changes `(x, y)` for most words but keeps the
    /// token sequence. All words must match by string/ordinal, with no
    /// insertions or removals. Matching by geometry (or by index after any
    /// reordering) would lose these pairs.
    #[test]
    fn reflow_matches_stable_words_across_width_change() {
        // 200px wrap: three words on the first line, two on the second.
        let old = frame(&[&["the", "quick", "brown"], &["fox", "jumps"]]);
        // 120px wrap: the very same words at four different positions.
        let new = frame(&[&["the"], &["quick", "brown"], &["fox"], &["jumps"]]);

        assert_eq!(tokens(&old), tokens(&new));
        assert_ne!(
            old.iter().map(|r| (r.x, r.y)).collect::<Vec<_>>(),
            new.iter().map(|r| (r.x, r.y)).collect::<Vec<_>>(),
            "the pin is only meaningful if re-wrapping actually moved tokens"
        );

        let result = match_reflow_tokens(&old, &new);
        assert_eq!(result.matched, vec![(0, 0), (1, 1), (2, 2), (3, 3), (4, 4)]);
        for &(old_index, new_index) in &result.matched {
            assert_eq!(old[old_index].token, new[new_index].token);
        }
        assert!(result.inserted.is_empty());
        assert!(result.removed.is_empty());
    }

    /// PIN (REQ-360): a deletion plus an insertion shifts every later token to
    /// a different index. An index-only matcher would pair `beta` with `gamma`
    /// and `gamma` with `delta`, reporting no insert/remove at all.
    #[test]
    fn reflow_marks_inserted_and_removed_tokens() {
        let old = frame(&[&["alpha", "beta", "gamma"]]);
        let new = frame(&[&["alpha", "gamma", "delta"]]);

        let result = match_reflow_tokens(&old, &new);
        assert_eq!(
            result
                .matched
                .iter()
                .map(|&(o, n)| (old[o].token.as_str(), new[n].token.as_str()))
                .collect::<Vec<_>>(),
            vec![("alpha", "alpha"), ("gamma", "gamma")]
        );
        assert_eq!(result.matched, vec![(0, 0), (2, 1)]);
        assert_eq!(result.inserted, vec![2]); // new: "delta"
        assert_eq!(result.removed, vec![1]); // old: "beta"
    }

    /// PIN (REQ-360): repeated words are distinguished by occurrence ordinal,
    /// not merely by string. `echo` #1 in `old` must pair with `echo` #1 in
    /// `new` even though a different `echo` sits between them.
    #[test]
    fn reflow_matches_duplicate_tokens_by_ordinal() {
        let old = frame(&[&["echo", "alpha", "echo", "beta", "echo"]]);
        let new = frame(&[&["echo", "echo", "beta", "echo", "zeta"]]);

        let result = match_reflow_tokens(&old, &new);
        // old echo ordinals 0/2/4 -> new echo ordinals 0/1/3 (indices 0/1/3).
        assert_eq!(result.matched, vec![(0, 0), (2, 1), (3, 2), (4, 3)]);
        for &(old_index, new_index) in &result.matched {
            assert_eq!(old[old_index].token, new[new_index].token);
        }
        assert_eq!(result.inserted, vec![4]); // new: "zeta"
        assert_eq!(result.removed, vec![1]); // old: "alpha"

        // Even when a duplicate swaps place with a different word, ordinals
        // decide: the trailing `echo` in `new` is the second old `echo`.
        let old = frame(&[&["echo", "echo", "tail"]]);
        let new = frame(&[&["echo", "tail", "echo"]]);
        let result = match_reflow_tokens(&old, &new);
        assert_eq!(result.matched, vec![(0, 0), (2, 1), (1, 2)]);
        assert!(result.inserted.is_empty());
        assert!(result.removed.is_empty());
    }
}
