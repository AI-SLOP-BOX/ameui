//! REQ-519 headless E2E pin.
//!
//! Drives the pure `InkCanvas` model through the exact completion-condition
//! sequence — continuous strokes, a zoom change, a page switch and undo — and
//! asserts that stroke counts stay stable and no geometry is duplicated, lost
//! or moved. Because the model never transforms stored world coordinates, a
//! [`CanvasFingerprint`] comparison is a strict "no layout breakage" check:
//! any implementation that re-emitted an id, dropped a sample or mutated a
//! point during zoom/pan/page switch would fail it.
//!
//! This is a headless model-level E2E: there is no window, pointer hardware or
//! rasterizer. The host-side event/Vello/`ZoomLOD` wiring remains a residual.

use ame_ui::ink_canvas::{CanvasFingerprint, InkCanvas, PageId, Point, StrokeId};

const PAGE_COUNT: usize = 5;

/// Deterministic high-frequency pen path (a growing spiral). No RNG, so the
/// captured fingerprint is reproducible across machines and CI runs.
fn pen_path(seed: f64, samples: usize) -> Vec<Point> {
    (0..samples)
        .map(|index| {
            let step = index as f64;
            let angle = step * 0.35 + seed;
            let radius = 4.0 + step * 0.25;
            Point::new(
                seed * 60.0 + radius * angle.cos(),
                seed * 40.0 + radius * angle.sin(),
            )
        })
        .collect()
}

/// Feed one continuous stroke (including a coalesced duplicate sample) and
/// commit it, returning its stable id.
fn draw(canvas: &mut InkCanvas, page: PageId, path: &[Point]) -> StrokeId {
    assert!(canvas.set_current_page(page), "page must exist");
    let id = canvas
        .begin_stroke(path[0])
        .expect("a stroke begins with no other stroke active");
    for point in &path[1..] {
        assert!(
            canvas.extend_stroke(*point),
            "fresh sample must be appended"
        );
    }
    assert!(
        !canvas.extend_stroke(*path.last().expect("non-empty path")),
        "a real pen stream emits coalesced duplicates; they must not be stored twice"
    );
    assert_eq!(
        canvas.active_stroke_id(),
        Some(id),
        "id is stable during input"
    );
    canvas.commit_stroke().expect("commit finalises the stroke");
    id
}

/// Build the document used by every pin: 3 strokes on page 0, 2 on page 2 and
/// 1 on page 4 — deliberately sparse so virtualization and cross-page undo
/// are observable. Returns the canvas, its baseline fingerprint, and the
/// `(page, id)` commit order.
fn build_document() -> (InkCanvas, CanvasFingerprint, Vec<(PageId, StrokeId)>) {
    let mut canvas = InkCanvas::new(PAGE_COUNT);
    let page0 = canvas.page_at(0).expect("page 0");
    let page2 = canvas.page_at(2).expect("page 2");
    let page4 = canvas.page_at(4).expect("page 4");

    let mut committed = Vec::new();
    for (seed, samples) in [(0.5, 64), (1.5, 48), (2.5, 32)] {
        committed.push((page0, draw(&mut canvas, page0, &pen_path(seed, samples))));
    }
    for (seed, samples) in [(3.5, 40), (4.5, 24)] {
        committed.push((page2, draw(&mut canvas, page2, &pen_path(seed, samples))));
    }
    committed.push((page4, draw(&mut canvas, page4, &pen_path(5.5, 16))));

    let baseline = canvas.fingerprint();
    assert_eq!(baseline.len(), committed.len());
    (canvas, baseline, committed)
}

/// Assert that neither the stroke set nor any page's stroke count changed and
/// every geometry sample is still bit-identical to the baseline.
fn assert_unchanged(canvas: &InkCanvas, baseline: &CanvasFingerprint, phase: &str) {
    assert_eq!(
        &canvas.fingerprint(),
        baseline,
        "{phase}: stroke ids/geometry/order must be unchanged"
    );
    for index in 0..canvas.page_count() {
        let page = canvas.page_at(index).expect("known page");
        assert_eq!(
            canvas.stroke_count(page),
            baseline.count_on(page),
            "{phase}: page {index} stroke count changed"
        );
    }
}

/// The completion-condition pin: continuous strokes -> zoom change -> page
/// switch -> undo, with stable counts and no duplicated/missing geometry.
#[test]
fn req519_headless_sequence_strokes_zoom_switch_undo_is_stable() {
    let (mut canvas, baseline, committed) = build_document();
    assert_eq!(canvas.total_stroke_count(), 6);

    // (1) Continuous input really landed: high-frequency samples were appended
    // and every duplicate from the pen stream was coalesced, not stored.
    let stats = canvas.stats();
    assert_eq!(stats.strokes_committed, 6);
    assert!(stats.samples_appended >= 200, "expected a dense pen stream");
    assert_eq!(stats.duplicate_samples_skipped, 6);
    assert_eq!(stats.invalid_samples_skipped, 0);

    // (2) Zoom change anchored on a screen point, plus a pan. The world point
    // under the anchor stays put and the document is untouched.
    let anchor = Point::new(512.0, 320.0);
    let world_at_anchor = canvas.screen_to_world(anchor);
    assert!(canvas.zoom_at(anchor, 8.0));
    assert_eq!(canvas.scale(), 8.0);
    let pinned = canvas.screen_to_world(anchor);
    assert!(
        (pinned.x - world_at_anchor.x).abs() < 1e-9,
        "anchor x drifted"
    );
    assert!(
        (pinned.y - world_at_anchor.y).abs() < 1e-9,
        "anchor y drifted"
    );
    assert!(canvas.pan(64.0, -32.0));
    assert_eq!(canvas.stats().zoom_changes, 1);
    assert_eq!(canvas.stats().pan_changes, 1);
    assert_unchanged(&canvas, &baseline, "after zoom + pan");

    // (3) Page switch moves the virtualization window, then we round-trip.
    let page0 = canvas.page_at(0).expect("page 0");
    let page2 = canvas.page_at(2).expect("page 2");
    let page4 = canvas.page_at(4).expect("page 4");
    assert!(canvas.set_current_page(page2));
    assert_eq!(canvas.current_page(), page2);
    assert!(canvas.is_resident(page2));
    assert_unchanged(&canvas, &baseline, "after page switch to 2");
    assert!(canvas.set_current_page(page4));
    assert_eq!(canvas.resident_stroke_count(), 1, "only page 4 is resident");
    assert_unchanged(&canvas, &baseline, "after page switch to 4");
    assert!(canvas.set_current_page(page0));
    assert_unchanged(&canvas, &baseline, "after switching back to page 0");

    // (4) Undo removes exactly the last committed stroke — from its original
    // page, even though the current page is different — and nothing else.
    let (last_page, last_id) = *committed.last().expect("at least one stroke");
    assert_eq!(last_page, page4);
    assert_eq!(
        canvas.current_page(),
        page0,
        "undo must not change the active page"
    );
    assert!(canvas.undo());
    assert_eq!(canvas.total_stroke_count(), 5);
    assert_eq!(canvas.stroke_count(page4), 0);
    let after_undo = canvas.fingerprint();
    assert_eq!(after_undo.len(), 5);
    assert!(
        !after_undo.ids().contains(&last_id.get()),
        "undone id vanished"
    );
    let expected = CanvasFingerprint {
        strokes: baseline.strokes[..5].to_vec(),
    };
    assert_eq!(
        after_undo, expected,
        "undo must remove exactly one stroke with no side effects"
    );

    // Redo restores the identical stroke: same id, page, position and samples.
    assert!(canvas.redo());
    assert_eq!(canvas.total_stroke_count(), 6);
    assert_eq!(canvas.strokes(page4)[0].id(), last_id);
    assert_eq!(
        &canvas.fingerprint(),
        &baseline,
        "redo reproduces the document"
    );
}

/// Repeated zoom/pan and a full page scan never mutate stroke geometry; invalid
/// zoom/pan input is a strict no-op.
#[test]
fn req519_zoom_pan_virtualization_never_mutate_geometry() {
    let (mut canvas, baseline, _) = build_document();
    let page0 = canvas.page_at(0).expect("page 0");
    let before: Vec<_> = canvas.strokes(page0)[0].points().to_vec();

    for (index, scale) in [1.5, 0.2, 32.0, 2.0].into_iter().enumerate() {
        let anchor = Point::new(100.0 + index as f64 * 30.0, 80.0);
        assert!(canvas.zoom_at(anchor, scale));
        let step = (index + 1) as f64;
        assert!(canvas.pan(step * 7.0, -step * 3.0), "non-zero pan applies");
        assert_unchanged(&canvas, &baseline, "after zoom/pan iteration");
    }

    let scale_before = canvas.scale();
    let translation_before = canvas.translation();
    assert!(!canvas.zoom_at(Point::new(f64::NAN, 0.0), 2.0));
    assert!(!canvas.pan(f64::INFINITY, 0.0));
    assert_eq!(canvas.scale(), scale_before);
    assert_eq!(canvas.translation(), translation_before);
    assert_unchanged(&canvas, &baseline, "after invalid zoom/pan");

    for index in 0..canvas.page_count() {
        let page = canvas.page_at(index).expect("known page");
        assert!(canvas.set_current_page(page));
        assert!(canvas.is_resident(page));
        assert_unchanged(&canvas, &baseline, "after page scan");
    }
    assert_eq!(canvas.strokes(page0)[0].points(), before.as_slice());
}

/// Undoing the whole history and redoing it returns the exact same ordered,
/// uniquely-identified stroke set.
#[test]
fn req519_full_undo_redo_cycle_restores_exact_document() {
    let (mut canvas, baseline, _) = build_document();
    let total = canvas.total_stroke_count();

    let mut undone = 0;
    while canvas.can_undo() {
        assert!(canvas.undo());
        undone += 1;
    }
    assert_eq!(undone, total);
    assert!(canvas.fingerprint().is_empty());
    assert_eq!(canvas.undo_depth(), 0);
    assert_eq!(canvas.redo_depth(), total);

    let mut redone = 0;
    while canvas.can_redo() {
        assert!(canvas.redo());
        redone += 1;
    }
    assert_eq!(redone, total);
    assert_eq!(canvas.fingerprint(), baseline);
    assert!(canvas.can_undo(), "redone strokes are undoable again");
    assert!(!canvas.can_redo(), "redo stack is exhausted");
}

/// A new stroke after undo never reuses an old id, never duplicates one, and a
/// fresh commit discards the redo branch so an undone stroke cannot reappear.
#[test]
fn req519_ids_never_reused_or_duplicated_across_edits() {
    let (mut canvas, _, _) = build_document();
    let original_ids = canvas.fingerprint().ids();
    assert_eq!(original_ids.len(), 6);
    let mut sorted = original_ids.clone();
    sorted.dedup();
    assert_eq!(sorted, original_ids, "initial ids are unique");

    assert!(canvas.undo());
    let page2 = canvas.page_at(2).expect("page 2");
    assert!(canvas.set_current_page(page2));
    assert!(canvas.zoom_at(Point::origin(), 3.0));
    let new_id = draw(&mut canvas, page2, &pen_path(9.0, 16));
    assert!(
        new_id.get() > original_ids.iter().copied().max().expect("ids exist"),
        "a new stroke must get a fresh, greater id"
    );

    let fingerprint = canvas.fingerprint();
    assert_eq!(fingerprint.len(), 6, "one undo, one new stroke");
    let mut ids = fingerprint.ids();
    let deduped_len = {
        ids.dedup();
        ids.len()
    };
    assert_eq!(deduped_len, 6, "no duplicate stroke ids");
    assert!(
        !ids.contains(&original_ids.last().expect("ids exist")),
        "undone id gone"
    );
    assert!(!canvas.can_redo(), "a new commit clears the redo branch");
}
