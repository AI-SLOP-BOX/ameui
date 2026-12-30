//! REQ-554 — fluid reflow interpolated positions reach *painted* text Y.
//!
//! The pure half (REQ-360 `fluid_reflow`) matches old/new clusters by stable
//! key and interpolates their positions. This pin drives that plan through the
//! REQ-554 paint adapter into a real `UiTestHarness` frame: a wrapping text row
//! whose word leaves re-flow onto new lines when the viewport narrows. Each
//! leaf carries a paint-only `View::Offset` derived from the plan, so the
//! harness's `painted_nodes()` bounds show where the glyphs actually land
//! while the row's layout slot stays at its already-final target.
//!
//! Discriminating properties:
//! * a snap-to-target paint path fails at `t = 0` / `t = 0.5`;
//! * a snap-to-old paint path fails at `t = 1`;
//! * a positional (sort-by-x) matcher would cross the old/new pairs and fail
//!   the per-key midpoint assertions;
//! * the smaller run ("fps") must move strictly monotonically from its old Y
//!   to its new Y across the two intermediate samples, while the final layout
//!   box of the row is identical at every sample.

use super::*;

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use ame_ui::{
    fluid_reflow::{self, Cluster, ClusterKey, Point, ReflowPlan, RunId},
    view::TextRole,
    widgets::reflow_paint,
};

/// One word per cluster so every painted label is a stable reflow key. The
/// last leaf is deliberately smaller; it is the "smaller run" tracked below.
const WORDS: [&str; 7] = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "fps"];
const SMALL: &str = "fps";
const WIDE: u32 = 900;
const NARROW: u32 = 300;
const VIEWPORT_HEIGHT: u32 = 240;

struct ReflowRowApp {
    /// Paint-only Y delta per word, driven by the sampled reflow plan.
    offsets: Rc<RefCell<HashMap<String, i32>>>,
}

impl App for ReflowRowApp {
    fn view(&mut self) -> View {
        let offsets = self.offsets.borrow();
        let children = WORDS.iter().enumerate().map(|(index, word)| {
            let small = *word == SMALL;
            View::TextSized {
                text: (*word).to_owned(),
                size: if small { 12 } else { 18 },
                role: if small {
                    TextRole::Caption
                } else {
                    TextRole::Body
                },
                line_height: None,
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color: None,
            }
            // Relative positioning: paint and hit test move, wrapping and the
            // sibling layout slots do not.
            .offset(0, offsets.get(*word).copied().unwrap_or(0))
            .frame(Some(20 + (index as u32 * 3 + 1) * 7), Some(24))
        });
        View::wrap(8, 8, children.collect())
    }
}

fn harness_for(
    width: u32,
) -> (
    UiTestHarness<ReflowRowApp>,
    Rc<RefCell<HashMap<String, i32>>>,
) {
    let offsets = Rc::new(RefCell::new(HashMap::new()));
    let app = ReflowRowApp {
        offsets: Rc::clone(&offsets),
    };
    let harness = UiTestHarness::new(
        app,
        Viewport {
            width,
            height: VIEWPORT_HEIGHT,
        },
    )
    .expect("harness builds");
    (harness, offsets)
}

/// Painted bounds of one word leaf, from the harness's recorded paint nodes.
fn painted_bounds(harness: &mut UiTestHarness<ReflowRowApp>, label: &str) -> [f32; 4] {
    harness
        .painted_nodes()
        .expect("paint succeeds")
        .into_iter()
        .find(|node| node.label == label)
        .map(|node| node.bounds)
        .unwrap_or_else(|| panic!("painted word `{label}` is missing"))
}

fn all_painted_bounds(harness: &mut UiTestHarness<ReflowRowApp>) -> HashMap<String, [f32; 4]> {
    WORDS
        .iter()
        .map(|word| ((*word).to_owned(), painted_bounds(harness, word)))
        .collect()
}

fn key(index: usize, word: &str) -> ClusterKey {
    ClusterKey::new(RunId::inline(0), index, word)
}

fn clusters(layout: &HashMap<String, [f32; 4]>) -> Vec<Cluster> {
    WORDS
        .iter()
        .enumerate()
        .map(|(index, word)| {
            let bounds = layout[*word];
            Cluster::new(key(index, word), Point::new(bounds[0], bounds[1]))
        })
        .collect()
}

/// Ask the REQ-554 adapter what paint delta each cluster needs at `t`, then
/// feed it back into the view as a paint-only offset.
fn apply_paint_deltas(offsets: &Rc<RefCell<HashMap<String, i32>>>, plan: &ReflowPlan, t: f32) {
    let mut next = offsets.borrow_mut();
    next.clear();
    for matched in &plan.matched {
        let dy = reflow_paint::paint_y_offset_pixels(plan, &matched.key, t)
            .expect("every painted word is a matched cluster");
        next.insert(matched.key.text.clone(), dy);
    }
}

/// PIN (REQ-554): the smaller run's *painted* Y glides monotonically from its
/// old line to its new line while the final layout is already at the narrow
/// target. Every matched word is endpoint-exact at its own coordinates.
#[test]
fn interpolated_reflow_paint_y_moves_monotonically() {
    // Old layout: a wide row, all words on one line, no paint offsets.
    let (mut harness, offsets) = harness_for(WIDE);
    let old = all_painted_bounds(&mut harness);

    // Width change: the *layout* is immediately final. No interpolation is
    // applied here, so these are the target positions the paint must reach.
    harness
        .resize(Viewport {
            width: NARROW,
            height: VIEWPORT_HEIGHT,
        })
        .expect("narrow layout installs");
    let target = all_painted_bounds(&mut harness);
    assert!(
        target[SMALL][1] >= old[SMALL][1] + 24.0,
        "fixture must reflow the smaller run onto a lower line: old={} target={}",
        old[SMALL][1],
        target[SMALL][1]
    );
    let target_row = harness.tree().root.id;
    let target_row_bounds = harness.layout_bounds(target_row).expect("row has layout");

    // Stable keys pair the same words across the width change, with their
    // painted (x, y) as the old/new cluster positions.
    let old_clusters = clusters(&old);
    let new_clusters = clusters(&target);
    let plan = fluid_reflow::match_clusters(&old_clusters, &new_clusters);
    assert_eq!(plan.matched.len(), WORDS.len());
    assert!(plan.added.is_empty() && plan.removed.is_empty());

    let small_key = key(WORDS.len() - 1, SMALL);
    let mut ys = Vec::new();
    for &t in &[0.0, 0.5, 1.0] {
        apply_paint_deltas(&offsets, &plan, t);
        harness.refresh().expect("repaint at sampled time");

        // The final layout never moves during the glide: the row's layout box
        // is identical at every sample even though text paint Y changes.
        assert_eq!(
            harness.layout_bounds(target_row),
            Some(target_row_bounds),
            "t={t}: final layout must already be at target"
        );

        for (index, word) in WORDS.iter().enumerate() {
            let painted = painted_bounds(&mut harness, word);
            let expected_y = fluid_reflow::interpolate_scalar(old[*word][1], target[*word][1], t);
            assert!(
                (painted[1] - expected_y).abs() <= 1.0,
                "t={t}: painted Y of `{word}` must follow fluid_reflow: {painted:?} vs {expected_y}"
            );
            // The adapter's own bounds view agrees with what the harness drew.
            let adapted = reflow_paint::paint_bounds(&plan, &key(index, word), t, target[*word])
                .expect("matched word has adapted bounds");
            assert!(
                (adapted[1] - painted[1]).abs() <= 1.0,
                "t={t}: paint adapter and harness disagree for `{word}`: {adapted:?} vs {painted:?}"
            );
        }

        let painted_small = painted_bounds(&mut harness, SMALL)[1];
        let expected_small = fluid_reflow::interpolate_scalar(old[SMALL][1], target[SMALL][1], t);
        assert!(
            (painted_small - expected_small).abs() <= 1.0,
            "t={t}: smaller run painted Y {painted_small} != expected {expected_small}"
        );
        assert_eq!(
            plan.position_of(&small_key, t).map(|point| point.y),
            Some(expected_small),
            "t={t}: plan sample for the smaller run must use the final layout target as new endpoint"
        );
        ys.push(painted_small);
    }

    assert!(
        ys[0] < ys[1] && ys[1] < ys[2],
        "smaller run must move monotonically old -> mid -> new: {ys:?}"
    );
    assert!(
        (ys[0] - old[SMALL][1]).abs() <= 1.0,
        "t=0 must still paint the old Y: {} vs {}",
        ys[0],
        old[SMALL][1]
    );
    assert!(
        (ys[2] - target[SMALL][1]).abs() <= 1.0,
        "t=1 must land exactly on the final layout Y: {} vs {}",
        ys[2],
        target[SMALL][1]
    );

    // Further clock-free samples cannot drift past the destination.
    apply_paint_deltas(&offsets, &plan, 1.0);
    harness.refresh().expect("settled repaint");
    assert_eq!(
        painted_bounds(&mut harness, SMALL)[1],
        ys[2],
        "settled paint stays aligned with the final layout"
    );
}
