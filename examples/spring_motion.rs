//! Velocity-carrying spring motion demo (REQ-356).
//!
//! Simulates a drag being released with a flick velocity and a spring
//! pulling it back to rest. The integrator is exact for Underdamped,
//! CriticallyDamped and Overdamped regimes.
//!
//! Run with `cargo run --example spring_motion`.

use ame_ui::motion::spring::Spring;
use ame_ui::motion::spring::SpringDriver;
use std::time::Duration;

fn main() {
    let config = Spring::with_defaults();
    let mut driver = SpringDriver::new(config, 250.0, 0.0);
    // Simulate releasing a dragged card with a 1400 px/s flick.
    driver.release(1400.0, 0.0);

    let dt = Duration::from_millis(16);
    let mut elapsed = 0.0_f32;
    loop {
        let settled = driver.advance(dt);
        elapsed += 0.016;
        if (elapsed * 10.0).fract() < 0.16 {
            println!(
                "t={elapsed:.2}s  x={:>7.1} px  v={:>8.1} px/s",
                driver.position(),
                driver.velocity()
            );
        }
        if settled || elapsed > 3.0 {
            break;
        }
    }
    println!(
        "settled: x={} px, v={} px/s",
        driver.position(),
        driver.velocity()
    );
}
