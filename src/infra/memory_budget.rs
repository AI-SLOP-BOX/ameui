//! Pure runtime RAM/VRAM budget helpers (REQ-507).
//!
//! Decoded rasters and SVG rasters share one accounting model: every resident
//! entry carries the bytes it retains and a monotonically increasing last-use
//! stamp. Before a new entry is admitted, the least recently used residents
//! are evicted until both the byte budget and the entry budget are satisfied.
//!
//! Everything here is policy-only: no renderer, GPU, widget, or window state.
//! That keeps the eviction rule directly pin-able and lets other caches reuse
//! it without inheriting a Vello dependency.

/// Byte and entry limits applied to one LRU budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Budget {
    pub max_bytes: usize,
    pub max_entries: usize,
}

/// One resident's accounting row: `(key, retained bytes, last-use stamp)`.
pub(crate) type Usage<K> = (K, usize, u64);

/// One resident's accounting row with a frame-pin flag:
/// `(key, retained bytes, last-use stamp, pinned)`.
pub(crate) type PinnedUsage<K> = (K, usize, u64, bool);

/// Returns the keys that must be evicted before `incoming_bytes` can be
/// admitted, oldest last-use stamp first.
///
/// Pure: `usage` is read-only, and the caller owns the mutation (removing the
/// returned keys from its map and subtracting their accounted bytes). The
/// incoming entry counts as one more resident for `max_entries`, so an insert
/// into a full cache always evicts at least one entry. Residents whose stamps
/// tie keep the iteration order supplied by the caller; real caches use a
/// monotonically increasing clock, so ties do not occur in practice.
pub(crate) fn evict_until_budget<K: Clone>(
    usage: &[Usage<K>],
    budget: Budget,
    incoming_bytes: usize,
) -> Vec<K> {
    let max_bytes = budget.max_bytes as u128;
    let mut resident_bytes: u128 = usage
        .iter()
        .fold(incoming_bytes as u128, |acc, (_, bytes, _)| {
            acc + *bytes as u128
        });
    let mut resident_entries = usage.len().saturating_add(1);
    if resident_entries <= budget.max_entries && resident_bytes <= max_bytes {
        return Vec::new();
    }

    if let Some((oldest_key, oldest_bytes, _)) = usage.iter().min_by_key(|(_, _, stamp)| *stamp)
        && resident_entries.saturating_sub(1) <= budget.max_entries
        && resident_bytes.saturating_sub(*oldest_bytes as u128) <= max_bytes
    {
        return vec![oldest_key.clone()];
    }

    let mut oldest_first: Vec<&Usage<K>> = usage.iter().collect();
    oldest_first.sort_by_key(|(_, _, stamp)| *stamp);

    let mut evicted = Vec::new();
    for (key, bytes, _) in oldest_first {
        if resident_entries <= budget.max_entries && resident_bytes <= max_bytes {
            break;
        }
        evicted.push(key.clone());
        resident_bytes = resident_bytes.saturating_sub(*bytes as u128);
        resident_entries = resident_entries.saturating_sub(1);
    }
    evicted
}

/// Returns the unpinned keys that must be evicted before `incoming_bytes` can be
/// admitted, oldest last-use stamp first. Pinned entries (`pinned == true`,
/// e.g. visible rows in the current frame) are never evicted even if they alone
/// exceed `budget`.
pub(crate) fn evict_until_budget_with_pin<K: Clone>(
    usage: &[PinnedUsage<K>],
    budget: Budget,
    incoming_bytes: usize,
) -> Vec<K> {
    let max_bytes = budget.max_bytes as u128;
    let mut resident_bytes: u128 = usage
        .iter()
        .fold(incoming_bytes as u128, |acc, (_, bytes, _, _)| {
            acc + (*bytes as u128)
        });
    let mut resident_entries = usage.len().saturating_add(1);
    if resident_entries <= budget.max_entries && resident_bytes <= max_bytes {
        return Vec::new();
    }

    let Some((oldest_key, oldest_bytes, _, _)) = usage
        .iter()
        .filter(|(_, _, _, pinned)| !*pinned)
        .min_by_key(|(_, _, stamp, _)| *stamp)
    else {
        return Vec::new();
    };
    if resident_entries.saturating_sub(1) <= budget.max_entries
        && resident_bytes.saturating_sub(*oldest_bytes as u128) <= max_bytes
    {
        return vec![oldest_key.clone()];
    }

    let mut unpinned_oldest_first: Vec<&PinnedUsage<K>> =
        usage.iter().filter(|(_, _, _, pinned)| !*pinned).collect();
    unpinned_oldest_first.sort_by_key(|(_, _, stamp, _)| *stamp);

    let mut evicted = Vec::new();
    for (key, bytes, _, _) in unpinned_oldest_first {
        if resident_entries <= budget.max_entries && resident_bytes <= max_bytes {
            break;
        }
        evicted.push(key.clone());
        resident_bytes = resident_bytes.saturating_sub(*bytes as u128);
        resident_entries = resident_entries.saturating_sub(1);
    }
    evicted
}

/// Clamps a requested decode frame to a maximum side length and pixel area,
/// preserving aspect ratio. This is the pure policy behind "decode at most at
/// display-frame resolution": hosts that prefer downscaling over a hard error
/// can call this before handing the frame to a decoder.
pub(crate) fn capped_decode_size(frame: (u32, u32), max_side: u32, max_pixels: u64) -> (u32, u32) {
    let (mut width, mut height) = frame;
    if width == 0 || height == 0 || max_side == 0 || max_pixels == 0 {
        return (0, 0);
    }
    if width > max_side || height > max_side {
        let scale = f64::from(max_side) / f64::from(width.max(height));
        width = (f64::from(width) * scale).floor().max(1.0) as u32;
        height = (f64::from(height) * scale).floor().max(1.0) as u32;
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > max_pixels {
        let scale = (max_pixels as f64 / pixels as f64).sqrt();
        width = (f64::from(width) * scale).floor().max(1.0) as u32;
        height = (f64::from(height) * scale).floor().max(1.0) as u32;
    }
    width = width.min(max_side);
    height = height.min(max_side);
    if u64::from(width) * u64::from(height) > max_pixels {
        if width >= height {
            width = (max_pixels / u64::from(height)).min(u64::from(max_side)) as u32;
        } else {
            height = (max_pixels / u64::from(width)).min(u64::from(max_side)) as u32;
        }
    }
    if width == 0 || height == 0 {
        return (0, 0);
    }
    (width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Discriminating pin: exceeding the byte budget evicts the *least recently
    /// used* entry. Removing the byte check yields no eviction; removing the
    /// last-use ordering evicts the wrong key after `a` is touched.
    #[test]
    fn lru_byte_cap_evicts_least_recently_used_entry() {
        // Three residents of 40 bytes plus a 40-byte insert total 160; a
        // 130-byte cap forces exactly one eviction.
        let budget = Budget {
            max_bytes: 130,
            max_entries: 16,
        };
        let usage = [("a", 40usize, 1u64), ("b", 40, 2), ("c", 40, 3)];
        assert_eq!(evict_until_budget(&usage, budget, 40), vec!["a"]);

        // Touching `a` makes `b` the oldest resident, so `b` must go instead.
        let touched = [("a", 40, 4), ("b", 40, 2), ("c", 40, 3)];
        assert_eq!(evict_until_budget(&touched, budget, 40), vec!["b"]);

        // Stay under the cap: nothing is evicted.
        assert!(evict_until_budget(&[("a", 40, 1), ("b", 40, 2)], budget, 20).is_empty());
    }

    #[test]
    fn lru_entry_cap_evicts_oldest_until_the_count_fits() {
        let budget = Budget {
            max_bytes: usize::MAX,
            max_entries: 2,
        };
        let usage = [("a", 1usize, 1u64), ("b", 1, 2), ("c", 1, 3)];
        assert_eq!(evict_until_budget(&usage, budget, 1), vec!["a", "b"]);
    }

    #[test]
    fn lru_with_pin_never_evicts_pinned_entries() {
        let budget = Budget {
            max_bytes: 100,
            max_entries: 3,
        };
        // `a` is oldest (stamp 1) but pinned; `b` (stamp 2) is unpinned and must be evicted.
        let usage = [
            ("a", 50usize, 1u64, true),
            ("b", 40, 2, false),
            ("c", 30, 3, true),
        ];
        assert_eq!(evict_until_budget_with_pin(&usage, budget, 30), vec!["b"]);
    }

    #[test]
    fn lru_within_budget_returns_empty_early() {
        let budget = Budget {
            max_bytes: 200,
            max_entries: 4,
        };
        let usage = [("a", 40usize, 1u64, false), ("b", 40, 2, true)];
        assert!(evict_until_budget_with_pin(&usage, budget, 20).is_empty());
    }

    #[test]
    fn lru_with_pin_all_pinned_returns_empty() {
        let budget = Budget {
            max_bytes: 50,
            max_entries: 1,
        };
        let usage = [("a", 40usize, 1u64, true), ("b", 40, 2, true)];
        assert!(evict_until_budget_with_pin(&usage, budget, 40).is_empty());
    }

    #[test]
    fn capped_decode_size_respects_frame_side_and_area() {
        assert_eq!(capped_decode_size((0, 10), 100, 1_000), (0, 0));
        assert_eq!(capped_decode_size((160, 80), 100, 100_000), (100, 50));
        let (width, height) = capped_decode_size((1600, 1600), 4096, 1_000_000);
        assert!(u64::from(width) * u64::from(height) <= 1_000_000);
        assert!(
            width <= height + 1 && height <= width + 1,
            "aspect ratio kept"
        );
    }
}
