//! Visible-range thumbnail cancellation slice (REQ-526).
//!
//! `VirtualList` / `AdaptiveGrid` only decode thumbnails for rows inside their
//! `visible_range` (plus overscan). When a scroll moves that range, in-flight
//! decode jobs whose row left the range should be cancelled so off-screen work
//! stops consuming the decoder pool.
//!
//! This module contains the pure decision logic: given the before/after
//! visible index ranges and a list of `(item_index, job_key)` pairs, compute
//! exactly which jobs became stale. It does not own any pool or task state.
//!
//! Wired: `WidgetRenderer::prepare_virtual_ranges` calls
//! `cancel_scrolled_out_thumbnails` whenever a virtual list's visible range
//! changes. In-flight decode jobs are tagged with their owning `(list, row)`
//! in `asset_decode_virtual_owners`, so the pool's cancellation tokens are
//! fired for every row that left the range (REQ-526).

use std::collections::HashSet;
use std::ops::Range;

/// Item indices that were visible before a scroll but are not visible after.
pub(crate) fn scrolled_out_indices(before: &Range<usize>, after: &Range<usize>) -> Vec<usize> {
    (before.start..before.end)
        .filter(|index| !after.contains(index))
        .collect()
}

/// Keys of in-flight thumbnail jobs whose item index left the visible range.
///
/// Only indices that were in `before` and are absent from `after` are stale:
/// newly revealed indices are not cancelled, and jobs for indices that were
/// never in the previous range are left alone. The result follows the order
/// of `in_flight` so callers get a deterministic cancellation list.
pub(crate) fn stale_in_flight_keys<K, I>(
    before: &Range<usize>,
    after: &Range<usize>,
    in_flight: I,
) -> Vec<K>
where
    I: IntoIterator<Item = (usize, K)>,
{
    let stale: HashSet<usize> = scrolled_out_indices(before, after).into_iter().collect();
    in_flight
        .into_iter()
        .filter_map(|(index, key)| stale.contains(&index).then_some(key))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolled_out_indices_are_before_minus_after() {
        assert_eq!(scrolled_out_indices(&(0..8), &(3..11)), vec![0, 1, 2]);
        assert_eq!(
            scrolled_out_indices(&(0..10), &(0..4)),
            vec![4, 5, 6, 7, 8, 9]
        );
        assert_eq!(scrolled_out_indices(&(0..5), &(0..5)), Vec::<usize>::new());
    }

    #[test]
    fn stale_in_flight_keys_selects_only_jobs_that_left_the_range() {
        // Scroll 0..8 -> 4..12: indices 0..4 are now off screen.
        // Index 9 is newly visible and 11 was never in `before`.
        let jobs = [(0, "a"), (4, "b"), (9, "c"), (11, "d"), (3, "e")];
        let stale = stale_in_flight_keys(&(0..8), &(4..12), jobs);
        assert_eq!(stale, vec!["a", "e"]);
    }

    #[test]
    fn an_empty_visible_range_cancels_every_previous_job() {
        let jobs = [(0, "a"), (1, "b"), (4, "c")];
        assert_eq!(
            stale_in_flight_keys(&(0..5), &(0..0), jobs),
            vec!["a", "b", "c"]
        );
    }
}
