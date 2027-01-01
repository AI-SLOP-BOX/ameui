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

use crate::event::{ActionValue, SelectionMode};

#[path = "selection_reorder.rs"]
pub mod reorder;

pub use reorder::{
    DropTargetZones, Insertion, SelectionSet, apply_shift_range, insertion_for_drop, is_selected,
    shift_range, toggle,
};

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
                let changed = self.selected.len() != 1
                    || !self.selected.contains(key)
                    || self.anchor.as_deref() != Some(key);
                self.selected.clear();
                self.selected.insert(key.to_owned());
                self.anchor = Some(key.to_owned());
                changed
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

    /// Applies a real pointer/keyboard `ActionValue::Selection` to this model.
    /// `ordered_keys` is the group's full row order, including virtualized
    /// rows the host has materialized out of the tree.
    ///
    /// Single-select dispatch (`Replace`) remains the default; `Toggle` and
    /// `Extend` are only produced when Cmd/Ctrl or Shift is held (see
    /// [`crate::event::SelectionMode::for_modifiers`]).
    pub fn apply_action(&mut self, ordered_keys: &[&str], value: &ActionValue) -> bool {
        let ActionValue::Selection {
            key,
            mode,
            anchor_key,
            ..
        } = value
        else {
            return false;
        };
        if *mode == SelectionMode::Extend
            && let Some(anchor) = anchor_key
        {
            self.anchor = Some(anchor.clone());
        }
        self.apply(ordered_keys, *mode, key)
    }

    /// Declarative multi-select Shift range: replaces the selection with the
    /// contiguous `anchor..=current` slice. Backed by the pure helper in
    /// [`reorder::apply_shift_range`].
    pub fn apply_shift_range(
        &mut self,
        ordered_keys: &[&str],
        anchor: &str,
        current: &str,
    ) -> bool {
        let next = reorder::apply_shift_range(&self.selected, ordered_keys, anchor, current);
        let changed = next != self.selected;
        if !ordered_keys.contains(&current) {
            return false;
        }
        self.selected = next;
        self.anchor = Some(if ordered_keys.contains(&anchor) {
            anchor.to_owned()
        } else {
            current.to_owned()
        });
        changed
    }

    /// Cmd/Ctrl toggle, delegating to the pure [`reorder::toggle`] helper.
    pub fn toggle_key(&mut self, key: &str) -> bool {
        self.selected = reorder::toggle(&self.selected, key);
        self.anchor = Some(key.to_owned());
        true
    }

    /// Whether `key` is selected (same rule as [`reorder::is_selected`]).
    pub fn is_selected(&self, key: &str) -> bool {
        reorder::is_selected(&self.selected, key)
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
    fn replace_reports_false_when_selection_is_unchanged() {
        let mut model = SelectionModel::new();
        assert!(model.apply(ROWS, SelectionMode::Replace, "b"));
        assert!(!model.apply(ROWS, SelectionMode::Replace, "b"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b"]);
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

    #[test]
    fn shift_range_keeps_the_range_origin_as_anchor() {
        let mut model = SelectionModel::new();
        model.apply(ROWS, SelectionMode::Replace, "b");
        assert!(model.apply_shift_range(ROWS, "b", "d"));
        assert_eq!(model.anchor(), Some("b"));
    }

    fn selection_value(key: &str, mode: SelectionMode, anchor: Option<&str>) -> ActionValue {
        ActionValue::Selection {
            group: "layers".to_owned(),
            key: key.to_owned(),
            mode,
            anchor_key: anchor.map(str::to_owned),
        }
    }

    #[test]
    fn pointer_events_drive_replace_toggle_and_shift_range() {
        let mut model = SelectionModel::new();
        // Plain click selects one row: single-select behaviour is unchanged.
        assert!(model.apply_action(ROWS, &selection_value("b", SelectionMode::Replace, None)));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b"]);
        // Cmd-click flips an extra row on.
        assert!(model.apply_action(ROWS, &selection_value("d", SelectionMode::Toggle, None)));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b", "d"]);
        // Shift-click carries the anchor from the pointer dispatch and selects
        // the full contiguous range, including virtualized rows.
        assert!(model.apply_action(
            ROWS,
            &selection_value("e", SelectionMode::Extend, Some("b"))
        ));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b", "c", "d", "e"]);
        assert!(model.is_selected("c"));
        // Unrelated action values are ignored.
        assert!(!model.apply_action(ROWS, &ActionValue::Text("nope".to_owned())));
    }

    #[test]
    fn declarative_shift_range_facade_replaces_the_selection() {
        let mut model = SelectionModel::new();
        model.apply(ROWS, SelectionMode::Replace, "a");
        assert!(model.apply_shift_range(ROWS, "b", "d"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["b", "c", "d"]);
        assert!(model.toggle_key("a"));
        assert_eq!(model.selected().collect::<Vec<_>>(), ["a", "b", "c", "d"]);
    }
}

/// Update a declarative `selection:` binding directly from a selection payload.
///
/// `current` is the binding's value; `source` is the collection the rows came
/// from (the payload's `group`). Record-list bindings are rebuilt from the
/// source rows so Toggle/Extend can add rows that were not previously selected,
/// using the source order as the true row order. Scalar key lists are handled
/// directly. Hosts that own richer state should use `SelectionModel` instead.
pub fn apply_selection_binding(
    current: Option<&crate::lang::Value>,
    source: Option<&crate::lang::Value>,
    value: &ActionValue,
) -> Option<crate::lang::Value> {
    apply_selection_binding_with_key(current, source, value, None)
}

/// Like [`apply_selection_binding`], but resolves row keys from `key_field` when provided.
pub fn apply_selection_binding_with_key(
    current: Option<&crate::lang::Value>,
    source: Option<&crate::lang::Value>,
    value: &ActionValue,
    key_field: Option<&str>,
) -> Option<crate::lang::Value> {
    use crate::lang::Value;
    let ActionValue::Selection {
        key,
        mode,
        anchor_key,
        ..
    } = value
    else {
        return None;
    };
    let rows: &[Value] = match source {
        Some(Value::List(items)) => items,
        _ => &[],
    };
    let infer_key_field = || -> Option<String> {
        if let Some(name) = key_field {
            return Some(name.to_owned());
        }
        let target_matches = |v: &Value| match v {
            Value::String(text) => text == key,
            Value::Int(id) => id.to_string() == *key,
            _ => false,
        };
        for name in ["id", "key", "uuid"] {
            if rows.iter().any(|r| {
                matches!(r, Value::Record(fields) if fields.get(name).is_some_and(target_matches))
            }) {
                return Some(name.to_owned());
            }
        }
        for row in rows {
            if let Value::Record(fields) = row {
                if let Some((name, _)) = fields.iter().find(|(_, v)| target_matches(v)) {
                    return Some(name.clone());
                }
            }
        }
        None
    };
    let resolved_key_field = infer_key_field();
    let record_key = |item: &Value| -> Option<String> {
        let Value::Record(fields) = item else {
            return None;
        };
        if let Some(name) = resolved_key_field.as_deref() {
            if let Some(value) = fields.get(name) {
                match value {
                    Value::String(text) => return Some(text.clone()),
                    Value::Int(id) => return Some(id.to_string()),
                    _ => {}
                }
            }
        }
        // Record fields are a map: prefer conventional key names so a row's
        // label can never be mistaken for its stable identity.
        for name in ["id", "key", "uuid"] {
            if let Some(value) = fields.get(name) {
                match value {
                    Value::String(text) => return Some(text.clone()),
                    Value::Int(id) => return Some(id.to_string()),
                    _ => {}
                }
            }
        }
        fields.values().find_map(|field| match field {
            Value::String(text) => Some(text.clone()),
            Value::Int(id) => Some(id.to_string()),
            _ => None,
        })
    };
    let item_key = |item: &Value| -> Option<String> {
        match item {
            Value::Record(_) => record_key(item),
            Value::String(text) => Some(text.clone()),
            Value::Int(id) => Some(id.to_string()),
            _ => None,
        }
    };
    let current_items: Vec<Value> = match current {
        Some(Value::List(items)) => items.clone(),
        _ => Vec::new(),
    };
    if rows.iter().any(|row| matches!(row, Value::Record(_))) {
        let selected_keys: Vec<String> = match mode {
            SelectionMode::Replace | SelectionMode::Clear => {
                if *mode == SelectionMode::Clear {
                    Vec::new()
                } else {
                    vec![key.clone()]
                }
            }
            SelectionMode::Toggle => {
                let mut keys: Vec<String> = current_items.iter().filter_map(item_key).collect();
                if let Some(index) = keys.iter().position(|item| item == key) {
                    keys.remove(index);
                } else {
                    keys.push(key.clone());
                }
                keys
            }
            SelectionMode::Extend => {
                let anchor = anchor_key.as_deref().unwrap_or(key);
                let all: Vec<String> = rows.iter().filter_map(item_key).collect();
                let all = if all.is_empty() {
                    current_items
                        .iter()
                        .filter_map(item_key)
                        .collect::<Vec<_>>()
                } else {
                    all
                };
                match (
                    all.iter().position(|item| item == anchor),
                    all.iter().position(|item| item == key),
                ) {
                    (Some(a), Some(b)) => {
                        let (start, end) = if a <= b { (a, b) } else { (b, a) };
                        all[start..=end].to_vec()
                    }
                    _ => vec![key.clone()],
                }
            }
        };
        let selected = rows
            .iter()
            .filter(|row| record_key(row).is_some_and(|k| selected_keys.contains(&k)))
            .cloned()
            .collect();
        return Some(Value::List(selected));
    }

    let ints = current_items
        .iter()
        .any(|item| matches!(item, Value::Int(_)));
    let to_key = |text: &str| -> Value {
        if ints {
            text.parse::<i64>()
                .map(Value::Int)
                .unwrap_or_else(|_| Value::String(text.to_owned()))
        } else {
            Value::String(text.to_owned())
        }
    };
    let mut keys = current_items.clone();
    let selected = match mode {
        SelectionMode::Replace => vec![to_key(key)],
        SelectionMode::Clear => Vec::new(),
        SelectionMode::Toggle => {
            if let Some(index) = keys
                .iter()
                .position(|item| item_key(item).as_deref() == Some(key.as_str()))
            {
                keys.remove(index);
            } else {
                keys.push(to_key(key));
            }
            keys
        }
        SelectionMode::Extend => {
            let anchor = anchor_key.as_deref().unwrap_or(key);
            let all: Vec<String> = rows.iter().filter_map(item_key).collect();
            let all = if all.is_empty() {
                current_items
                    .iter()
                    .filter_map(item_key)
                    .collect::<Vec<_>>()
            } else {
                all
            };
            match (
                all.iter().position(|item| item == anchor),
                all.iter().position(|item| item == key),
            ) {
                (Some(a), Some(b)) => {
                    let (start, end) = if a <= b { (a, b) } else { (b, a) };
                    all[start..=end].iter().map(|text| to_key(text)).collect()
                }
                _ => vec![to_key(key)],
            }
        }
    };
    Some(Value::List(selected))
}

#[cfg(test)]
mod binding_tests {
    use super::*;
    use crate::event::ActionValue;

    fn value(key: &str, mode: SelectionMode, anchor: Option<&str>) -> ActionValue {
        ActionValue::Selection {
            group: "table".to_owned(),
            key: key.to_owned(),
            mode,
            anchor_key: anchor.map(str::to_owned),
        }
    }

    fn strings(items: &[&str]) -> crate::lang::Value {
        crate::lang::Value::List(
            items
                .iter()
                .map(|item| crate::lang::Value::String((*item).to_owned()))
                .collect(),
        )
    }

    #[test]
    fn declarative_binding_handles_replace_and_toggle() {
        assert_eq!(
            apply_selection_binding(None, None, &value("b", SelectionMode::Replace, None)),
            Some(strings(&["b"]))
        );
        assert_eq!(
            apply_selection_binding(
                Some(&strings(&["a", "b"])),
                None,
                &value("b", SelectionMode::Toggle, None)
            ),
            Some(strings(&["a"]))
        );
        assert_eq!(
            apply_selection_binding(
                Some(&strings(&["a"])),
                None,
                &value("a", SelectionMode::Toggle, None)
            ),
            Some(strings(&[]))
        );
    }

    #[test]
    fn declarative_binding_preserves_integer_key_type() {
        let current = crate::lang::Value::List(vec![crate::lang::Value::Int(2)]);
        assert_eq!(
            apply_selection_binding(
                Some(&current),
                None,
                &value("3", SelectionMode::Replace, None)
            ),
            Some(crate::lang::Value::List(vec![crate::lang::Value::Int(3)]))
        );
    }

    #[test]
    fn record_list_binding_is_rebuilt_from_source_rows() {
        use crate::lang::Value;
        let row = |id: &str| {
            Value::Record(
                [("id".to_owned(), Value::String(id.to_owned()))]
                    .into_iter()
                    .collect(),
            )
        };
        let source = Value::List(vec![row("a"), row("b"), row("c")]);
        let selected = apply_selection_binding(
            None,
            Some(&source),
            &value("b", SelectionMode::Replace, None),
        )
        .expect("record list binding");
        let Value::List(ref items) = selected else {
            panic!("expected list")
        };
        assert_eq!(items.as_slice(), &[row("b")]);

        let extended = apply_selection_binding(
            Some(&selected),
            Some(&source),
            &value("c", SelectionMode::Extend, Some("a")),
        )
        .expect("record list binding");
        assert_eq!(extended, source);
    }

    #[test]
    fn extend_uses_existing_binding_order_as_proxy() {
        let current = strings(&["a", "b", "c"]);
        assert_eq!(
            apply_selection_binding(
                Some(&current),
                None,
                &value("c", SelectionMode::Extend, Some("a"))
            ),
            Some(strings(&["a", "b", "c"]))
        );
    }
}
