//! Touch-pressure normalization pin, split for the 800-line budget.

use super::normalize_touch_pressure;

#[test]
fn native_touch_force_is_normalized_without_inventing_missing_values() {
    assert_eq!(
        normalize_touch_pressure(winit::event::Force::Calibrated {
            force: 2.0,
            max_possible_force: 4.0,
            altitude_angle: None,
        }),
        Some(0.5)
    );
    assert_eq!(
        normalize_touch_pressure(winit::event::Force::Normalized(1.4)),
        Some(1.0)
    );
    assert_eq!(
        normalize_touch_pressure(winit::event::Force::Calibrated {
            force: 2.0,
            max_possible_force: 0.0,
            altitude_angle: None,
        }),
        None
    );
}
