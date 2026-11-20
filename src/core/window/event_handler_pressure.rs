pub(crate) fn normalize_touch_pressure(force: winit::event::Force) -> Option<f32> {
    let pressure = match force {
        winit::event::Force::Calibrated {
            force,
            max_possible_force,
            ..
        } if max_possible_force.is_finite() && max_possible_force > 0.0 => {
            force / max_possible_force
        }
        winit::event::Force::Normalized(value) => value,
        _ => return None,
    };
    pressure
        .is_finite()
        .then(|| pressure.clamp(0.0, 1.0) as f32)
}
