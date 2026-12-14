//! REQ-360 — fluid text reflow (pure algorithm slice).
//!
//! When a text view's width changes, shaping/line-breaking recomputes its layout
//! *immediately*: every cluster's final position (`new_pos`) is already known.
//! Only the paint positions are animated. This module is the pure half of that
//! story — no Vello paint pass, no `View` modifier, no `.ame` DSL, no animation
//! clock. Those are residual (see the report); the API below is deterministic
//! and side-effect free so it can be pinned on native, wasm and headless alike.
//!
//! * [`ClusterKey`] identifies a word/glyph cluster by `(run_id, index, text)`.
//!   `index` is the cluster's position within its **logical shaping run**, so
//!   rewrapping at a different width does not renumber it; `text` guards the
//!   identity against content edits.
//! * [`match_clusters`] pairs old clusters to new ones by that stable key. It is
//!   a multiset match, so duplicate keys can neither panic nor mispair. Pairing
//!   by key — rather than by visual x/y rank — is precisely what keeps BiDi
//!   (visual order is the reverse of logical order), CJK spans and inline runs
//!   from being crossed with the wrong partner during the animation.
//! * [`interpolate`] is the paint-position lerp; [`ReflowPlan::positions_at`]
//!   samples a whole matched plan at a normalized `t`.
//!
//! Why the pins are discriminating:
//! * A stub that snaps straight to `new_pos` fails the monotonic sweep pin.
//! * A positional (sort-by-x + zip) matcher crosses every pair in the mixed
//!   CJK/BiDi/inline layout pin and fails the per-key midpoint check.

#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};

/// A 2-D paint position in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl From<Point> for vello::kurbo::Point {
    fn from(point: Point) -> Self {
        point.to_kurbo()
    }
}

impl From<vello::kurbo::Point> for Point {
    fn from(point: vello::kurbo::Point) -> Self {
        Self::from_kurbo(point)
    }
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Replace any non-finite coordinate with `0.0` so a paint position is
    /// always usable by a renderer (mirrors `finite_or_zero` elsewhere).
    pub fn sanitized(self) -> Self {
        Self {
            x: if self.x.is_finite() { self.x } else { 0.0 },
            y: if self.y.is_finite() { self.y } else { 0.0 },
        }
    }

    /// Converts this point into [`vello::kurbo::Point`].
    pub fn to_kurbo(self) -> vello::kurbo::Point {
        vello::kurbo::Point::new(f64::from(self.x), f64::from(self.y))
    }

    /// Creates a [`Point`] from [`vello::kurbo::Point`].
    pub fn from_kurbo(point: vello::kurbo::Point) -> Self {
        Self::new(point.x as f32, point.y as f32)
    }
}

/// Normalize `t` into `0.0..=1.0`, treating NaN as the neutral start `0.0`.
fn unit(t: f32) -> f32 {
    if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) }
}

/// Scalar convex interpolation. Endpoints are returned exactly; the interior
/// uses a convex combination so opposite-sign extremes cannot overflow.
pub fn interpolate_scalar(old: f32, new: f32, t: f32) -> f32 {
    let t = unit(t);
    if t <= 0.0 {
        old
    } else if t >= 1.0 {
        new
    } else {
        (1.0 - t) * old + t * new
    }
}

/// Interpolate a paint position from `old_pos` to `new_pos` at normalized `t`.
///
/// `t <= 0` / `t >= 1` reproduce the respective endpoint exactly; NaN behaves
/// like `0.0`. Non-finite input coordinates are sanitized to `0.0` first.
pub fn interpolate(old_pos: Point, new_pos: Point, t: f32) -> Point {
    let old_pos = old_pos.sanitized();
    let new_pos = new_pos.sanitized();
    let t = unit(t);
    if t <= 0.0 {
        old_pos
    } else if t >= 1.0 {
        new_pos
    } else {
        Point::new(
            interpolate_scalar(old_pos.x, new_pos.x, t),
            interpolate_scalar(old_pos.y, new_pos.y, t),
        )
    }
}

/// Unicode script family of a shaping run. Only the families needed to tell
/// CJK / RTL / inline-Latin spans apart; hosts may extend this as needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    Latin,
    Han,
    Hiragana,
    Katakana,
    Hangul,
    Arabic,
    Hebrew,
}

impl Script {
    /// Whether this script is a CJK ideographic/syllabic script.
    pub fn is_cjk(self) -> bool {
        matches!(
            self,
            Self::Han | Self::Hiragana | Self::Katakana | Self::Hangul
        )
    }

    /// Whether this script is inherently right-to-left.
    pub fn is_rtl(self) -> bool {
        matches!(self, Self::Arabic | Self::Hebrew)
    }
}

/// Resolved text direction of a shaping run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Ltr,
    Rtl,
}

/// Stable identity of a *logical* shaping run.
///
/// Derived from the script span, its resolved direction and an ordinal that
/// disambiguates multiple runs of the same script+direction. It deliberately
/// does **not** include a line number or a paint position, so reflowing at a
/// new width preserves it. Two runs of the same script+direction but different
/// ordinals (e.g. two inline spans) are different runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RunId {
    pub script: Script,
    pub direction: Direction,
    pub ordinal: u32,
}

impl RunId {
    pub const fn new(script: Script, direction: Direction, ordinal: u32) -> Self {
        Self {
            script,
            direction,
            ordinal,
        }
    }

    /// An inline (Latin, left-to-right) run.
    pub const fn inline(ordinal: u32) -> Self {
        Self::new(Script::Latin, Direction::Ltr, ordinal)
    }

    /// A CJK run (isolated CJK glyphs are laid out left-to-right).
    pub const fn cjk(script: Script, ordinal: u32) -> Self {
        Self::new(script, Direction::Ltr, ordinal)
    }

    /// A right-to-left (BiDi/RTL) run.
    pub const fn rtl(script: Script, ordinal: u32) -> Self {
        Self::new(script, Direction::Rtl, ordinal)
    }
}

/// Stable identity of one word/glyph cluster.
///
/// All three components are invariant under a pure width change: the run id is
/// logical (not line-based), `index` is the cluster's position within that run
/// (not an absolute layout index that rewrap would shift), and `text` is the
/// cluster's content. A content edit changes `text`, so the edited cluster is
/// treated as removed+added instead of being falsely matched across the edit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClusterKey {
    pub run_id: RunId,
    pub index: usize,
    pub text: String,
}

impl ClusterKey {
    pub fn new(run_id: RunId, index: usize, text: impl Into<String>) -> Self {
        Self {
            run_id,
            index,
            text: text.into(),
        }
    }
}

/// A cluster together with its current paint position.
#[derive(Debug, Clone, PartialEq)]
pub struct Cluster {
    pub key: ClusterKey,
    pub pos: Point,
}

impl Cluster {
    pub fn new(key: ClusterKey, pos: Point) -> Self {
        Self {
            key,
            pos: pos.sanitized(),
        }
    }
}

/// One old->new pairing produced by [`match_clusters`].
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    /// The shared stable key (identical in the old and new layouts).
    pub key: ClusterKey,
    /// Paint position in the old layout.
    pub old_pos: Point,
    /// Final paint position in the new layout (layout already updated).
    pub new_pos: Point,
}

impl Match {
    /// Interpolated paint position at normalized `t`.
    pub fn position_at(&self, t: f32) -> Point {
        interpolate(self.old_pos, self.new_pos, t)
    }
}

/// Result of matching an old layout to a new one.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReflowPlan {
    /// Clusters present in both layouts; these are the animated ones.
    pub matched: Vec<Match>,
    /// Clusters that only exist in the new layout (appear immediately).
    pub added: Vec<Cluster>,
    /// Clusters that only exist in the old layout (disappear immediately).
    pub removed: Vec<Cluster>,
}

impl ReflowPlan {
    pub fn is_empty(&self) -> bool {
        self.matched.is_empty() && self.added.is_empty() && self.removed.is_empty()
    }

    /// Interpolated positions of every matched cluster at `t`, in matched
    /// order (the same order as the old layout's clusters).
    pub fn positions_at(&self, t: f32) -> Vec<(ClusterKey, Point)> {
        self.matched
            .iter()
            .map(|m| (m.key.clone(), m.position_at(t)))
            .collect()
    }

    /// Interpolated position of a specific matched key at `t`, if present.
    pub fn position_of(&self, key: &ClusterKey, t: f32) -> Option<Point> {
        self.matched
            .iter()
            .find(|m| &m.key == key)
            .map(|m| m.position_at(t))
    }
}

/// Match `old` clusters to `new` clusters by their stable [`ClusterKey`].
///
/// Duplicate keys are matched by occurrence order (old occurrence *i* pairs
/// with new occurrence *i*); surplus occurrences land in `removed`/`added`.
///
/// The new layout's positions are final on entry — this function does no
/// layout work, it only establishes correspondence for the paint interpolation.
pub fn match_clusters(old: &[Cluster], new: &[Cluster]) -> ReflowPlan {
    // For each key, the queue of yet-unmatched new-layout positions.
    let mut available: HashMap<ClusterKey, VecDeque<usize>> = HashMap::new();
    for (i, cluster) in new.iter().enumerate() {
        available
            .entry(cluster.key.clone())
            .or_default()
            .push_back(i);
    }

    let mut consumed = vec![false; new.len()];
    let mut matched = Vec::new();
    let mut removed = Vec::new();

    for old_cluster in old {
        let new_index = available
            .get_mut(&old_cluster.key)
            .and_then(|queue| queue.pop_front());
        match new_index {
            Some(i) => {
                consumed[i] = true;
                matched.push(Match {
                    key: old_cluster.key.clone(),
                    old_pos: old_cluster.pos,
                    new_pos: new[i].pos,
                });
            }
            None => removed.push(old_cluster.clone()),
        }
    }

    let added = new
        .iter()
        .enumerate()
        .filter(|(i, _)| !consumed[*i])
        .map(|(_, cluster)| cluster.clone())
        .collect();

    ReflowPlan {
        matched,
        added,
        removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-5;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= EPS
    }

    fn same(a: Point, b: Point) -> bool {
        close(a.x, b.x) && close(a.y, b.y)
    }

    fn key(run: RunId, index: usize, text: &str) -> ClusterKey {
        ClusterKey::new(run, index, text)
    }

    fn c(run: RunId, index: usize, text: &str, x: f32, y: f32) -> Cluster {
        Cluster::new(key(run, index, text), Point::new(x, y))
    }

    /// PIN (REQ-360): interpolation is continuous — every interior sample lies
    /// strictly between the endpoints, coordinates move monotonically (in
    /// either direction), and the midpoint / endpoints are exact. A stub that
    /// snaps to one endpoint fails.
    #[test]
    fn interpolate_is_monotonic_and_endpoint_exact() {
        let a = Point::new(10.0, 200.0);
        let b = Point::new(130.0, 40.0);
        assert_eq!(interpolate(a, b, 0.0), a);
        assert_eq!(interpolate(a, b, 1.0), b);
        assert_eq!(interpolate(a, b, 0.5), Point::new(70.0, 120.0));

        let ts = [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];
        let xs: Vec<f32> = ts.iter().map(|&t| interpolate(a, b, t).x).collect();
        let ys: Vec<f32> = ts.iter().map(|&t| interpolate(a, b, t).y).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "x must rise: {xs:?}");
        assert!(ys.windows(2).all(|w| w[0] > w[1]), "y must fall: {ys:?}");
        for &x in &xs[1..xs.len() - 1] {
            assert!(a.x < x && x < b.x, "interior x between endpoints: {x}");
        }

        // Descending x is monotone too, and interpolation stays on the segment.
        let xs_down: Vec<f32> = ts.iter().map(|&t| interpolate(b, a, t).x).collect();
        assert!(
            xs_down.windows(2).all(|w| w[0] > w[1]),
            "descending x must fall: {xs_down:?}"
        );

        // Out-of-range and NaN t clamp; scalar helper agrees with the point one.
        assert_eq!(interpolate(a, b, -2.0), a);
        assert_eq!(interpolate(a, b, 7.0), b);
        assert_eq!(interpolate(a, b, f32::NAN), a);
        assert!(close(interpolate_scalar(a.x, b.x, 0.25), 40.0));
    }

    /// PIN (REQ-360): a matched cluster travels continuously along the straight
    /// segment from its own old position to its own final new position, and the
    /// plan's sampled positions agree with pairwise interpolation for every
    /// cluster at every sample.
    #[test]
    fn matched_clusters_move_continuously_from_old_to_new() {
        let run = RunId::inline(0);
        let old = vec![c(run, 0, "head", 0.0, 10.0), c(run, 1, "tail", 100.0, 10.0)];
        let new = vec![
            c(run, 0, "head", 300.0, 50.0),
            c(run, 1, "tail", 500.0, 50.0),
        ];
        let plan = match_clusters(&old, &new);
        assert_eq!(plan.matched.len(), 2);
        assert!(plan.added.is_empty() && plan.removed.is_empty());

        let keys = [key(run, 0, "head"), key(run, 1, "tail")];
        let mut previous = [old[0].pos, old[1].pos];
        for &t in &[0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0] {
            let sampled = plan.positions_at(t);
            assert_eq!(sampled.len(), 2);
            for (i, (k, pos)) in sampled.iter().enumerate() {
                assert_eq!(k, &keys[i]);
                let expected = interpolate(old[i].pos, new[i].pos, t);
                assert!(same(*pos, expected), "t={t}: {pos:?} != {expected:?}");
                assert!(
                    plan.position_of(&keys[i], t)
                        .is_some_and(|p| same(p, expected))
                );
                // Each coordinate moves monotonically toward its own endpoint.
                if new[i].pos.x >= old[i].pos.x {
                    assert!(pos.x >= previous[i].x - EPS);
                } else {
                    assert!(pos.x <= previous[i].x + EPS);
                }
                previous[i] = *pos;
            }
        }
        assert!(same(plan.positions_at(0.0)[0].1, old[0].pos));
        assert!(same(plan.positions_at(1.0)[1].1, new[1].pos));
    }

    /// PIN (REQ-360): mixed CJK / BiDi / inline clusters are matched by stable
    /// key, not by visual x-rank. In this layout sorting both layouts by x and
    /// zipping crosses every pair; the per-key midpoints must differ from those
    /// crossed midpoints for every cluster, and within each run the index order
    /// (LTR ascending, RTL descending) must be preserved at every sample.
    #[test]
    fn cjk_bidi_inline_clusters_match_without_crossing_mismatched_pairs() {
        let inline = RunId::inline(0);
        let cjk = RunId::cjk(Script::Han, 0);
        let bidi = RunId::rtl(Script::Hebrew, 0);

        // Old width: inline, then CJK, then an RTL run painted right-to-left.
        let old = vec![
            c(inline, 0, "A", 10.0, 0.0),
            c(inline, 1, "B", 20.0, 0.0),
            c(cjk, 0, "漢", 40.0, 0.0),
            c(cjk, 1, "字", 55.0, 0.0),
            c(bidi, 0, "ש", 80.0, 0.0),
            c(bidi, 1, "ל", 70.0, 0.0),
            c(bidi, 2, "ו", 60.0, 0.0),
        ];
        // New width: CJK moved to the front, RTL interleaved before inline.
        // Sorted-by-x order is now completely different from key order.
        let new = vec![
            c(cjk, 0, "漢", 10.0, 0.0),
            c(cjk, 1, "字", 25.0, 0.0),
            c(bidi, 2, "ו", 30.0, 0.0),
            c(bidi, 1, "ל", 40.0, 0.0),
            c(bidi, 0, "ש", 50.0, 0.0),
            c(inline, 0, "A", 60.0, 0.0),
            c(inline, 1, "B", 70.0, 0.0),
        ];

        let plan = match_clusters(&old, &new);
        assert_eq!(plan.matched.len(), 7);
        assert!(plan.added.is_empty() && plan.removed.is_empty());

        // Every match joins identical content at identical (run, index), and
        // its new endpoint is the final position of *that key* — not of its
        // rank neighbour in the x-sorted layout.
        for m in &plan.matched {
            let old_cluster = old.iter().find(|c| c.key == m.key).unwrap();
            let new_cluster = new.iter().find(|c| c.key == m.key).unwrap();
            assert_eq!(m.old_pos, old_cluster.pos);
            assert_eq!(m.new_pos, new_cluster.pos);
            assert_eq!(m.key.text, old_cluster.key.text);
            assert_eq!(m.key.text, new_cluster.key.text);
        }

        // What a positional sort-by-x + zip matcher would have produced.
        let mut old_by_x = old.clone();
        old_by_x.sort_by(|a, b| a.pos.x.partial_cmp(&b.pos.x).unwrap());
        let mut new_by_x = new.clone();
        new_by_x.sort_by(|a, b| a.pos.x.partial_cmp(&b.pos.x).unwrap());
        let naive: HashMap<ClusterKey, Point> = old_by_x
            .iter()
            .zip(new_by_x.iter())
            .map(|(a, b)| (a.key.clone(), interpolate(a.pos, b.pos, 0.5)))
            .collect();
        assert_eq!(naive.len(), 7);
        for m in &plan.matched {
            let own_mid = m.position_at(0.5);
            assert!(
                !same(own_mid, naive[&m.key]),
                "key {:?} crossed: own {:?} == positional {:?}",
                m.key.text,
                own_mid,
                naive[&m.key]
            );
        }

        // No mismatched crossings: index order within each run is preserved at
        // every sampled t (LTR ascending, RTL descending in visual x).
        for &t in &[0.0, 0.25, 0.5, 0.75, 1.0] {
            let at =
                |run: RunId, i: usize, text: &str| plan.position_of(&key(run, i, text), t).unwrap();
            assert!(
                at(inline, 0, "A").x < at(inline, 1, "B").x,
                "inline LTR at {t}"
            );
            assert!(at(cjk, 0, "漢").x < at(cjk, 1, "字").x, "CJK LTR at {t}");
            assert!(at(bidi, 0, "ש").x > at(bidi, 1, "ל").x, "RTL at {t}");
            assert!(at(bidi, 1, "ל").x > at(bidi, 2, "ו").x, "RTL at {t}");
        }

        assert!(Script::Han.is_cjk() && !Script::Han.is_rtl());
        assert!(Script::Hebrew.is_rtl() && !Script::Hebrew.is_cjk());
    }

    /// PIN (REQ-360): the (run, index, text) key is strict — a text edit and a
    /// second inline run with the same script+direction are not false matches.
    #[test]
    fn content_edits_and_run_ordinals_prevent_false_matches() {
        let run0 = RunId::inline(0);
        let run1 = RunId::inline(1);
        assert_ne!(run0, run1);

        let old = vec![c(run0, 0, "cat", 0.0, 0.0), c(run0, 1, "dog", 20.0, 0.0)];
        let new = vec![
            c(run0, 0, "cat", 30.0, 0.0), // same key -> matched
            c(run0, 1, "cow", 50.0, 0.0), // text edited -> not matched
            c(run1, 0, "dog", 70.0, 0.0), // same text, different run -> not matched
        ];
        let plan = match_clusters(&old, &new);
        assert_eq!(plan.matched.len(), 1);
        assert_eq!(plan.matched[0].key, key(run0, 0, "cat"));
        assert_eq!(plan.removed.len(), 1);
        assert_eq!(plan.removed[0].key, key(run0, 1, "dog"));
        assert_eq!(plan.added.len(), 2);
    }

    /// Degenerate inputs are total: empty plans, one-sided layouts, duplicate
    /// keys (matched by occurrence) and non-finite positions never panic.
    #[test]
    fn degenerate_plans_and_inputs_stay_total() {
        let run = RunId::inline(0);
        assert!(match_clusters(&[], &[]).is_empty());
        assert!(match_clusters(&[], &[]).positions_at(0.5).is_empty());

        let one = vec![c(run, 0, "x", 1.0, 2.0)];
        let removed_only = match_clusters(&one, &[]);
        assert_eq!(removed_only.removed.len(), 1);
        assert!(removed_only.matched.is_empty());
        let added_only = match_clusters(&[], &one);
        assert_eq!(added_only.added.len(), 1);
        assert!(added_only.position_of(&key(run, 0, "x"), 0.5).is_none());

        // Duplicate keys: first old occurrence pairs with first new occurrence.
        let dup_old = vec![c(run, 0, "x", 0.0, 0.0), c(run, 0, "x", 10.0, 0.0)];
        let dup_new = vec![c(run, 0, "x", 100.0, 0.0)];
        let plan = match_clusters(&dup_old, &dup_new);
        assert_eq!(plan.matched.len(), 1);
        assert_eq!(plan.matched[0].old_pos.x, 0.0);
        assert_eq!(plan.matched[0].new_pos.x, 100.0);
        assert_eq!(plan.removed.len(), 1);

        // Non-finite positions sanitize to the origin; NaN t is the old endpoint.
        let weird = c(run, 0, "x", f32::NAN, f32::INFINITY);
        assert_eq!(weird.pos, Point::new(0.0, 0.0));
        assert_eq!(
            interpolate(Point::new(f32::NAN, 0.0), Point::new(10.0, 10.0), 1.0),
            Point::new(10.0, 10.0)
        );
        assert_eq!(
            plan.position_of(&key(run, 0, "x"), f32::NAN),
            Some(Point::new(0.0, 0.0))
        );
    }
}
