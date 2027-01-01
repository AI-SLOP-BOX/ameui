//! Pins for src/ink_canvas.rs (split for the 800-line budget).

use super::*;

mod tests {
    use super::*;

    /// A stroke committed on a non-current page is still undoable there.
    #[test]
    fn undo_targets_the_committed_page_not_the_current_page() {
        let mut canvas = InkCanvas::new(2);
        let second = canvas.page_at(1).unwrap();
        canvas.set_current_page(second);
        canvas.begin_stroke(Point::new(5.0, 6.0));
        canvas.extend_stroke(Point::new(7.0, 8.0));
        canvas.commit_stroke();
        let first = canvas.page_at(0).unwrap();
        canvas.set_current_page(first);

        assert_eq!(canvas.stroke_count(second), 1);
        assert!(canvas.undo());
        assert_eq!(canvas.stroke_count(second), 0);
        assert!(canvas.redo());
        assert_eq!(canvas.stroke_count(second), 1);
        assert_eq!(
            canvas.current_page(),
            first,
            "undo/redo do not switch pages"
        );
    }

    /// Duplicate and non-finite samples are rejected without corrupting the
    /// stroke, and ids are never reused after a cancel.
    #[test]
    fn input_rejects_bad_samples_and_never_reuses_ids() {
        let mut canvas = InkCanvas::new(1);
        let first = canvas.begin_stroke(Point::origin()).unwrap();
        assert!(canvas.extend_stroke(Point::new(1.0, 0.0)));
        assert!(
            !canvas.extend_stroke(Point::new(1.0, 0.0)),
            "duplicate coalesced"
        );
        assert!(!canvas.extend_stroke(Point::new(f64::NAN, 0.0)));
        canvas.commit_stroke();
        let cancelled = canvas.begin_stroke(Point::new(1.0, 1.0)).unwrap();
        assert!(canvas.cancel_stroke());
        let next = canvas.begin_stroke(Point::new(2.0, 2.0)).unwrap();
        canvas.commit_stroke();

        assert!(first < cancelled && cancelled < next);
        assert_eq!(canvas.strokes(canvas.current_page())[0].point_count(), 2);
        let stats = canvas.stats();
        assert_eq!(stats.duplicate_samples_skipped, 1);
        assert_eq!(stats.invalid_samples_skipped, 1);
        assert_eq!(stats.strokes_cancelled, 1);
    }

    /// Zoom is anchored and bounded; screen<->world round-trips to float
    /// precision without ever mutating the document.
    #[test]
    fn zoom_is_anchored_bounded_and_finite_safe() {
        let mut canvas = InkCanvas::new(1);
        let anchor = Point::new(320.0, 180.0);
        let world = canvas.screen_to_world(anchor);
        assert!(canvas.zoom_at(anchor, 4.0));
        let pinned = canvas.screen_to_world(anchor);
        assert!((pinned.x - world.x).abs() < 1e-9);
        assert!((pinned.y - world.y).abs() < 1e-9);
        assert_eq!(canvas.scale(), 4.0);
        assert!(canvas.zoom_at(anchor, 1e12));
        assert_eq!(canvas.scale(), canvas.scale_bounds().1, "clamped to max");
        assert!(!canvas.zoom_at(Point::new(f64::NAN, 0.0), 2.0));
        assert_eq!(
            canvas.scale(),
            canvas.scale_bounds().1,
            "invalid is a no-op"
        );

        let point = Point::new(12.5, -7.25);
        let round = canvas.screen_to_world(canvas.world_to_screen(point));
        assert!((round.x - point.x).abs() < 1e-9);
        assert!((round.y - point.y).abs() < 1e-9);
    }

    /// The resident window follows the page but every page keeps its strokes.
    #[test]
    fn virtualization_moves_the_window_but_keeps_all_strokes() {
        let mut canvas = InkCanvas::new(5);
        let pages: Vec<_> = (0..5).map(|i| canvas.page_at(i).unwrap()).collect();
        for page in &pages {
            canvas.set_current_page(*page);
            canvas.begin_stroke(Point::new(1.0, 1.0));
            canvas.commit_stroke();
        }
        let baseline = canvas.fingerprint();
        canvas.set_current_page(pages[4]);
        assert_eq!(canvas.resident_pages(), vec![pages[3], pages[4]]);
        assert_eq!(canvas.resident_stroke_count(), 2);
        assert_eq!(canvas.total_stroke_count(), 5);
        assert_eq!(canvas.fingerprint(), baseline);
    }
}
