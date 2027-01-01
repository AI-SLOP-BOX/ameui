//! Shared keyboard nudge policy (#3177).
//!
//! Editors across AmeUI (canvas selection, tables, lists, numeric controls)
//! want one convention for arrow-key nudging: a plain arrow moves the selection
//! by `step` (default 1px), `Shift` multiplies the step (default 10x), and a
//! fine modifier moves by `fine_step` (default 0.1). This module holds the pure,
//! finite-safe arithmetic so every caller shares the same semantics.

/// Default plain-arrow nudge step in logical pixels.
pub const DEFAULT_NUDGE_STEP: f64 = 1.0;
/// Default fine nudge step (e.g. Alt/Option + arrow).
pub const DEFAULT_NUDGE_FINE_STEP: f64 = 0.1;
/// Default multiplier applied when `Shift` is held.
pub const DEFAULT_NUDGE_SHIFT_MULTIPLIER: f64 = 10.0;

/// One arrow-key direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NudgeDirection {
    Left,
    Right,
    Up,
    Down,
}

impl NudgeDirection {
    /// Signed unit delta along the axis (`Right`/`Down` positive).
    pub const fn sign(self) -> f64 {
        match self {
            Self::Left | Self::Up => -1.0,
            Self::Right | Self::Down => 1.0,
        }
    }

    /// True for horizontal arrows.
    pub const fn is_horizontal(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// Validated nudge configuration. Invalid (non-finite or negative) values
/// fall back to the defaults so a bad configuration never breaks nudging.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NudgeSpec {
    pub step: f64,
    pub fine_step: f64,
    pub shift_multiplier: f64,
}

impl Default for NudgeSpec {
    fn default() -> Self {
        Self {
            step: DEFAULT_NUDGE_STEP,
            fine_step: DEFAULT_NUDGE_FINE_STEP,
            shift_multiplier: DEFAULT_NUDGE_SHIFT_MULTIPLIER,
        }
    }
}

impl NudgeSpec {
    /// Builds a validated spec, replacing non-finite/negative fields with the
    /// defaults.
    pub fn new(step: f64, fine_step: f64, shift_multiplier: f64) -> Self {
        let defaults = Self::default();
        Self {
            step: if step.is_finite() && step >= 0.0 {
                step
            } else {
                defaults.step
            },
            fine_step: if fine_step.is_finite() && fine_step >= 0.0 {
                fine_step
            } else {
                defaults.fine_step
            },
            shift_multiplier: if shift_multiplier.is_finite() && shift_multiplier >= 0.0 {
                shift_multiplier
            } else {
                defaults.shift_multiplier
            },
        }
    }
}

/// Signed nudge delta for a key press. `Shift` multiplies the base step (or
/// the fine step when `fine` is also held); `fine` selects `fine_step`.
pub fn nudge_delta(direction: NudgeDirection, shift: bool, fine: bool, spec: &NudgeSpec) -> f64 {
    let base = if fine { spec.fine_step } else { spec.step };
    let magnitude = if shift {
        base * spec.shift_multiplier
    } else {
        base
    };
    let delta = direction.sign() * magnitude;
    if delta.is_finite() { delta } else { 0.0 }
}

/// Applies a nudge to `current`, failing closed on non-finite input.
pub fn apply_nudge(
    current: f64,
    direction: NudgeDirection,
    shift: bool,
    fine: bool,
    spec: &NudgeSpec,
) -> f64 {
    if !current.is_finite() {
        return 0.0;
    }
    let next = current + nudge_delta(direction, shift, fine, spec);
    if next.is_finite() { next } else { current }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (#3177): arrow moves 1px, Shift+arrow moves 10px, fine moves 0.1.
    #[test]
    fn arrow_shift_and_fine_nudge_steps() {
        let spec = NudgeSpec::default();
        assert_eq!(nudge_delta(NudgeDirection::Right, false, false, &spec), 1.0);
        assert_eq!(nudge_delta(NudgeDirection::Left, false, false, &spec), -1.0);
        assert_eq!(nudge_delta(NudgeDirection::Right, true, false, &spec), 10.0);
        assert_eq!(nudge_delta(NudgeDirection::Up, true, false, &spec), -10.0);
        assert!((nudge_delta(NudgeDirection::Right, false, true, &spec) - 0.1).abs() < 1e-9);
        assert_eq!(
            apply_nudge(5.0, NudgeDirection::Right, false, false, &spec),
            6.0
        );
        assert_eq!(
            apply_nudge(5.0, NudgeDirection::Down, true, false, &spec),
            15.0
        );
    }

    #[test]
    fn nudge_invalid_config_and_inputs_fail_closed() {
        let spec = NudgeSpec::new(f64::NAN, -1.0, f64::INFINITY);
        assert_eq!(spec.step, DEFAULT_NUDGE_STEP);
        assert_eq!(spec.fine_step, DEFAULT_NUDGE_FINE_STEP);
        assert_eq!(spec.shift_multiplier, DEFAULT_NUDGE_SHIFT_MULTIPLIER);
        assert_eq!(
            apply_nudge(f64::NAN, NudgeDirection::Right, false, false, &spec),
            0.0
        );
        assert_eq!(
            apply_nudge(f64::MAX, NudgeDirection::Right, true, false, &spec),
            f64::MAX
        );
    }
}
