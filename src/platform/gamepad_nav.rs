//! Optional gamepad / controller focus-navigation contract.
//!
//! Maps D-pad, analog stick axes, and primary action buttons into
//! UI focus navigation commands for media centers, TV, handheld, and kiosk UIs.

/// High-level navigation command derived from gamepad input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamepadNavCommand {
    FocusUp,
    FocusDown,
    FocusLeft,
    FocusRight,
    Activate,
    Cancel,
    Menu,
}

/// Raw gamepad button identifiers relevant to UI navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GamepadButton {
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    South,
    East,
    Start,
}

/// Analog stick axis mapping configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickNavConfig {
    /// Absolute deflection threshold in `0.0..=1.0` required to trigger a move.
    pub deadzone: f32,
}

impl Default for StickNavConfig {
    fn default() -> Self {
        Self { deadzone: 0.5 }
    }
}

/// Maps a pressed gamepad button to a UI navigation command.
#[must_use]
pub const fn map_button_to_nav(button: GamepadButton) -> GamepadNavCommand {
    match button {
        GamepadButton::DPadUp => GamepadNavCommand::FocusUp,
        GamepadButton::DPadDown => GamepadNavCommand::FocusDown,
        GamepadButton::DPadLeft => GamepadNavCommand::FocusLeft,
        GamepadButton::DPadRight => GamepadNavCommand::FocusRight,
        GamepadButton::South => GamepadNavCommand::Activate,
        GamepadButton::East => GamepadNavCommand::Cancel,
        GamepadButton::Start => GamepadNavCommand::Menu,
    }
}

/// Maps analog stick `(x, y)` axes (`-1.0..=1.0`, `+y` down) into a cardinal
/// focus move when deflection exceeds `config.deadzone`.
#[must_use]
pub fn map_stick_to_nav(x: f32, y: f32, config: StickNavConfig) -> Option<GamepadNavCommand> {
    let abs_x = x.abs();
    let abs_y = y.abs();
    if abs_x.max(abs_y) < config.deadzone {
        return None;
    }
    if abs_x >= abs_y {
        Some(if x > 0.0 {
            GamepadNavCommand::FocusRight
        } else {
            GamepadNavCommand::FocusLeft
        })
    } else {
        Some(if y > 0.0 {
            GamepadNavCommand::FocusDown
        } else {
            GamepadNavCommand::FocusUp
        })
    }
}

/// Adapter contract for forwarding gamepad navigation events from a host backend.
pub trait GamepadNavBackend {
    /// Polls the next queued navigation command, if any.
    fn poll_command(&mut self) -> Option<GamepadNavCommand>;
}

/// Default no-op backend when no gamepad adapter is active.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopGamepadNavBackend;

impl GamepadNavBackend for NoopGamepadNavBackend {
    fn poll_command(&mut self) -> Option<GamepadNavCommand> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_buttons_and_analog_stick_with_deadzone() {
        assert_eq!(
            map_button_to_nav(GamepadButton::South),
            GamepadNavCommand::Activate
        );
        assert_eq!(
            map_button_to_nav(GamepadButton::East),
            GamepadNavCommand::Cancel
        );

        let cfg = StickNavConfig::default();
        assert_eq!(map_stick_to_nav(0.2, -0.3, cfg), None);
        assert_eq!(
            map_stick_to_nav(-0.8, 0.1, cfg),
            Some(GamepadNavCommand::FocusLeft)
        );
        assert_eq!(
            map_stick_to_nav(0.2, 0.9, cfg),
            Some(GamepadNavCommand::FocusDown)
        );

        let mut noop = NoopGamepadNavBackend;
        assert_eq!(noop.poll_command(), None);
    }
}
