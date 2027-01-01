//! REQ-541: `fill_available` / flex sizing that follows the parent's remaining
//! space, with hard min/max bounds and a priority order.
//!
//! A fixed header (or toolbar / ruler) takes a known extent along one axis; a
//! scroll region should take *exactly* whatever is left. Recomputing that from
//! the current parent extent on every resize / DPI change keeps the two regions
//! meeting at one shared boundary instead of accumulating fixed-pixel drift.
//!
//! This is a small, self-contained (`std`-only) *pure* slice of that contract:
//! it performs no Taffy / `View` / `.ame` DSL work and touches no window state.
//! Hosts feed it a parent extent, the sum of fixed extents, and one
//! [`FillSpec`] per flexible region; the resolver returns sizes in the same
//! order as the input specs.
//!
//! Contract of [`resolve_remaining`]:
//! * `remaining = max(total - fixed, 0)`. Every spec first reserves its `min`
//!   (a hard floor: `min` is never shrunk away, so an over-constrained stack
//!   overflows rather than violating it) and is then capped at `max` (`+inf`
//!   means unbounded).
//! * The surplus is distributed in **strict priority order**: a higher
//!   priority tier is filled up to its `max` before any surplus is offered to
//!   the next tier. Specs of equal priority share their tier's surplus equally
//!   (max-min fair: a spec that hits its `max` stops taking space and the rest
//!   is redistributed).
//! * Output is positionally aligned with the input slice, so hosts can zip it
//!   back to their regions without re-sorting.
//!
//! [`resolve_stack`] additionally models the fixed-header + fill-region pair
//! and exposes the shared [`StackLayout::boundary`], so the "scroll region top
//! == header bottom" invariant is directly inspectable. [`to_physical`] makes
//! the DPI part of the contract concrete without tying this module to winit.

/// One flexible extent specification along a single axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FillSpec {
    /// Hard lower bound (logical pixels). Negative / non-finite values are
    /// sanitized to `0`; a `min` larger than `max` is clamped down to `max`.
    pub min: f32,
    /// Hard upper bound. `f32::INFINITY` means "no upper bound"; negative or
    /// NaN values are sanitized to `0`.
    pub max: f32,
    /// Surplus serving order (larger first). Equal priorities share equally.
    /// The value is returned unchanged in the output slice's ordering.
    pub priority: i32,
}

impl FillSpec {
    /// A spec with explicit bounds and priority.
    pub const fn new(min: f32, max: f32, priority: i32) -> Self {
        Self { min, max, priority }
    }

    /// A spec that takes any amount of space (no bounds) at `priority`.
    pub const fn unbounded(priority: i32) -> Self {
        Self::new(0.0, f32::INFINITY, priority)
    }
}

impl Default for FillSpec {
    fn default() -> Self {
        Self::unbounded(0)
    }
}

/// A fixed region followed by one fill region along one axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StackLayout {
    /// Parent-relative start coordinate (e.g. the viewport's top edge).
    pub origin: f32,
    /// Full parent extent along this axis.
    pub total: f32,
    /// Extent consumed by the fixed region (header / toolbar / ruler).
    pub fixed: f32,
    /// End of the fixed region. This is the single shared boundary.
    pub boundary: f32,
    /// Resolved extent of the fill region (the scroll view).
    pub fill: f32,
    /// End of the fill region, measured from `boundary`.
    pub fill_end: f32,
}

impl StackLayout {
    /// The fill region starts exactly where the fixed region ends.
    pub fn fill_start(&self) -> f32 {
        self.boundary
    }

    /// Invariant: the two regions meet with no gap and no overlap.
    pub fn boundary_is_aligned(&self) -> bool {
        self.fill_start() == self.origin + self.fixed
    }
}

/// Scale a logical length into physical pixels at a DPI / scale factor.
///
/// A non-finite or non-positive factor falls back to `1.0` (identity), and a
/// non-finite length falls back to `0`. Both the fixed header and the parent
/// extent must be scaled with the *same* factor for [`resolve_stack`] to keep
/// its boundary aligned.
pub fn to_physical(logical: f32, scale: f32) -> f32 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let logical = if logical.is_finite() { logical } else { 0.0 };
    logical * scale
}

/// Distribute `total - fixed` among `specs`, returning one size per spec in
/// input order. See the module docs for the reserve / priority / cap contract.
pub fn resolve_remaining(total: f32, fixed: f32, specs: &[FillSpec]) -> Vec<f32> {
    let mut out = vec![0.0; specs.len()];
    if specs.is_empty() {
        return out;
    }

    let total = sanitize_extent(total);
    let fixed = sanitize_extent(fixed);
    let remaining = (total - fixed).max(0.0);
    let bounds: Vec<(f32, f32)> = specs
        .iter()
        .map(|s| sanitize_bounds(s.min, s.max))
        .collect();

    // Every minimum is reserved first, regardless of priority. This is what
    // makes a lone region resolve to `clamp(remaining, min, max)`.
    let mut reserved = 0.0;
    for (slot, &(min, _)) in out.iter_mut().zip(bounds.iter()) {
        *slot = min;
        reserved += min;
    }
    let mut surplus = (remaining - reserved).max(0.0);
    if surplus == 0.0 {
        return out;
    }
    if surplus.is_infinite() {
        for (slot, &(_, max)) in out.iter_mut().zip(bounds.iter()) {
            *slot = max;
        }
        return out;
    }

    // Walk priority tiers from high to low; stable within a tier so output is
    // deterministic even when several regions declare the same priority.
    let mut order: Vec<usize> = (0..specs.len()).collect();
    order.sort_by(|&a, &b| {
        specs[b]
            .priority
            .cmp(&specs[a].priority)
            .then_with(|| a.cmp(&b))
    });

    let mut cursor = 0usize;
    while cursor < order.len() && surplus > 0.0 {
        let priority = specs[order[cursor]].priority;
        let mut end = cursor + 1;
        while end < order.len() && specs[order[end]].priority == priority {
            end += 1;
        }
        let tier = &order[cursor..end];
        let headroom: Vec<f32> = tier
            .iter()
            .map(|&i| (bounds[i].1 - bounds[i].0).max(0.0))
            .collect();
        let extra = water_fill(surplus, &headroom);
        let mut used = 0.0;
        for (&i, &share) in tier.iter().zip(extra.iter()) {
            out[i] += share;
            used += share;
        }
        surplus = (surplus - used).max(0.0);
        cursor = end;
    }
    out
}

/// Lay out a fixed header followed by a single fill region.
///
/// The fill region's start is *defined* as the header's end (`boundary`), so a
/// resize or DPI change cannot introduce a gap: both values are derived from
/// the same `origin + fixed` expression on every call.
pub fn resolve_stack(origin: f32, total: f32, fixed: f32, spec: FillSpec) -> StackLayout {
    let origin = if origin.is_finite() { origin } else { 0.0 };
    let total = sanitize_extent(total);
    let fixed = sanitize_extent(fixed);
    let fill = resolve_remaining(total, fixed, &[spec])[0];
    let boundary = origin + fixed;
    StackLayout {
        origin,
        total,
        fixed,
        boundary,
        fill,
        fill_end: boundary + fill,
    }
}

/// Max-min fair split of `budget` among per-item `caps`.
///
/// Every item starts at zero; an equal share is offered to all active items,
/// items whose `cap` is reached drop out, and the remainder is redistributed.
/// An infinite cap never saturates, so a single unbounded item absorbs all the
/// budget. An infinite budget fills every item to its cap.
fn water_fill(budget: f32, caps: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0; caps.len()];
    if caps.is_empty() || budget.is_nan() || budget <= 0.0 {
        return out;
    }
    if budget.is_infinite() {
        return caps.to_vec();
    }
    let mut active: Vec<usize> = (0..caps.len()).filter(|&i| caps[i] > 0.0).collect();
    let mut remaining = budget;
    while !active.is_empty() && remaining > 0.0 {
        let share = remaining / active.len() as f32;
        let mut saturated = 0.0;
        let mut next = Vec::with_capacity(active.len());
        for &i in &active {
            if share >= caps[i] {
                out[i] = caps[i];
                saturated += caps[i];
            } else {
                next.push(i);
            }
        }
        if next.is_empty() {
            // All active items saturated; `out` already holds their caps.
            break;
        }
        remaining = (remaining - saturated).max(0.0);
        if next.len() == active.len() {
            // Nobody saturated: an equal split is the exact solution.
            for &i in &next {
                out[i] = share;
            }
            break;
        }
        active = next;
    }
    out
}

fn sanitize_extent(value: f32) -> f32 {
    if value.is_nan() || value < 0.0 {
        0.0
    } else {
        value
    }
}

fn sanitize_bounds(min: f32, max: f32) -> (f32, f32) {
    let max = if max.is_nan() || max < 0.0 { 0.0 } else { max };
    let min = if min.is_nan() || min <= 0.0 {
        0.0
    } else if min.is_infinite() {
        // An infinite floor only makes sense with a finite cap.
        if max.is_finite() { max } else { 0.0 }
    } else {
        min
    };
    let min = if max.is_finite() { min.min(max) } else { min };
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-4 * (1.0_f32).max(a.abs()).max(b.abs())
    }

    /// Primary completion pin: the fill region tracks the parent's leftover
    /// exactly across resizes, with no accumulated fixed-pixel drift.
    #[test]
    fn single_region_tracks_parent_leftover_across_resizes() {
        let spec = FillSpec::unbounded(0);
        for (viewport, header) in [
            (480.0, 48.0),
            (640.0, 48.0),
            (800.0, 56.0),
            (1024.0, 72.0),
            (1920.0, 96.0),
        ] {
            let sizes = resolve_remaining(viewport, header, &[spec]);
            assert_eq!(sizes.len(), 1);
            assert_eq!(
                sizes[0],
                viewport - header,
                "fill must equal viewport minus fixed header at {viewport}"
            );
            assert_eq!(sizes[0] + header, viewport);
        }
    }

    /// Min/max pin: the single region resolves to `clamp(leftover, min, max)`,
    /// including a hard `min` floor when the parent cannot fit it (overflow is
    /// preferred over violating `min`).
    #[test]
    fn single_region_clamps_to_min_and_max() {
        let spec = FillSpec::new(200.0, 600.0, 0);
        let cases = [
            (1000.0, 64.0, 600.0), // surplus above max
            (700.0, 64.0, 600.0),  // 636 -> capped at max
            (660.0, 64.0, 596.0),  // inside the range
            (300.0, 64.0, 236.0),  // inside the range
            (150.0, 64.0, 200.0),  // leftover 86 -> hard min floor
        ];
        for (total, fixed, expected) in cases {
            assert_eq!(resolve_remaining(total, fixed, &[spec])[0], expected);
        }
    }

    #[test]
    fn minimums_are_reserved_before_surplus_is_shared() {
        let specs = [
            FillSpec::new(100.0, f32::INFINITY, 0),
            FillSpec::new(50.0, f32::INFINITY, 0),
        ];
        // 200 - (100 + 50) = 50 surplus, split evenly at equal priority.
        assert_eq!(resolve_remaining(200.0, 0.0, &specs), vec![125.0, 75.0]);
    }

    #[test]
    fn higher_priority_tier_is_filled_before_lower_tier() {
        let specs = [
            FillSpec::new(0.0, 100.0, 10),
            FillSpec::new(0.0, 100.0, 1),
            FillSpec::new(0.0, 100.0, 1),
        ];
        // A naive equal split would give ~83/83/83; priority gives 100/75/75.
        assert_eq!(
            resolve_remaining(250.0, 0.0, &specs),
            vec![100.0, 75.0, 75.0]
        );
    }

    #[test]
    fn output_stays_positionally_aligned_with_input_order() {
        let specs = [
            FillSpec::new(0.0, 50.0, 1),
            FillSpec::new(0.0, 1000.0, 9),
            FillSpec::new(0.0, 50.0, 1),
        ];
        // The middle (highest-priority) region takes everything; the result is
        // still returned in the caller's original slot order.
        assert_eq!(resolve_remaining(200.0, 0.0, &specs), vec![0.0, 200.0, 0.0]);
    }

    #[test]
    fn saturated_cap_redistributes_to_unbounded_sibling() {
        let specs = [FillSpec::new(0.0, 30.0, 1), FillSpec::unbounded(1)];
        assert_eq!(resolve_remaining(100.0, 0.0, &specs), vec![30.0, 70.0]);
    }

    /// Boundary pin: after each resize the scroll region starts exactly where
    /// the fixed header ends, with a non-zero origin included to catch an
    /// implementation that assumes the stack starts at zero.
    #[test]
    fn boundary_matches_header_bottom_after_resize() {
        for viewport in [480.0, 640.0, 800.0, 1024.0, 1920.0] {
            let stack = resolve_stack(0.0, viewport, 48.0, FillSpec::unbounded(0));
            assert_eq!(stack.boundary, 48.0, "header bottom");
            assert_eq!(stack.fill_start(), stack.boundary);
            assert!(stack.boundary_is_aligned());
            assert_eq!(stack.fill, viewport - 48.0);
            assert_eq!(stack.fill_end, viewport);
        }

        let stack = resolve_stack(100.0, 900.0, 64.0, FillSpec::unbounded(0));
        assert_eq!(stack.boundary, 164.0);
        assert_eq!(stack.fill_start(), 164.0);
        assert_eq!(stack.fill, 836.0);
        assert_eq!(stack.fill_end, 1000.0);
        assert!(stack.boundary_is_aligned());
    }

    /// DPI pin: scaling both the header and the parent by one factor keeps the
    /// boundary aligned and scales the fill region by the same factor.
    #[test]
    fn dpi_scale_preserves_boundary_alignment() {
        let viewport_logical = 900.0;
        let header_logical = 48.0;
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let viewport = to_physical(viewport_logical, scale);
            let header = to_physical(header_logical, scale);
            let stack = resolve_stack(0.0, viewport, header, FillSpec::unbounded(0));
            assert_eq!(
                stack.boundary, header,
                "boundary must use the scaled header"
            );
            assert!(stack.boundary_is_aligned());
            assert!(approx(
                stack.fill,
                to_physical(viewport_logical - header_logical, scale)
            ));
            assert!(approx(stack.fill_end, viewport));
        }
    }

    #[test]
    fn min_max_still_hold_after_dpi_change() {
        // Logical viewport 300 / header 48 leaves 252; with a physical min of
        // 400 and max of 460 at 2x the max binds, leaving the fill short of the
        // viewport end while the boundary stays at the header bottom.
        let scale = 2.0;
        let viewport = to_physical(300.0, scale);
        let header = to_physical(48.0, scale);
        let spec = FillSpec::new(to_physical(200.0, scale), to_physical(230.0, scale), 0);
        let stack = resolve_stack(0.0, viewport, header, spec);
        assert_eq!(stack.boundary, header);
        assert!(stack.boundary_is_aligned());
        assert_eq!(stack.fill, 460.0, "max cap must bind after scaling");
        assert_eq!(stack.fill_end, header + 460.0);
    }

    #[test]
    fn non_finite_inputs_never_propagate() {
        let specs = [
            FillSpec::new(f32::NAN, f32::INFINITY, 0),
            FillSpec::new(-5.0, f32::NAN, 1),
            FillSpec::new(f32::INFINITY, f32::INFINITY, 0),
        ];
        let out = resolve_remaining(f32::NAN, f32::INFINITY, &specs);
        assert!(out.iter().all(|v| v.is_finite()), "got {out:?}");
        assert_eq!(to_physical(10.0, f32::NAN), 10.0);
        assert_eq!(to_physical(f32::INFINITY, 2.0), 0.0);
    }

    #[test]
    fn empty_specs_zero_budget_and_sanitized_min() {
        assert!(resolve_remaining(800.0, 64.0, &[]).is_empty());
        assert_eq!(
            resolve_remaining(64.0, 64.0, &[FillSpec::unbounded(0)]),
            vec![0.0]
        );
        // min > max is clamped down to max before distribution.
        assert_eq!(
            resolve_remaining(500.0, 0.0, &[FillSpec::new(900.0, 100.0, 0)]),
            vec![100.0]
        );
    }
}
