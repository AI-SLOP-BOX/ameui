/// Computes the physical outer position that centers a `window_w x window_h`
/// window inside a work area given by `(work_area_x, work_area_y, work_area_w,
/// work_area_h)`. All values are physical pixels; the work-area origin may be
/// negative on a multi-monitor setup.
///
/// The result is clamped so the window's top-left never moves before the work
/// area origin (which also keeps it non-negative for an origin at `0,0`) and,
/// whenever the window fits, never extends past the far edge. When the window
/// is larger than the work area, the position collapses to the origin rather
/// than going negative / off-screen.
pub(crate) fn centered_outer_position(
    work_area_x: i32,
    work_area_y: i32,
    work_area_w: u32,
    work_area_h: u32,
    window_w: u32,
    window_h: u32,
) -> (i32, i32) {
    fn axis(origin: i32, area: u32, window: u32) -> i32 {
        let origin = i64::from(origin);
        let area = i64::from(area);
        let window = i64::from(window);
        let centered = origin + (area - window) / 2;
        // `lower` keeps the top-left at or after the work-area origin; `upper`
        // additionally keeps the window inside the far edge when it fits.
        let lower = origin;
        let upper = (origin + area - window).max(lower);
        centered.clamp(lower, upper) as i32
    }

    (
        axis(work_area_x, work_area_w, window_w),
        axis(work_area_y, work_area_h, window_h),
    )
}

#[cfg(test)]
mod centered_outer_position_tests {
    use super::centered_outer_position;

    #[test]
    fn centers_exactly_when_window_fits() {
        assert_eq!(
            centered_outer_position(0, 0, 1000, 800, 400, 300),
            (300, 250)
        );
    }

    #[test]
    fn clamps_to_origin_when_window_is_larger_than_work_area() {
        // Naive centering would produce (-100, -150); the window must instead
        // keep its top-left at the work-area origin.
        assert_eq!(centered_outer_position(0, 0, 800, 600, 1000, 900), (0, 0));
    }

    #[test]
    fn honors_non_zero_work_area_origin() {
        assert_eq!(
            centered_outer_position(100, 50, 900, 700, 300, 200),
            (400, 300)
        );
        // A monitor to the left of the primary one has a negative origin; the
        // center is still relative to that monitor, not the global origin.
        assert_eq!(
            centered_outer_position(-1920, 0, 1920, 1080, 960, 540),
            (-1440, 270)
        );
    }

    #[test]
    fn is_safe_for_zero_sized_inputs() {
        assert_eq!(centered_outer_position(0, 0, 0, 0, 0, 0), (0, 0));
        assert_eq!(centered_outer_position(0, 0, 100, 100, 0, 0), (50, 50));
        assert_eq!(centered_outer_position(0, 0, 0, 0, 100, 100), (0, 0));
    }
}
