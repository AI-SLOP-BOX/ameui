use super::*;

/// Picture-in-Picture backend selection policy (#2616).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PipMode {
    /// Platform default: OS-native PiP where available (macOS, Windows, iOS,
    /// Android) and the built-in floating window on Linux.
    #[default]
    Auto,
    /// Force the OS-native PiP API; unsupported hosts return
    /// [`PipError::Unsupported`].
    Native,
    /// Use an application-provided or host-registered backend, overriding the
    /// platform default even where native PiP exists.
    Custom,
}

/// Logical size constraint (`width` × `height` in logical pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipSize {
    pub width: u32,
    pub height: u32,
}

impl PipSize {
    /// Returns `true` when both dimensions are strictly positive.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// Action button exposed inside the PiP surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipAction {
    PlayPause,
    Mute,
    RestoreToWindow,
    Close,
    /// Application-defined action identifier.
    Custom(String),
}

/// Extended PiP options: aspect ratio, size constraints, and action buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PipOptions {
    pub aspect_ratio: PipAspectRatio,
    pub min_size: Option<PipSize>,
    pub max_size: Option<PipSize>,
    pub initial_size: Option<PipSize>,
    pub actions: Vec<PipAction>,
}

impl Default for PipOptions {
    fn default() -> Self {
        Self {
            aspect_ratio: PipAspectRatio::default(),
            min_size: Some(PipSize {
                width: 160,
                height: 90,
            }),
            max_size: None,
            initial_size: Some(PipSize {
                width: 320,
                height: 180,
            }),
            actions: vec![
                PipAction::PlayPause,
                PipAction::RestoreToWindow,
                PipAction::Close,
            ],
        }
    }
}

impl PipOptions {
    /// Validates the aspect ratio, sizes, and custom action identifiers.
    pub fn validate(&self) -> Result<(), PipError> {
        if !self.aspect_ratio.is_valid() {
            return Err(PipError::InvalidAspectRatio);
        }
        if self.min_size.is_some_and(|s| !s.is_valid())
            || self.max_size.is_some_and(|s| !s.is_valid())
            || self.initial_size.is_some_and(|s| !s.is_valid())
        {
            return Err(PipError::Backend(
                "PiP size constraints must be positive".to_string(),
            ));
        }
        if let (Some(min), Some(max)) = (self.min_size, self.max_size) {
            if min.width > max.width || min.height > max.height {
                return Err(PipError::Backend(
                    "PiP min_size exceeds max_size".to_string(),
                ));
            }
        }
        if self
            .actions
            .iter()
            .any(|action| matches!(action, PipAction::Custom(id) if id.trim().is_empty()))
        {
            return Err(PipError::Backend(
                "PiP custom action id must not be empty".to_string(),
            ));
        }
        Ok(())
    }
}

/// Events emitted by a PiP backend towards the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PipEvent {
    StateChanged(PipState),
    PlayPause,
    MuteChanged(bool),
    RestoreRequested,
    CloseRequested,
    Action(String),
}

/// Application callback receiving PiP events.
pub type PipEventListener = std::sync::Arc<dyn Fn(PipEvent) + Send + Sync>;

/// Presentation chosen for Linux PiP windows (#2616).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipPresentation {
    /// Owned always-on-top borderless mini window (X11, or Wayland with a
    /// compositor that supports toplevel placement).
    NativeWindow,
    /// Client-side floating overlay drawn inside the main app surface.
    InAppOverlay,
}

/// Selects the Linux PiP presentation. X11 supports `_NET_WM_STATE_ABOVE` and
/// arbitrary placement, so it uses a native mini window. Wayland forbids
/// client-side placement/always-on-top, so it falls back to the in-app overlay
/// unless the compositor advertises toplevel positioning support.
#[must_use]
pub const fn linux_pip_presentation(
    is_wayland: bool,
    compositor_supports_toplevel_positioning: bool,
) -> PipPresentation {
    if !is_wayland || compositor_supports_toplevel_positioning {
        PipPresentation::NativeWindow
    } else {
        PipPresentation::InAppOverlay
    }
}

/// Which screen corner a floating PiP window is snapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PipCorner {
    TopLeft,
    TopRight,
    #[default]
    BottomRight,
    BottomLeft,
}

/// Pure geometry state for the built-in Linux floating PiP window: drag
/// movement, aspect-ratio-locked resizing, corner snapping, and the hover
/// control overlay toggle.
#[derive(Clone, Debug, PartialEq)]
pub struct FloatingPipWindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub aspect_ratio: PipAspectRatio,
    pub corner: PipCorner,
    pub controls_visible: bool,
}

impl FloatingPipWindowState {
    /// Creates a floating window anchored to a corner of `screen_width` ×
    /// `screen_height` with the requested aspect ratio and base width.
    #[must_use]
    pub fn new(
        screen_width: f32,
        screen_height: f32,
        aspect_ratio: PipAspectRatio,
        width: f32,
        corner: PipCorner,
    ) -> Self {
        let ratio = aspect_ratio.as_f32().unwrap_or(16.0 / 9.0);
        let width = width.max(1.0);
        let height = (width / ratio).max(1.0);
        let mut state = Self {
            x: 0.0,
            y: 0.0,
            width,
            height,
            aspect_ratio,
            corner,
            controls_visible: false,
        };
        state.snap_to_corner(screen_width, screen_height, corner);
        state
    }

    /// Snaps the window to `corner` with a 16px screen margin.
    pub fn snap_to_corner(&mut self, screen_width: f32, screen_height: f32, corner: PipCorner) {
        const MARGIN: f32 = 16.0;
        self.corner = corner;
        self.x = match corner {
            PipCorner::TopLeft | PipCorner::BottomLeft => MARGIN,
            PipCorner::TopRight | PipCorner::BottomRight => {
                (screen_width - self.width - MARGIN).max(0.0)
            }
        };
        self.y = match corner {
            PipCorner::TopLeft | PipCorner::TopRight => MARGIN,
            PipCorner::BottomLeft | PipCorner::BottomRight => {
                (screen_height - self.height - MARGIN).max(0.0)
            }
        };
    }

    /// Moves the window by a drag delta, clamped inside the screen.
    pub fn drag_by(&mut self, dx: f32, dy: f32, screen_width: f32, screen_height: f32) {
        self.x = (self.x + dx).clamp(0.0, (screen_width - self.width).max(0.0));
        self.y = (self.y + dy).clamp(0.0, (screen_height - self.height).max(0.0));
    }

    /// Resizes while preserving the configured aspect ratio, clamped to the
    /// optional min/max sizes and the screen.
    pub fn resize(&mut self, width: f32, screen_width: f32, screen_height: f32) {
        let ratio = self.aspect_ratio.as_f32().unwrap_or(16.0 / 9.0);
        let width = width
            .clamp(1.0, (screen_width).max(1.0))
            .min((screen_height * ratio).max(1.0));
        self.width = width;
        self.height = (width / ratio).max(1.0);
        self.x = self.x.clamp(0.0, (screen_width - self.width).max(0.0));
        self.y = self.y.clamp(0.0, (screen_height - self.height).max(0.0));
    }

    /// Sets hover overlay visibility.
    pub fn set_hover(&mut self, hovered: bool) {
        self.controls_visible = hovered;
    }

    /// Returns `true` when the point lies on the hover control strip.
    #[must_use]
    pub fn controls_hit_test(&self, rel_y: f32) -> bool {
        self.controls_visible && (0.0..=40.0).contains(&rel_y)
    }
}

/// Built-in Linux floating PiP backend: always-on-top, borderless,
/// aspect-ratio-locked window capturing play/pause, restore, and close
/// actions.
#[derive(Debug, Default)]
pub struct FloatingPipBackend {
    inner: std::sync::Mutex<FloatingPipBackendInner>,
}

pub(crate) struct FloatingPipBackendInner {
    state: PipState,
    options: PipOptions,
    listener: Option<PipEventListener>,
}

impl std::fmt::Debug for FloatingPipBackendInner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FloatingPipBackendInner")
            .field("state", &self.state)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl Default for FloatingPipBackendInner {
    fn default() -> Self {
        Self {
            state: PipState::Inactive,
            options: PipOptions::default(),
            listener: None,
        }
    }
}

impl FloatingPipBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl PictureInPictureBackend for FloatingPipBackend {
    fn is_supported(&self) -> bool {
        true
    }

    fn enter_pip(&self, aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
        if !aspect_ratio.is_valid() {
            return Err(PipError::InvalidAspectRatio);
        }
        self.enter_pip_with_options(&PipOptions {
            aspect_ratio,
            ..PipOptions::default()
        })
    }

    fn enter_pip_with_options(&self, options: &PipOptions) -> Result<(), PipError> {
        options.validate()?;
        let listener = {
            let Ok(mut inner) = self.inner.lock() else {
                return Err(PipError::Backend("PiP lock poisoned".to_string()));
            };
            if inner.state.is_active() {
                return Err(PipError::Backend("PiP is already active".to_string()));
            }
            inner.options = options.clone();
            inner.state = PipState::Active;
            inner.listener.clone()
        };
        if let Some(listener) = listener {
            listener(PipEvent::StateChanged(PipState::Active));
        }
        Ok(())
    }

    fn exit_pip(&self) -> Result<(), PipError> {
        let listener = {
            let Ok(mut inner) = self.inner.lock() else {
                return Err(PipError::Backend("PiP lock poisoned".to_string()));
            };
            if !inner.state.is_active() {
                return Err(PipError::Backend("PiP is not active".to_string()));
            }
            inner.state = PipState::Inactive;
            inner.listener.clone()
        };
        if let Some(listener) = listener {
            listener(PipEvent::StateChanged(PipState::Inactive));
        }
        Ok(())
    }

    fn state(&self) -> PipState {
        self.inner
            .lock()
            .map(|i| i.state)
            .unwrap_or(PipState::Inactive)
    }

    fn set_event_listener(&self, listener: Option<PipEventListener>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.listener = listener;
        }
    }

    fn dispatch_action(&self, action: PipAction) -> Result<(), PipError> {
        let listener = {
            let Ok(inner) = self.inner.lock() else {
                return Err(PipError::Backend("PiP lock poisoned".to_string()));
            };
            if !inner.state.is_active() {
                return Err(PipError::Backend("PiP is not active".to_string()));
            }
            if !inner.options.actions.contains(&action) {
                return Err(PipError::Backend(
                    "action is not enabled in PipOptions".to_string(),
                ));
            }
            inner.listener.clone()
        };
        let event = match action {
            PipAction::PlayPause => PipEvent::PlayPause,
            PipAction::Mute => PipEvent::MuteChanged(true),
            PipAction::RestoreToWindow => PipEvent::RestoreRequested,
            PipAction::Close => PipEvent::CloseRequested,
            PipAction::Custom(id) => PipEvent::Action(id),
        };
        if let Some(listener) = listener {
            listener(event);
        }
        Ok(())
    }
}

/// Resolves the PiP backend for `mode` (#2616).
///
/// - [`PipMode::Native`] always picks the OS-native host backend; when no host
///   adapter is registered (including Linux) the backend reports
///   [`PipError::Unsupported`].
/// - [`PipMode::Custom`] prefers the app-supplied backend, falling back to the
///   host-native backend when none is supplied.
/// - [`PipMode::Auto`] uses the built-in floating window on Linux and the
///   native host backend elsewhere.
#[must_use]
pub fn resolve_pip_backend(
    mode: PipMode,
    custom: Option<std::sync::Arc<dyn PictureInPictureBackend>>,
    linux_floating: Option<std::sync::Arc<dyn PictureInPictureBackend>>,
) -> std::sync::Arc<dyn PictureInPictureBackend> {
    match mode {
        PipMode::Custom => {
            custom.unwrap_or_else(|| std::sync::Arc::new(NativePictureInPictureBackend))
        }
        PipMode::Native => std::sync::Arc::new(NativePictureInPictureBackend),
        PipMode::Auto => {
            if cfg!(target_os = "linux") {
                linux_floating.unwrap_or_else(|| std::sync::Arc::new(FloatingPipBackend::new()))
            } else {
                std::sync::Arc::new(NativePictureInPictureBackend)
            }
        }
    }
}
