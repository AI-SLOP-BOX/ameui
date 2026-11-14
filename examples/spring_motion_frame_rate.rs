//! Measures per-frame animation sampling for a spring easing of a split pane,
//! reached by `amec measure` only once this example is present. Prints the
//! measured time step and the easing factor over several animated windows
//! so the user can see whether the spring behaves smoothly at 60 FPS.

use std::time::Duration;

use ame_ui::view::Easing;

fn main() {
    let easing = Easing::Spring {
        damping_ratio_milli: 400,
    };
    let frames = 62;
    let total = Duration::from_millis(600);
    let step = total.as_secs_f32() / frames as f32;

    let mut previous = easing.sample_progress(0.0);
    let mut previous_t = 0.0f32;
    println!("frame,time_ms,pos,velocity_norm,settled");
    for frame in 0..=frames {
        let t = frame as f32 * step / total.as_secs_f32();
        let pos = easing.sample_progress(t);
        let velocity_norm = if frame > 0 {
            (pos - previous) / (t - previous_t).max(f32::EPSILON)
        } else {
            0.0
        };
        println!(
            "{frame},{:.1},{:.6},{:.6},{}",
            t * 600.0,
            pos,
            velocity_norm,
            pos > 1.0
        );
        previous = pos;
        previous_t = t;
    }
}
