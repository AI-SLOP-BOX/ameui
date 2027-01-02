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

impl GamepadNavCommand {
    /// Returns `true` for cardinal focus-movement commands.
    #[must_use]
    pub const fn is_directional(self) -> bool {
        matches!(
            self,
            Self::FocusUp | Self::FocusDown | Self::FocusLeft | Self::FocusRight
        )
    }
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

impl StickNavConfig {
    /// Returns `deadzone` clamped to `0.0..=1.0`, falling back to `0.5` if non-finite.
    #[must_use]
    pub fn sanitized_deadzone(self) -> f32 {
        if self.deadzone.is_finite() {
            self.deadzone.clamp(0.0, 1.0)
        } else {
            Self::default().deadzone
        }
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
///
/// Non-finite axes safely return `None`.
#[must_use]
pub fn map_stick_to_nav(x: f32, y: f32, config: StickNavConfig) -> Option<GamepadNavCommand> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let abs_x = x.abs();
    let abs_y = y.abs();
    let mag = abs_x.max(abs_y);
    if mag == 0.0 || mag < config.sanitized_deadzone() {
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
pub trait GamepadNavBackend: Send + Sync {
    /// Polls the next queued navigation command, if any.
    fn poll_command(&self) -> Option<GamepadNavCommand>;
}

type HostGamepadNavBackend = std::sync::Arc<dyn GamepadNavBackend>;

static HOST_GAMEPAD_NAV_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostGamepadNavBackend>>,
> = std::sync::OnceLock::new();

fn host_gamepad_nav_slot() -> &'static std::sync::Mutex<Option<HostGamepadNavBackend>> {
    HOST_GAMEPAD_NAV_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_gamepad_nav_backend() -> Option<HostGamepadNavBackend> {
    let slot = host_gamepad_nav_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host gamepad navigation backend (for example an
/// evdev, XInput, Android `InputDevice`, or GameController shim). Registering
/// `None` clears the host backend, causing [`NativeGamepadNavBackend`] to
/// return `None`.
pub fn register_host_gamepad_nav_backend(backend: Option<std::sync::Arc<dyn GamepadNavBackend>>) {
    if let Ok(mut slot) = host_gamepad_nav_slot().lock() {
        *slot = backend;
    }
}

/// Native gamepad navigation backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards command polling.
/// - No adapter registered: returns `None`, matching [`NoopGamepadNavBackend`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeGamepadNavBackend;

impl GamepadNavBackend for NativeGamepadNavBackend {
    fn poll_command(&self) -> Option<GamepadNavCommand> {
        host_gamepad_nav_backend().and_then(|backend| backend.poll_command())
    }
}

/// Default no-op backend when no gamepad adapter is active.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopGamepadNavBackend;

impl GamepadNavBackend for NoopGamepadNavBackend {
    fn poll_command(&self) -> Option<GamepadNavCommand> {
        None
    }
}

/// Deterministic command queue fed by host adapters (evdev, XInput, Android
/// `InputDevice`, GameController). Button/axis events are mapped into navigation
/// commands and drained in order by [`GamepadNavBackend::poll_command`].
#[derive(Debug, Default)]
pub struct GamepadNavQueue {
    commands: std::sync::Mutex<std::collections::VecDeque<GamepadNavCommand>>,
    stick: StickNavConfig,
    last_axis_direction: Option<GamepadNavCommand>,
    last_axis_repeat_ms: Option<u64>,
    repeat_interval_ms: u64,
}

impl Clone for GamepadNavQueue {
    fn clone(&self) -> Self {
        Self {
            commands: std::sync::Mutex::new(
                self.commands.lock().map(|c| c.clone()).unwrap_or_default(),
            ),
            stick: self.stick,
            last_axis_direction: self.last_axis_direction,
            last_axis_repeat_ms: self.last_axis_repeat_ms,
            repeat_interval_ms: self.repeat_interval_ms,
        }
    }
}

impl GamepadNavQueue {
    /// Creates an empty queue with the default stick deadzone.
    #[must_use]
    pub fn new() -> Self {
        Self {
            commands: std::sync::Mutex::new(std::collections::VecDeque::new()),
            stick: StickNavConfig::default(),
            last_axis_direction: None,
            last_axis_repeat_ms: None,
            repeat_interval_ms: 150,
        }
    }

    /// Overrides the analog-stick deadzone configuration.
    #[must_use]
    pub fn with_stick_config(mut self, config: StickNavConfig) -> Self {
        self.stick = config;
        self
    }

    /// Sets the minimum interval between repeated analog-axis moves.
    #[must_use]
    pub fn with_repeat_interval_ms(mut self, interval_ms: u64) -> Self {
        self.repeat_interval_ms = interval_ms;
        self
    }

    /// Handles a button press event and queues its navigation command.
    pub fn handle_button_press(&mut self, button: GamepadButton) -> GamepadNavCommand {
        let command = map_button_to_nav(button);
        if let Ok(mut commands) = self.commands.lock() {
            commands.push_back(command);
        }
        command
    }

    /// Handles an analog stick sample at `now_ms`, queueing a directional move
    /// only when the direction changes or the repeat interval elapsed.
    pub fn handle_stick(&mut self, x: f32, y: f32, now_ms: u64) -> Option<GamepadNavCommand> {
        let direction = map_stick_to_nav(x, y, self.stick)?;
        if self.last_axis_direction == Some(direction) {
            if let Some(last) = self.last_axis_repeat_ms
                && now_ms.saturating_sub(last) < self.repeat_interval_ms
            {
                return None;
            }
        }
        self.last_axis_direction = Some(direction);
        self.last_axis_repeat_ms = Some(now_ms);
        if let Ok(mut commands) = self.commands.lock() {
            commands.push_back(direction);
        }
        Some(direction)
    }

    /// Resets analog-stick repeat state (call when the stick returns to center).
    pub fn release_stick(&mut self) {
        self.last_axis_direction = None;
        self.last_axis_repeat_ms = None;
    }

    /// Returns the number of pending commands.
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands.lock().map_or(0, |commands| commands.len())
    }

    /// Returns `true` when no commands are queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl GamepadNavBackend for GamepadNavQueue {
    fn poll_command(&self) -> Option<GamepadNavCommand> {
        self.commands.lock().ok()?.pop_front()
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
        assert!(!GamepadNavCommand::Activate.is_directional());
        assert!(GamepadNavCommand::FocusLeft.is_directional());
        assert_eq!(
            map_button_to_nav(GamepadButton::East),
            GamepadNavCommand::Cancel
        );

        let cfg = StickNavConfig::default();
        assert_eq!(map_stick_to_nav(0.2, -0.3, cfg), None);
        assert_eq!(map_stick_to_nav(f32::NAN, 0.9, cfg), None);
        assert_eq!(map_stick_to_nav(0.9, f32::INFINITY, cfg), None);
        assert_eq!(
            StickNavConfig { deadzone: f32::NAN }.sanitized_deadzone(),
            0.5
        );
        assert_eq!(
            map_stick_to_nav(-0.8, 0.1, cfg),
            Some(GamepadNavCommand::FocusLeft)
        );
        assert_eq!(
            map_stick_to_nav(0.2, 0.9, cfg),
            Some(GamepadNavCommand::FocusDown)
        );

        let noop = NoopGamepadNavBackend;
        assert_eq!(noop.poll_command(), None);
    }

    #[test]
    fn queue_maps_button_events_and_repeats_analog_navigation() {
        let mut queue = GamepadNavQueue::new().with_repeat_interval_ms(100);
        assert!(queue.is_empty());
        assert_eq!(
            queue.handle_button_press(GamepadButton::DPadLeft),
            GamepadNavCommand::FocusLeft
        );
        assert_eq!(
            queue.handle_button_press(GamepadButton::South),
            GamepadNavCommand::Activate
        );
        assert_eq!(queue.poll_command(), Some(GamepadNavCommand::FocusLeft));
        assert_eq!(queue.poll_command(), Some(GamepadNavCommand::Activate));
        assert_eq!(queue.poll_command(), None);
        assert!(queue.is_empty());

        assert_eq!(queue.handle_stick(0.1, 0.1, 0), None);
        assert_eq!(
            queue.handle_stick(0.0, 0.9, 100),
            Some(GamepadNavCommand::FocusDown)
        );
        // Repeats suppressed until the interval elapses.
        assert_eq!(queue.handle_stick(0.0, 0.9, 150), None);
        assert_eq!(
            queue.handle_stick(0.0, 0.9, 200),
            Some(GamepadNavCommand::FocusDown)
        );
        // Direction change fires immediately.
        assert_eq!(
            queue.handle_stick(-0.9, 0.0, 210),
            Some(GamepadNavCommand::FocusLeft)
        );
        queue.release_stick();
        assert_eq!(queue.len(), 3);
        assert_eq!(queue.poll_command(), Some(GamepadNavCommand::FocusDown));
        assert_eq!(queue.poll_command(), Some(GamepadNavCommand::FocusDown));
        assert_eq!(queue.poll_command(), Some(GamepadNavCommand::FocusLeft));
        assert_eq!(queue.poll_command(), None);
        assert_eq!(queue.handle_stick(f32::NAN, 0.5, 300), None);
    }

    #[test]
    fn host_gamepad_backend_can_re_register_during_poll_without_deadlock() {
        struct Reentrant;
        impl GamepadNavBackend for Reentrant {
            fn poll_command(&self) -> Option<GamepadNavCommand> {
                register_host_gamepad_nav_backend(None);
                Some(GamepadNavCommand::FocusUp)
            }
        }
        register_host_gamepad_nav_backend(Some(std::sync::Arc::new(Reentrant)));
        assert_eq!(
            NativeGamepadNavBackend.poll_command(),
            Some(GamepadNavCommand::FocusUp)
        );
        register_host_gamepad_nav_backend(None);
        assert_eq!(NativeGamepadNavBackend.poll_command(), None);
    }
}
