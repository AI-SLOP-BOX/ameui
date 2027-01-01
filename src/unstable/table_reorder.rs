//! REQ-503: pure row drag-and-drop reordering decisions for tables/lists.
//!
//! Rows are described by `(top, height)` in logical pixels. The renderer keeps
//! the dragged-from index and the current drop index; hosts turn the returned
//! `(from, to)` pair into a `reorder_action` notification.

/// Index of the row containing `y`, or `None` when the pointer is outside all
/// rows. Rows are assumed non-overlapping and in document order.
pub fn row_at(y: f32, rows: &[(f32, f32)]) -> Option<usize> {
    rows.iter()
        .position(|&(top, height)| y >= top && y < top + height)
}

/// Index the dragged row would be inserted before: the first row whose
/// midpoint is below `y`, or `rows.len()` when past the last row.
pub fn drop_index(y: f32, rows: &[(f32, f32)]) -> usize {
    for (index, &(top, height)) in rows.iter().enumerate() {
        if y < top + height / 2.0 {
            return index;
        }
    }
    rows.len()
}

/// The reordered sequence of original indices after moving `from` to `to`.
/// `to` is an insertion index in the original list (see [`drop_index`]).
pub fn moved_order(from: usize, to: usize, len: usize) -> Option<Vec<usize>> {
    if from >= len || to > len {
        return None;
    }
    let mut order: Vec<usize> = (0..len).collect();
    let item = order.remove(from);
    let adjusted = if to > from { to - 1 } else { to };
    order.insert(adjusted.min(order.len()), item);
    Some(order)
}

/// Y coordinate of the insertion indicator for drop index `to`.
pub fn indicator_y(rows: &[(f32, f32)], to: usize) -> f32 {
    if to == 0 {
        return rows.first().map_or(0.0, |&(top, _)| top);
    }
    rows.get(to - 1)
        .or_else(|| rows.last())
        .map_or(0.0, |&(top, height)| top + height)
}

/// Resolves visible table column keys by combining a user-saved order and
/// hidden set with the table's current declared keys.
///
/// - Keys in `saved_order` that still exist and are not hidden appear first
///   (duplicates ignored).
/// - Newly declared keys not present in `saved_order` are appended in
///   declaration order unless hidden.
/// - Removed or hidden keys are omitted without failing.
pub fn resolved_column_order<'a>(
    declared_keys: &'a [&'a str],
    saved_order: &[String],
    hidden_keys: &[String],
) -> Vec<&'a str> {
    let mut out = Vec::with_capacity(declared_keys.len());
    let is_hidden = |key: &str| hidden_keys.iter().any(|h| h == key);
    for saved in saved_order {
        if is_hidden(saved) {
            continue;
        }
        if let Some(&declared) = declared_keys.iter().find(|&&d| d == saved.as_str())
            && !out.contains(&declared)
        {
            out.push(declared);
        }
    }
    for &declared in declared_keys {
        if !is_hidden(declared) && !out.contains(&declared) {
            out.push(declared);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: [(f32, f32); 4] = [(0.0, 20.0), (20.0, 20.0), (40.0, 20.0), (60.0, 20.0)];

    #[test]
    fn row_at_finds_the_hovered_row() {
        assert_eq!(row_at(5.0, &ROWS), Some(0));
        assert_eq!(row_at(45.0, &ROWS), Some(2));
        assert_eq!(row_at(100.0, &ROWS), None);
    }

    #[test]
    fn drop_index_uses_row_midpoints() {
        assert_eq!(drop_index(5.0, &ROWS), 0);
        assert_eq!(drop_index(25.0, &ROWS), 1);
        assert_eq!(drop_index(75.0, &ROWS), 4);
        assert_eq!(drop_index(100.0, &ROWS), 4);
    }

    #[test]
    fn moved_order_moves_rows_in_both_directions() {
        assert_eq!(moved_order(0, 3, 4), Some(vec![1, 2, 0, 3]));
        assert_eq!(moved_order(3, 0, 4), Some(vec![3, 0, 1, 2]));
        assert_eq!(moved_order(1, 2, 4), Some(vec![0, 1, 2, 3]));
        assert_eq!(moved_order(4, 1, 4), None);
    }

    #[test]
    fn indicator_y_follows_the_drop_slot() {
        assert_eq!(indicator_y(&ROWS, 0), 0.0);
        assert_eq!(indicator_y(&ROWS, 2), 40.0);
        assert_eq!(indicator_y(&ROWS, 4), 80.0);
        // Out-of-bounds drop index clamps to the bottom of the last row.
        assert_eq!(indicator_y(&ROWS, 10), 80.0);
        assert_eq!(indicator_y(&[], 0), 0.0);
        assert_eq!(indicator_y(&[], 3), 0.0);
    }

    #[test]
    fn resolved_column_order_preserves_saved_order_hides_and_appends_new() {
        let declared = ["id", "name", "status", "updated"];
        let saved = vec![
            "status".to_owned(),
            "removed".to_owned(),
            "id".to_owned(),
            "status".to_owned(),
        ];
        let hidden = vec!["name".to_owned()];
        assert_eq!(
            resolved_column_order(&declared, &saved, &hidden),
            vec!["status", "id", "updated"]
        );
        // All columns hidden produces an empty list cleanly.
        let all_hidden: Vec<String> = declared.iter().map(|s| (*s).to_owned()).collect();
        assert!(resolved_column_order(&declared, &saved, &all_hidden).is_empty());
    }
}
