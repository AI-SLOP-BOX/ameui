//! Pure multi-selection and reorder-decision helpers (REQ-544).
//!
//! These helpers deliberately own no view tree and perform no I/O: hosts and
//! `.ame` lowering share the same rules, and every rule can be pinned with a
//! plain unit test. Stable keys are opaque strings so a virtualized list can
//! keep the same selection across rebuilds and reordering.

use std::collections::BTreeSet;

use crate::event::DropPosition;

/// Where a dragged row lands relative to a target row/hierarchy node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Insertion {
    /// Draw the line above the target row.
    Before,
    /// Draw the hierarchy/inside highlight around the target row.
    Inside,
    /// Draw the line below the target row.
    After,
}

impl Insertion {
    /// Converts to the wire-level drop position carried by
    /// [`crate::event::ActionValue::Drop`].
    pub const fn drop_position(self) -> DropPosition {
        match self {
            Self::Before => DropPosition::Before,
            Self::Inside => DropPosition::Inside,
            Self::After => DropPosition::After,
        }
    }

    /// Parses the declarative `before | inside | after` spelling.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "before" | "Before" => Some(Self::Before),
            "inside" | "Inside" => Some(Self::Inside),
            "after" | "After" => Some(Self::After),
            _ => None,
        }
    }

    /// Stable lowercase spelling used in the declarative DSL.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Before => "before",
            Self::Inside => "inside",
            Self::After => "after",
        }
    }
}

/// Vertical hit zones of a reorder drop target, expressed as normalized
/// fractions of the target's height.
///
/// Defaults mirror Ame's existing row drop preview: the outer quarters are
/// insertion zones and the middle half is the hierarchy (`Inside`) zone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropTargetZones {
    pub before_until: f64,
    pub after_from: f64,
    pub allows_inside: bool,
}

impl Default for DropTargetZones {
    fn default() -> Self {
        Self {
            before_until: 0.25,
            after_from: 0.75,
            allows_inside: true,
        }
    }
}

impl DropTargetZones {
    /// Validates and clamps a declarative zone descriptor. Invalid (NaN or
    /// reversed) values fall back to the defaults so a malformed host value
    /// can never produce a nonsensical insertion line.
    pub fn normalized(self) -> Self {
        if !self.before_until.is_finite()
            || !self.after_from.is_finite()
            || self.before_until < 0.0
            || self.after_from > 1.0
            || self.before_until >= self.after_from
        {
            return Self {
                allows_inside: self.allows_inside,
                ..Self::default()
            };
        }
        self
    }
}

/// Pure insertion decision: `0.25` -> `Before`, `0.5` -> `Inside`,
/// `0.75` -> `After` with the default zones.
///
/// Non-finite fractions are clamped before comparison. Targets that do not
/// accept hierarchy drops (`allows_inside = false`) split at the midpoint.
pub fn insertion_for_drop(target: DropTargetZones, y_fraction: f64) -> Insertion {
    let zones = target.normalized();
    let y = if y_fraction.is_finite() {
        y_fraction.clamp(0.0, 1.0)
    } else {
        0.5
    };
    if zones.allows_inside {
        if y <= zones.before_until {
            Insertion::Before
        } else if y >= zones.after_from {
            Insertion::After
        } else {
            Insertion::Inside
        }
    } else if y < 0.5 {
        Insertion::Before
    } else {
        Insertion::After
    }
}

/// The contiguous stable keys from `anchor` through `current`, inclusive, in
/// the caller's row order. Order is independent of the click direction.
///
/// Unknown keys produce an empty slice: the caller decides whether to fall
/// back to a single-row selection (see [`apply_shift_range`]).
pub fn shift_range<'a>(ordered_keys: &'a [&'a str], anchor: &str, current: &str) -> &'a [&'a str] {
    let (Some(start), Some(end)) = (
        ordered_keys.iter().position(|key| *key == anchor),
        ordered_keys.iter().position(|key| *key == current),
    ) else {
        return &[];
    };
    if start <= end {
        &ordered_keys[start..=end]
    } else {
        &ordered_keys[end..=start]
    }
}

/// Pure Cmd/Ctrl toggle: flip exactly one key, leaving every other key alone.
pub fn toggle(selected: &BTreeSet<String>, key: &str) -> BTreeSet<String> {
    let mut next = selected.clone();
    if !next.remove(key) {
        next.insert(key.to_owned());
    }
    next
}

/// Whether one key is in a selection set.
pub fn is_selected(selected: &BTreeSet<String>, key: &str) -> bool {
    selected.contains(key)
}

/// Pure Shift-range application: the result is the contiguous range from
/// `anchor` to `current` (replacing the previous multi-selection).
///
/// If either endpoint is no longer in `ordered_keys` (filtered out or
/// virtualized away), only `current` is selected; a completely unknown
/// `current` leaves the set unchanged.
pub fn apply_shift_range(
    selected: &BTreeSet<String>,
    ordered_keys: &[&str],
    anchor: &str,
    current: &str,
) -> BTreeSet<String> {
    let range = shift_range(ordered_keys, anchor, current);
    if range.is_empty() {
        if ordered_keys.contains(&current) {
            return BTreeSet::from([current.to_owned()]);
        }
        return selected.clone();
    }
    range.iter().map(|key| (*key).to_owned()).collect()
}

/// A host-facing selection set with an anchor for Shift ranges.
///
/// Generic over any key type (`String` for DSL rows, `PathBuf` for a filer),
/// so hosts no longer hand-write the same click logic per key type. Selection
/// order is preserved: a BTreeSet silently re-sorted "Layer_10" before "Layer_2".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionSet<K = String> {
    pub selected: Vec<K>,
    pub anchor: Option<K>,
}

impl<K> Default for SelectionSet<K> {
    fn default() -> Self {
        Self {
            selected: Vec::new(),
            anchor: None,
        }
    }
}

impl<K: Clone + PartialEq> SelectionSet<K> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_selected(&self, key: &K) -> bool {
        self.selected.iter().any(|item| item == key)
    }

    pub fn contains(&self, key: &K) -> bool {
        self.is_selected(key)
    }

    pub fn selected(&self) -> impl Iterator<Item = &K> {
        self.selected.iter()
    }

    /// Selected keys in stable row order, for batch rename/group operations.
    pub fn selected_in_rows<'a>(&self, ordered_keys: &'a [K]) -> Vec<&'a K> {
        ordered_keys
            .iter()
            .filter(|key| self.is_selected(key))
            .collect()
    }

    pub fn anchor(&self) -> Option<&K> {
        self.anchor.as_ref()
    }

    pub fn len(&self) -> usize {
        self.selected.len()
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn set_anchor(&mut self, key: K) {
        self.anchor = Some(key);
    }

    pub fn replace(&mut self, key: K) -> bool {
        let changed = self.selected.len() != 1 || !self.is_selected(&key);
        self.selected = vec![key.clone()];
        self.anchor = Some(key);
        changed
    }

    pub fn toggle(&mut self, key: K) -> bool {
        if let Some(index) = self.selected.iter().position(|item| item == &key) {
            self.selected.remove(index);
        } else {
            self.selected.push(key.clone());
        }
        self.anchor = Some(key);
        true
    }

    /// Shift click: inclusive span between `anchor` and `current` in row order.
    /// The anchor is intentionally left untouched so repeated Shift clicks
    /// extend/shrink the same range, as in Finder / Explorer.
    pub fn apply_shift_range(&mut self, ordered_keys: &[K], anchor: &K, current: &K) -> bool {
        let Some(anchor_index) = ordered_keys.iter().position(|key| key == anchor) else {
            if !ordered_keys.contains(current) {
                return false;
            }
            let changed = self.selected.len() != 1 || !self.is_selected(current);
            self.selected = vec![current.clone()];
            self.anchor = Some(current.clone());
            return changed;
        };
        let Some(current_index) = ordered_keys.iter().position(|key| key == current) else {
            return false;
        };
        let (start, end) = if anchor_index <= current_index {
            (anchor_index, current_index)
        } else {
            (current_index, anchor_index)
        };
        let next: Vec<K> = ordered_keys[start..=end].to_vec();
        let changed = next != self.selected;
        self.selected = next;
        changed
    }

    pub fn extend_to(&mut self, ordered_keys: &[K], current: &K) -> bool {
        let had_anchor = self.anchor.is_some();
        let anchor = self.anchor.clone().unwrap_or_else(|| current.clone());
        let changed = self.apply_shift_range(ordered_keys, &anchor, current);
        if !had_anchor && ordered_keys.contains(current) {
            self.anchor = Some(current.clone());
        }
        changed
    }

    pub fn clear(&mut self) {
        self.selected.clear();
        self.anchor = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: &[&str] = &["l1", "l2", "l3", "l4", "l5"];

    #[test]
    fn shift_range_selects_the_contiguous_set_in_both_directions() {
        assert_eq!(shift_range(ROWS, "l2", "l4"), ["l2", "l3", "l4"]);
        assert_eq!(shift_range(ROWS, "l4", "l2"), ["l2", "l3", "l4"]);
        assert_eq!(
            apply_shift_range(&BTreeSet::new(), ROWS, "l2", "l4"),
            BTreeSet::from(["l2".to_owned(), "l3".to_owned(), "l4".to_owned()])
        );
        let mut set = SelectionSet::new();
        set.replace("l2".to_owned());
        let rows: Vec<String> = ROWS.iter().map(|s| (*s).to_owned()).collect();
        assert!(set.apply_shift_range(&rows, &"l2".to_owned(), &"l4".to_owned()));
        assert_eq!(
            set.selected().cloned().collect::<Vec<_>>(),
            ["l2", "l3", "l4"]
        );
        assert!(set.is_selected(&"l3".to_owned()));
        assert!(!set.is_selected(&"l5".to_owned()));
    }

    #[test]
    fn cmd_toggle_flips_exactly_one_key() {
        let mut selected = BTreeSet::from(["l1".to_owned()]);
        selected = toggle(&selected, "l3");
        assert!(is_selected(&selected, "l3"));
        assert_eq!(selected.len(), 2);
        selected = toggle(&selected, "l1");
        assert_eq!(selected, BTreeSet::from(["l3".to_owned()]));

        let mut set = SelectionSet::new();
        set.replace("l1".to_owned());
        set.toggle("l3".to_owned());
        set.toggle("l1".to_owned());
        assert_eq!(set.selected().cloned().collect::<Vec<_>>(), ["l3"]);
        assert_eq!(set.anchor(), Some(&"l1".to_owned()));
    }

    #[test]
    fn insertion_decision_at_quarter_midpoint_and_three_quarters() {
        let zones = DropTargetZones::default();
        assert_eq!(insertion_for_drop(zones, 0.25), Insertion::Before);
        assert_eq!(insertion_for_drop(zones, 0.5), Insertion::Inside);
        assert_eq!(insertion_for_drop(zones, 0.75), Insertion::After);
        assert_eq!(insertion_for_drop(zones, 0.0), Insertion::Before);
        assert_eq!(insertion_for_drop(zones, 1.0), Insertion::After);
        assert_eq!(insertion_for_drop(zones, f64::NAN), Insertion::Inside);
        let no_hierarchy = DropTargetZones {
            allows_inside: false,
            ..DropTargetZones::default()
        };
        assert_eq!(insertion_for_drop(no_hierarchy, 0.5), Insertion::After);
        assert_eq!(Insertion::Before.drop_position(), DropPosition::Before);
        assert_eq!(Insertion::Inside.as_str(), "inside");
        assert_eq!(Insertion::parse("after"), Some(Insertion::After));
    }

    #[test]
    fn lost_anchor_falls_back_to_current_and_unknown_key_is_noop() {
        let mut set = SelectionSet::new();
        set.replace("l2".to_owned());
        let rows: Vec<String> = ["l1", "l3"].iter().map(|s| (*s).to_owned()).collect();
        assert!(set.apply_shift_range(&rows, &"l2".to_owned(), &"l3".to_owned()));
        assert_eq!(set.selected().cloned().collect::<Vec<_>>(), ["l3"]);
        let rows: Vec<String> = ROWS.iter().map(|s| (*s).to_owned()).collect();
        assert!(!set.apply_shift_range(&rows, &"l1".to_owned(), &"gone".to_owned()));
        assert_eq!(set.selected().cloned().collect::<Vec<_>>(), ["l3"]);
        // Both anchor and current missing: selection must stay unchanged.
        assert!(!set.apply_shift_range(&rows, &"missing_anchor".to_owned(), &"gone".to_owned()));
        assert_eq!(set.selected().cloned().collect::<Vec<_>>(), ["l3"]);
    }

    #[test]
    fn clear_and_lost_anchor_reset_stale_anchor() {
        let rows: Vec<String> = ROWS.iter().map(|s| (*s).to_owned()).collect();
        let mut set = SelectionSet::new();
        set.replace("l1".to_owned());
        set.clear();
        assert_eq!(set.anchor(), None);
        // After clear(), extending to l4 anchors at l4 instead of stale l1.
        assert!(set.extend_to(&rows, &"l4".to_owned()));
        assert_eq!(set.selected().cloned().collect::<Vec<_>>(), ["l4"]);
        assert_eq!(set.anchor(), Some(&"l4".to_owned()));
        assert!(set.extend_to(&rows, &"l2".to_owned()));
        assert_eq!(
            set.selected().cloned().collect::<Vec<_>>(),
            ["l2", "l3", "l4"]
        );

        // Lost anchor falls back to current and updates anchor so follow-up extend works.
        assert!(set.apply_shift_range(&rows, &"missing".to_owned(), &"l2".to_owned()));
        assert_eq!(set.anchor(), Some(&"l2".to_owned()));
        assert!(set.extend_to(&rows, &"l4".to_owned()));
        assert_eq!(
            set.selected().cloned().collect::<Vec<_>>(),
            ["l2", "l3", "l4"]
        );
    }
}

#[cfg(test)]
mod ordered_selection_tests {
    use super::*;

    #[test]
    fn selection_keeps_user_order_not_lexicographic_order() {
        let mut set = SelectionSet::new();
        set.toggle("Layer_10".to_owned());
        set.toggle("Layer_2".to_owned());
        assert_eq!(
            set.selected().cloned().collect::<Vec<_>>(),
            ["Layer_10", "Layer_2"]
        );
    }

    #[test]
    fn batch_operations_can_request_row_order() {
        let mut set = SelectionSet::new();
        set.toggle("Layer_10".to_owned());
        set.toggle("Layer_2".to_owned());
        assert_eq!(
            set.selected_in_rows(&["Layer_2".to_owned(), "Layer_10".to_owned()])
                .into_iter()
                .cloned()
                .collect::<Vec<_>>(),
            ["Layer_2", "Layer_10"]
        );
    }
}
