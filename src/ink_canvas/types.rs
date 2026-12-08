//! a host concern). The module performs no I/O, spawns no threads and reads no
//! clock.


/// Default lower zoom bound (host-supplied bounds are clamped into this range
/// via the constructor's validation, not silently ignored).

pub const DEFAULT_MIN_SCALE: f64 = 0.05;
/// Default upper zoom bound.
pub const DEFAULT_MAX_SCALE: f64 = 64.0;
/// Default number of neighbouring pages kept resident on each side.
pub const DEFAULT_RESIDENT_RADIUS: usize = 1;
