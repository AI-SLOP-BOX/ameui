pub use super::*;

impl ScrollPhysics {
    /// A touch-oriented profile with a longer glide than desktop wheel input.
    /// The same profile is used on iOS and Android until device-specific
    /// measurements justify separate defaults.
    pub const fn mobile() -> Self {
        Self {
            delta_scale: 1.0,
            velocity_blend: 0.42,
            decay_seconds: 0.48,
            stop_velocity: 7.0,
            max_velocity: 6000.0,
        }
    }

    pub const fn for_platform(platform: DesktopPlatform) -> Self {
        match platform {
            DesktopPlatform::MacOs => Self {
                delta_scale: 1.0,
                velocity_blend: 0.58,
                decay_seconds: 0.38,
                stop_velocity: 8.0,
                max_velocity: 5000.0,
            },
            DesktopPlatform::Windows => Self {
                delta_scale: 1.0,
                velocity_blend: 0.68,
                decay_seconds: 0.22,
                stop_velocity: 14.0,
                max_velocity: 4200.0,
            },
            DesktopPlatform::Ios => Self::mobile(),
            DesktopPlatform::Linux | DesktopPlatform::Other => Self {
                delta_scale: 1.0,
                velocity_blend: 0.62,
                decay_seconds: 0.28,
                stop_velocity: 10.0,
                max_velocity: 4500.0,
            },
        }
    }

    pub const fn current() -> Self {
        #[cfg(any(target_os = "ios", target_os = "android"))]
        {
            Self::mobile()
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            Self::for_platform(DesktopPlatform::current())
        }
    }

    pub(crate) fn normalized(self) -> Self {
        Self {
            delta_scale: finite_clamp(self.delta_scale, 0.1, 4.0, 1.0),
            velocity_blend: finite_clamp(self.velocity_blend, 0.0, 1.0, 0.62),
            decay_seconds: finite_clamp(self.decay_seconds, 0.05, 2.0, 0.28),
            stop_velocity: finite_clamp(self.stop_velocity, 1.0, 200.0, 10.0),
            max_velocity: finite_clamp(self.max_velocity, 100.0, 20_000.0, 4500.0),
        }
    }
}

pub fn finite_clamp(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if !value.is_finite() || !min.is_finite() || !max.is_finite() {
        return fallback;
    }
    let (lo, hi) = (min.min(max), min.max(max));
    value.clamp(lo, hi)
}

impl DesktopPlatform {
    pub const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "ios")]
        {
            Self::Ios
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "ios",
            target_os = "windows",
            target_os = "linux"
        )))]
        {
            Self::Other
        }
    }

    pub const fn is_primary_modifier(self, modifiers: KeyModifiers) -> bool {
        match self {
            Self::MacOs | Self::Ios => modifiers.super_key,
            Self::Windows | Self::Linux | Self::Other => modifiers.control,
        }
    }

    /// macOS users expect Option+Arrow for word movement; Windows and Linux
    /// conventionally use Control+Arrow.
    pub const fn is_word_modifier(self, modifiers: KeyModifiers) -> bool {
        match self {
            Self::MacOs | Self::Ios => modifiers.alt,
            Self::Windows | Self::Linux | Self::Other => modifiers.control,
        }
    }
}

impl FileDialogFilter {
    pub fn new(name: impl Into<String>, extensions: &[&str]) -> Self {
        Self {
            name: name.into(),
            extensions: extensions.iter().map(|s| s.to_string()).collect(),
        }
    }
}

/// Test-only one-shot overrides for the file and folder dialogs.
///
/// Setting an override makes the next matching native dialog return the
/// scripted result instead of prompting the user. Overrides are consumed
/// once: a second call without setting the override again uses the real
/// dialog. Intended for headless UI tests where blocking on a human-driven
/// dialog is not possible; do not rely on these in production code.
///
/// Tests that exercise dialogs in parallel within one process should set
/// their scripted result immediately before triggering the action that
/// opens the dialog.
pub mod test_hooks {
    use std::path::PathBuf;
    use std::sync::Mutex;

    static NEXT_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
    static NEXT_SAVE: Mutex<Option<PathBuf>> = Mutex::new(None);
    static NEXT_FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

    /// Next `pick_file` (or `pick_file_async`) returns `path` without prompting.
    pub fn set_next_file_dialog(path: impl Into<PathBuf>) {
        *NEXT_FILE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(path.into());
    }

    /// Next `save_file` (or `save_file_async`) returns `path` without prompting.
    pub fn set_next_save_dialog(path: impl Into<PathBuf>) {
        *NEXT_SAVE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(path.into());
    }

    /// Next `pick_folder` (or `pick_folder_async`) returns `path` without prompting.
    pub fn set_next_folder_dialog(path: impl Into<PathBuf>) {
        *NEXT_FOLDER
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(path.into());
    }

    /// Clear every scripted override. Useful between tests sharing a process.
    pub fn clear() {
        *NEXT_FILE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = None;
        *NEXT_SAVE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = None;
        *NEXT_FOLDER
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = None;
    }

    pub(crate) fn take_file() -> Option<PathBuf> {
        NEXT_FILE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }

    pub(crate) fn take_save() -> Option<PathBuf> {
        NEXT_SAVE
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }

    pub(crate) fn take_folder() -> Option<PathBuf> {
        NEXT_FOLDER
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take()
    }
}

#[path = "native_file_dialog_impl.rs"]
pub(crate) mod native_file_dialog_impl;
#[path = "native_file_dialog_result.rs"]
mod native_file_dialog_result;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finite_clamp_handles_bounds_swapped_range_and_non_finite() {
        assert_eq!(finite_clamp(5.0, 0.0, 10.0, 1.0), 5.0);
        assert_eq!(finite_clamp(-2.0, 0.0, 10.0, 1.0), 0.0);
        assert_eq!(finite_clamp(12.0, 0.0, 10.0, 1.0), 10.0);
        assert_eq!(finite_clamp(5.0, 10.0, 0.0, 1.0), 5.0);
        assert_eq!(finite_clamp(f32::NAN, 0.0, 10.0, 2.5), 2.5);
        assert_eq!(finite_clamp(f32::INFINITY, 0.0, 10.0, 2.5), 2.5);
        assert_eq!(finite_clamp(5.0, f32::NAN, 10.0, 2.5), 2.5);
    }

    #[test]
    fn scroll_physics_normalized_clamps_out_of_range_and_nan() {
        let clamped = ScrollPhysics {
            delta_scale: 10.0,
            velocity_blend: -1.0,
            decay_seconds: f32::NAN,
            stop_velocity: 0.0,
            max_velocity: 50_000.0,
        }
        .normalized();
        assert_eq!(clamped.delta_scale, 4.0);
        assert_eq!(clamped.velocity_blend, 0.0);
        assert_eq!(clamped.decay_seconds, 0.28);
        assert_eq!(clamped.stop_velocity, 1.0);
        assert_eq!(clamped.max_velocity, 20_000.0);
    }

    #[test]
    fn desktop_platform_modifiers_follow_os_conventions() {
        let cmd = KeyModifiers {
            super_key: true,
            ..KeyModifiers::default()
        };
        let ctrl = KeyModifiers {
            control: true,
            ..KeyModifiers::default()
        };
        let alt = KeyModifiers {
            alt: true,
            ..KeyModifiers::default()
        };
        assert!(DesktopPlatform::MacOs.is_primary_modifier(cmd));
        assert!(!DesktopPlatform::MacOs.is_primary_modifier(ctrl));
        assert!(DesktopPlatform::MacOs.is_word_modifier(alt));
        assert!(DesktopPlatform::Linux.is_primary_modifier(ctrl));
        assert!(DesktopPlatform::Linux.is_word_modifier(ctrl));
        assert!(DesktopPlatform::Windows.is_primary_modifier(ctrl));
        assert!(DesktopPlatform::Windows.is_word_modifier(ctrl));
    }

    #[test]
    fn file_dialog_filter_new_converts_extensions() {
        let filter = FileDialogFilter::new("Images", &["png", "jpg"]);
        assert_eq!(filter.name, "Images");
        assert_eq!(filter.extensions, vec!["png", "jpg"]);
    }
}
