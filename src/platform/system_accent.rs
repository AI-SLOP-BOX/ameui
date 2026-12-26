//! OS system accent color discovery contract.
//!
//! Covers Windows DWM / UISettings, macOS `NSColor.controlAccentColor`,
//! Linux XDG Desktop Portal `org.freedesktop.appearance.accent-color`, and
//! Android Material You accent colors.

/// RGBA8 representation of the OS accent color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccentColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl AccentColorRgba {
    /// Constructs an opaque RGBA8 accent color.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Formats the color as an uppercase hex string (`#RRGGBB` when opaque, `#RRGGBBAA` otherwise).
    #[must_use]
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }
}

/// Event emitted when the user changes the OS accent color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemAccentEvent {
    pub color: Option<AccentColorRgba>,
}

/// Host backend contract for querying the OS system accent color.
pub trait SystemAccentBackend {
    /// Returns the current OS accent color, if exposed by the platform.
    fn accent_color(&self) -> Option<AccentColorRgba>;
}

/// Default no-op backend returning `None`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSystemAccentBackend;

impl SystemAccentBackend for NoopSystemAccentBackend {
    fn accent_color(&self) -> Option<AccentColorRgba> {
        None
    }
}

/// Tracks OS accent color transitions and emits events only on change.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemAccentTracker {
    current: Option<AccentColorRgba>,
}

impl SystemAccentTracker {
    /// Returns the last tracked OS accent color, if any.
    #[must_use]
    pub const fn current(&self) -> Option<AccentColorRgba> {
        self.current
    }

    /// Updates the cached accent color and returns an event only when it changed.
    pub fn update(&mut self, next: Option<AccentColorRgba>) -> Option<SystemAccentEvent> {
        if self.current == next {
            return None;
        }
        self.current = next;
        Some(SystemAccentEvent { color: next })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_accent_color_changes() {
        assert_eq!(NoopSystemAccentBackend.accent_color(), None);

        let mut tracker = SystemAccentTracker::default();
        let blue = AccentColorRgba::rgb(0, 122, 255);
        assert_eq!(blue.to_hex(), "#007AFF");
        assert_eq!(
            AccentColorRgba {
                r: 0,
                g: 122,
                b: 255,
                a: 128,
            }
            .to_hex(),
            "#007AFF80"
        );
        assert_eq!(
            tracker.update(Some(blue)),
            Some(SystemAccentEvent { color: Some(blue) })
        );
        assert_eq!(tracker.current(), Some(blue));
        assert_eq!(tracker.update(Some(blue)), None);
        assert_eq!(
            tracker.update(None),
            Some(SystemAccentEvent { color: None })
        );
        assert_eq!(tracker.current(), None);
    }
}
