//! Low-power mode and thermal state contract for adaptive render quality (#869).

/// OS-reported device thermal throttling severity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ThermalState {
    #[default]
    Nominal,
    Fair,
    Serious,
    Critical,
}

/// Snapshot of device power and thermal constraints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerConstraintState {
    pub is_low_power_mode: bool,
    pub thermal_state: ThermalState,
}

impl ThermalState {
    /// Returns `true` when the OS is actively throttling due to heat.
    #[must_use]
    pub fn is_throttling(self) -> bool {
        matches!(self, Self::Serious | Self::Critical)
    }

    /// Returns a stable lowercase identifier for logs and diagnostics.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nominal => "nominal",
            Self::Fair => "fair",
            Self::Serious => "serious",
            Self::Critical => "critical",
        }
    }
}

impl PowerConstraintState {
    /// Returns `true` when AmeUI should reduce blur radii, shadows, or frame rate.
    pub fn should_reduce_effects(self) -> bool {
        self.is_low_power_mode || self.thermal_state.is_throttling()
    }

    /// Returns `true` when thermal pressure has reached the critical level.
    #[must_use]
    pub fn is_critical(self) -> bool {
        self.thermal_state == ThermalState::Critical
    }
}

/// Tracks the latest `PowerConstraintState` and detects transitions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThermalStateTracker {
    current: PowerConstraintState,
}

impl ThermalStateTracker {
    /// Creates a new tracker initialized to `PowerConstraintState::default()`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the most recently recorded power and thermal snapshot.
    #[must_use]
    pub fn current(&self) -> PowerConstraintState {
        self.current
    }

    /// Updates the snapshot and returns `true` if it changed.
    pub fn update(&mut self, next: PowerConstraintState) -> bool {
        if self.current == next {
            return false;
        }
        self.current = next;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_effect_reduction_when_low_power_or_hot() {
        assert!(!PowerConstraintState::default().should_reduce_effects());
        assert!(
            PowerConstraintState {
                is_low_power_mode: true,
                thermal_state: ThermalState::Nominal
            }
            .should_reduce_effects()
        );
        assert!(
            PowerConstraintState {
                is_low_power_mode: false,
                thermal_state: ThermalState::Serious
            }
            .should_reduce_effects()
        );
        assert!(
            !PowerConstraintState {
                is_low_power_mode: false,
                thermal_state: ThermalState::Fair
            }
            .should_reduce_effects()
        );
    }

    #[test]
    fn exposes_thermal_labels_and_tracks_transitions() {
        assert_eq!(ThermalState::Nominal.as_str(), "nominal");
        assert_eq!(ThermalState::Fair.as_str(), "fair");
        assert_eq!(ThermalState::Serious.as_str(), "serious");
        assert_eq!(ThermalState::Critical.as_str(), "critical");
        assert!(!ThermalState::Fair.is_throttling());
        assert!(ThermalState::Critical.is_throttling());

        let mut tracker = ThermalStateTracker::new();
        assert!(!tracker.update(PowerConstraintState::default()));

        let critical = PowerConstraintState {
            is_low_power_mode: false,
            thermal_state: ThermalState::Critical,
        };
        assert!(critical.is_critical());
        assert!(tracker.update(critical));
        assert!(!tracker.update(critical));
        assert_eq!(tracker.current(), critical);
    }
}
