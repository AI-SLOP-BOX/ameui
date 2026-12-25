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

impl PowerConstraintState {
    /// Returns `true` when AmeUI should reduce blur radii, shadows, or frame rate.
    pub fn should_reduce_effects(self) -> bool {
        self.is_low_power_mode
            || matches!(
                self.thermal_state,
                ThermalState::Serious | ThermalState::Critical
            )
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
}
