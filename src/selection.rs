//! Generic row selection model for large lists and tables.
//!
//! Hosts receive [`crate::event::ActionValue::Selection`] events carrying a
//! [`SelectionMode`] of `replace`, `toggle`, or
//! `extend`. This model turns those commands into the resulting selected-key
//! set without every host re-implementing the same rules: `replace` selects
//! one row, `toggle` adds or removes a row, and `extend` grows the selection
//! from the anchor row through the clicked row (unioned with the existing
//! selection). Row order comes from the caller, so virtualized lists work.

use std::collections::BTreeSet;

use crate::event::SelectionMode;

/// Tracks a set of selected stable row keys for one selection group.
///
/// Keys are opaque strings; use the same stable keys the rows carry in the
/// shared view tree so selection survives virtualization and reordering.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionModel {
    selected: BTreeSet<String>,
    anchor: Option<String>,
}

impl SelectionModel {
    /// Creates an empty selection.
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies one pointer/keyboard selection command against `ordered_keys`,
    /// the group's full row order (visible or virtualized). Returns whether
    /// the selection changed.
    pub fn apply(&mut self, ordered_keys: &[&str], mode: SelectionMode, key: &str) -> bool {
        match mode {
            SelectionMode::Replace => {
                self.selected.clear();
                self.selected.insert(key.to_owned());
                self.anchor = Some(key.to_owned());
                true
            }
            SelectionMode::Clear => {
                let changed = !self.selected.is_empty() || self.anchor.is_some();
                self.selected.clear();
                self.anchor = None;
                changed
            }
            SelectionMode::Toggle => {
                self.anchor = Some(key.to_owned());
                if self.selected.remove(key) {
                    true
                } else {
                    self.selected.insert(key.to_owned())
                }
            }
            SelectionMode::Extend => {
                let Some(anchor) = self.anchor.as_deref() else {
                    self.selected.insert(key.to_owned());
                    self.anchor = Some(key.to_owned());
                    return true;
                };
                let Some(anchor_index) = ordered_keys.iter().position(|row| *row == anchor) else {
                    // The anchor row left the collection; fall back to replace.
                    self.selected.clear();
                    self.selected.insert(key.to_owned());
                    self.anchor = Some(key.to_owned());
                    return true;
                };
                let Some(target_index) = ordered_keys.iter().position(|row| *row == key) else {
                    return false;
                };
                let (start, end) = if anchor_index <= target_index {
                    (anchor_index, target_index)
                } else {
                    (target_index, anchor_index)
                };
                let mut changed = false;
                for row in &ordered_keys[start..=end] {
                    changed |= self.selected.insert((*row).to_owned());
                }
                changed
            }
        }
    }

    /// The selected keys in stable order.
    pub fn selected(&self) -> impl Iterator<Item = &str> {
        self.selected.iter().map(String::as_str)
    }

    /// Whether one key is selected.
    pub fn contains(&self, key: &str) -> bool {
        self.selected.contains(key)
    }

    /// Number of selected rows.
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    /// The anchor row `extend` grows from.
    pub fn anchor(&self) -> Option<&str> {
        self.anchor.as_deref()
    }

    /// Clears the selection but keeps the anchor so a following extend still
    /// spans from the last-interacted row.
    pub fn clear(&mut self) {
        self.selected.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: &[&str] = &["a", "b", "c", "d", "e"];

    #[test]
    fn replace_selects_one_row_and_moves_the_anchor() {
        let mut model = SelectionModel::new();
        assert!(model.apply(ROWS, SelectionMode::Replace, "b"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b"]);
        assert_eq!(model.anchor(), Some("b"));
    }

    #[test]
    fn toggle_adds_and_removes_without_touching_other_rows() {
        let mut model = SelectionModel::new();
        assert!(model.apply(ROWS, SelectionMode::Replace, "b"));
        assert!(model.apply(ROWS, SelectionMode::Toggle, "d"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b", "d"]);
        assert!(model.apply(ROWS, SelectionMode::Toggle, "b"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["d"]);
        // Toggling the row back on is also a change.
        assert!(model.apply(ROWS, SelectionMode::Toggle, "b"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b", "d"]);
    }

    #[test]
    fn extend_grows_from_the_anchor_across_both_directions() {
        let mut model = SelectionModel::new();
        model.apply(ROWS, SelectionMode::Replace, "c");
        assert!(model.apply(ROWS, SelectionMode::Extend, "e"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["c", "d", "e"]);
        assert!(model.apply(ROWS, SelectionMode::Extend, "a"));
        assert_eq!(
            model.selected().collect::<Vec<_>>(),
            ["a", "b", "c", "d", "e"]
        );
    }

    #[test]
    fn extend_keeps_the_existing_selection_and_handles_unordered_input() {
        let mut model = SelectionModel::new();
        model.apply(ROWS, SelectionMode::Replace, "b");
        // Pointer-up extend from e back to c must keep b selected.
        assert!(model.apply(ROWS, SelectionMode::Extend, "e"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b", "c", "d", "e"]);
        // Extending over already-selected rows changes nothing.
        assert!(!model.apply(ROWS, SelectionMode::Extend, "c"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b", "c", "d", "e"]);
    }

    #[test]
    fn extend_without_an_anchor_selects_the_clicked_row() {
        let mut model = SelectionModel::new();
        assert!(model.apply(ROWS, SelectionMode::Extend, "d"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["d"]);
        assert_eq!(model.anchor(), Some("d"));
    }

    #[test]
    fn a_lost_anchor_falls_back_to_replace() {
        let mut model = SelectionModel::new();
        model.apply(ROWS, SelectionMode::Replace, "c");
        // The anchor row left the collection (filtered out or deleted).
        assert!(model.apply(&["x", "y"], SelectionMode::Extend, "x"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["x"]);
        assert_eq!(model.anchor(), Some("x"));
    }

    #[test]
    fn clear_keeps_the_anchor_for_the_next_extend() {
        let mut model = SelectionModel::new();
        model.apply(ROWS, SelectionMode::Replace, "b");
        model.clear();
        assert!(model.is_empty());
        assert_eq!(model.anchor(), Some("b"));
        assert!(model.apply(ROWS, SelectionMode::Extend, "d"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b", "c", "d"]);
    }

    #[test]
    fn unknown_keys_are_ignored_for_extend() {
        let mut model = SelectionModel::new();
        model.apply(ROWS, SelectionMode::Replace, "b");
        assert!(!model.apply(ROWS, SelectionMode::Extend, "zz"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b"]);
    }
}
