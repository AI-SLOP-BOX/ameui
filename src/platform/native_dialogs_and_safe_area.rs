pub use super::*;

#[cfg(any(target_os = "macos", test))]
fn osascript_dialog_confirmed(stdout: &str) -> bool {
    stdout.lines().any(|line| {
        let Some(rest) = line.trim().strip_prefix("button returned:") else {
            return false;
        };
        let button = rest.split(',').next().unwrap_or(rest).trim();
        button.eq_ignore_ascii_case("OK") || button.eq_ignore_ascii_case("Yes")
    })
}

impl NativeMessageDialog {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            title: None,
            message: message.into(),
            level: MessageDialogLevel::Info,
            buttons: MessageDialogButtons::Ok,
        }
    }

    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn set_level(mut self, level: MessageDialogLevel) -> Self {
        self.level = level;
        self
    }

    pub fn set_buttons(mut self, buttons: MessageDialogButtons) -> Self {
        self.buttons = buttons;
        self
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn level(&self) -> MessageDialogLevel {
        self.level
    }

    pub fn buttons(&self) -> MessageDialogButtons {
        self.buttons
    }

    /// Spawns the dialog asynchronously on a background thread and invokes `on_complete` with true if confirmed (Ok/Yes) or false (Cancel/No/Dismissed).
    pub fn show_async<F>(self, on_complete: F)
    where
        F: FnOnce(bool) + Send + 'static,
    {
        #[cfg(target_arch = "wasm32")]
        {
            on_complete(self.show());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::thread::spawn(move || {
                let result = self.show();
                on_complete(result);
            });
        }
    }

    /// Synchronously prompts the user with the message box. Returns true if confirmed (Ok/Yes), false otherwise.
    pub fn show(&self) -> bool {
        if let Some(handled) =
            super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| h.show_message(self))
        {
            return handled;
        }
        #[cfg(target_os = "macos")]
        {
            let title = self.title.as_deref().unwrap_or("Alert");
            let icon_str = match self.level {
                MessageDialogLevel::Info => "note",
                MessageDialogLevel::Warning => "caution",
                MessageDialogLevel::Error => "stop",
            };
            let buttons_str = match self.buttons {
                MessageDialogButtons::Ok => "buttons {\"OK\"} default button \"OK\"",
                MessageDialogButtons::OkCancel => {
                    "buttons {\"Cancel\", \"OK\"} default button \"OK\" cancel button \"Cancel\""
                }
                MessageDialogButtons::YesNo => {
                    "buttons {\"No\", \"Yes\"} default button \"Yes\" cancel button \"No\""
                }
            };
            let script = format!(
                "display dialog \"{}\" with title \"{}\" with icon {} {}",
                super::escape_applescript_string(&self.message),
                super::escape_applescript_string(title),
                icon_str,
                buttons_str,
            );
            let output = std::process::Command::new("osascript")
                .arg("-e")
                .arg(&script)
                .output()
                .ok();
            if let Some(output) = output
                && output.status.success()
            {
                let out = String::from_utf8_lossy(&output.stdout);
                return osascript_dialog_confirmed(&out);
            }
            false
        }
        #[cfg(target_os = "windows")]
        {
            let title = self.title.as_deref().unwrap_or("Alert");
            let icon = match self.level {
                MessageDialogLevel::Info => "[System.Windows.Forms.MessageBoxIcon]::Information",
                MessageDialogLevel::Warning => "[System.Windows.Forms.MessageBoxIcon]::Warning",
                MessageDialogLevel::Error => "[System.Windows.Forms.MessageBoxIcon]::Error",
            };
            let buttons = match self.buttons {
                MessageDialogButtons::Ok => "[System.Windows.Forms.MessageBoxButtons]::OK",
                MessageDialogButtons::OkCancel => {
                    "[System.Windows.Forms.MessageBoxButtons]::OKCancel"
                }
                MessageDialogButtons::YesNo => "[System.Windows.Forms.MessageBoxButtons]::YesNo",
            };
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.MessageBox]::Show('{}', '{}', {}, {})",
                super::escape_powershell_single_quoted(&self.message),
                super::escape_powershell_single_quoted(title),
                buttons,
                icon
            );
            use std::os::windows::process::CommandExt;
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Sta", "-Command", &script])
                .creation_flags(0x0800_0000)
                .output()
                .ok();
            if let Some(output) = output
                && output.status.success()
            {
                let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return out == "OK" || out == "Yes";
            }
            false
        }
        #[cfg(target_os = "linux")]
        {
            let mut cmd = std::process::Command::new("zenity");
            match self.buttons {
                MessageDialogButtons::Ok => {
                    cmd.arg(match self.level {
                        MessageDialogLevel::Info => "--info",
                        MessageDialogLevel::Warning => "--warning",
                        MessageDialogLevel::Error => "--error",
                    });
                }
                MessageDialogButtons::OkCancel => {
                    cmd.arg("--question")
                        .arg("--ok-label=OK")
                        .arg("--cancel-label=Cancel");
                }
                MessageDialogButtons::YesNo => {
                    cmd.arg("--question")
                        .arg("--ok-label=Yes")
                        .arg("--cancel-label=No");
                }
            }
            cmd.arg("--no-markup")
                .arg(format!("--text={}", self.message));
            if let Some(title) = &self.title {
                cmd.arg(format!("--title={title}"));
            }
            let output = match cmd.output() {
                Ok(out) => Some(out),
                Err(_) => {
                    let mut kcmd = std::process::Command::new("kdialog");
                    if let Some(title) = &self.title {
                        kcmd.arg("--title").arg(title);
                    }
                    match self.buttons {
                        MessageDialogButtons::Ok => {
                            kcmd.arg(match self.level {
                                MessageDialogLevel::Error => "--error",
                                MessageDialogLevel::Warning => "--sorry",
                                MessageDialogLevel::Info => "--msgbox",
                            });
                        }
                        MessageDialogButtons::OkCancel | MessageDialogButtons::YesNo => {
                            kcmd.arg("--yesno");
                        }
                    }
                    kcmd.arg(&self.message);
                    kcmd.output().ok()
                }
            };
            if let Some(output) = output {
                return output.status.success();
            }
            false
        }
        #[cfg(target_arch = "wasm32")]
        {
            super::mobile_and_wasm_dialogs::wasm::show_message_dialog(self)
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux",
            target_arch = "wasm32"
        )))]
        {
            false
        }
    }
}

#[path = "safe_area_events.rs"]
pub mod safe_area_events;
pub use safe_area_events::{
    SafeAreaChangeListener, ViewportInsetWakeListener, clear_window_safe_area_insets,
    safe_area_insets_for_window, set_safe_area_change_listener, set_viewport_inset_wake_listener,
    set_window_safe_area_insets,
};

pub(crate) fn notify_viewport_insets_changed() {
    safe_area_events::notify_viewport_insets_changed();
}

static SAFE_AREA_OVERRIDE: std::sync::RwLock<Option<crate::view::EdgeInsets>> =
    std::sync::RwLock::new(None);

pub fn set_safe_area_insets(insets: crate::view::EdgeInsets) {
    let changed = SAFE_AREA_OVERRIDE
        .write()
        .is_ok_and(|mut guard| guard.replace(insets) != Some(insets));
    if changed {
        safe_area_events::notify_safe_area_changed(None, insets);
        notify_viewport_insets_changed();
    }
}

pub fn clear_safe_area_insets_override() {
    let removed = SAFE_AREA_OVERRIDE
        .write()
        .is_ok_and(|mut guard| guard.take().is_some());
    if removed {
        safe_area_events::notify_safe_area_changed(None, safe_area_insets());
        notify_viewport_insets_changed();
    }
}

pub fn set_keyboard_inset_height(height_logical: u32) {
    crate::platform::set_soft_keyboard_inset(crate::platform::SoftKeyboardInset::new(
        height_logical,
        0,
    ));
}

pub fn clear_keyboard_inset_height() {
    crate::platform::clear_soft_keyboard_inset();
}

pub fn keyboard_inset_height() -> u32 {
    crate::platform::soft_keyboard_inset().height
}

pub fn effective_bottom_inset(safe_bottom: u32, keyboard_bottom: u32) -> u32 {
    safe_bottom.max(keyboard_bottom)
}

pub fn combine_viewport_insets(
    host: crate::view::EdgeInsets,
    safe: crate::view::EdgeInsets,
) -> crate::view::EdgeInsets {
    crate::view::EdgeInsets {
        top: host.top.saturating_add(safe.top),
        right: host.right.saturating_add(safe.right),
        bottom: host.bottom.saturating_add(safe.bottom),
        left: host.left.saturating_add(safe.left),
    }
}

/// Composes host, safe-area, and soft-keyboard insets for the runtime layout.
/// The keyboard height replaces the safe-area bottom when it is taller so the
/// home-indicator band is never double-counted.
pub fn compose_viewport_insets(
    host: crate::view::EdgeInsets,
    safe: crate::view::EdgeInsets,
    keyboard_bottom: u32,
) -> crate::view::EdgeInsets {
    let safe =
        crate::platform::SoftKeyboardInset::new(keyboard_bottom, 0).apply_to_viewport_insets(safe);
    combine_viewport_insets(host, safe)
}

/// Current runtime viewport insets for the primary window: host insets plus
/// discovered safe area and soft keyboard occlusion.
pub fn runtime_viewport_insets(host: crate::view::EdgeInsets) -> crate::view::EdgeInsets {
    crate::platform::refresh_soft_keyboard_inset_from_platform();
    compose_viewport_insets(
        host,
        safe_area_insets(),
        crate::platform::soft_keyboard_inset().height,
    )
}

/// Current runtime viewport insets for a specific window, honouring its
/// per-window safe-area override when present.
pub fn runtime_viewport_insets_for_window(
    window_id: u64,
    host: crate::view::EdgeInsets,
) -> crate::view::EdgeInsets {
    crate::platform::refresh_soft_keyboard_inset_from_platform();
    compose_viewport_insets(
        host,
        safe_area_insets_for_window(window_id),
        crate::platform::soft_keyboard_inset().height,
    )
}

#[cfg(test)]
pub(crate) mod safe_area_test_hooks {
    pub(crate) fn set_safe_area_insets(insets: Option<crate::view::EdgeInsets>) {
        match insets {
            Some(v) => super::set_safe_area_insets(v),
            None => super::clear_safe_area_insets_override(),
        }
    }
}

/// OS-level safe area insets in logical pixels: the notch/Dynamic Island and
/// home indicator bands on iOS, system bars / content rect insets on Android,
/// or zero when unavailable. Ame adds these to [`crate::app::App::viewport_insets`]
/// automatically, so hosts must not include the safe area in their own insets.
pub fn safe_area_insets() -> crate::view::EdgeInsets {
    if let Ok(guard) = SAFE_AREA_OVERRIDE.read()
        && let Some(override_insets) = *guard
    {
        return override_insets;
    }
    #[cfg(target_os = "ios")]
    {
        crate::platform::ios::key_window_safe_area_insets().unwrap_or_default()
    }
    #[cfg(target_os = "android")]
    {
        crate::platform::android::content_rect_safe_area_insets().unwrap_or_default()
    }
    #[cfg(target_os = "macos")]
    {
        crate::platform::macos::main_screen_safe_area_insets().unwrap_or_default()
    }
    #[cfg(not(any(target_os = "ios", target_os = "android", target_os = "macos")))]
    {
        crate::view::EdgeInsets::default()
    }
}

#[cfg(any(target_os = "android", test))]
pub(crate) fn android_safe_area_from_content_rect(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    win_w: i32,
    win_h: i32,
    density_dpi: Option<u32>,
) -> Option<crate::view::EdgeInsets> {
    if win_w <= 0 || win_h <= 0 {
        return None;
    }
    // android-activity initializes the content rect to an empty rectangle until
    // the first onContentRectChanged callback. Treat that as "not known yet"
    // instead of computing full-window insets from (0, 0, 0, 0).
    let left = left.clamp(0, win_w);
    let right = right.clamp(0, win_w);
    let top = top.clamp(0, win_h);
    let bottom = bottom.clamp(0, win_h);
    if right <= left || bottom <= top {
        return None;
    }
    let density = density_dpi
        .map(|dpi| {
            let d = dpi as f32 / 160.0;
            if d.is_finite() && d > 0.0 { d } else { 1.0 }
        })
        .unwrap_or(1.0);
    let to_logical = |px: i32| -> u32 {
        if px <= 0 {
            0
        } else {
            (px as f32 / density).ceil() as u32
        }
    };
    Some(crate::view::EdgeInsets {
        top: to_logical(top),
        right: to_logical(win_w - right),
        bottom: to_logical(win_h - bottom),
        left: to_logical(left),
    })
}

#[cfg(any(target_os = "ios", target_os = "macos", test))]
fn platform_safe_area_from_points(
    top: f64,
    right: f64,
    bottom: f64,
    left: f64,
) -> crate::view::EdgeInsets {
    let to_logical = |value: f64| {
        if value.is_finite() {
            value.ceil().max(0.0) as u32
        } else {
            0
        }
    };
    crate::view::EdgeInsets {
        top: to_logical(top),
        right: to_logical(right),
        bottom: to_logical(bottom),
        left: to_logical(left),
    }
}

#[cfg(any(target_os = "ios", test))]
pub(crate) fn ios_safe_area_from_points(
    top: f64,
    right: f64,
    bottom: f64,
    left: f64,
    _scale: f64,
) -> crate::view::EdgeInsets {
    // UIKit `UIWindow.safeAreaInsets` is already in logical points; dividing
    // by `screen.scale` shrinks insets on 2x/3x Retina displays (#1240).
    platform_safe_area_from_points(top, right, bottom, left)
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn macos_safe_area_from_points(
    top: f64,
    right: f64,
    bottom: f64,
    left: f64,
) -> crate::view::EdgeInsets {
    // AppKit `NSScreen.safeAreaInsets` is already in logical points.
    platform_safe_area_from_points(top, right, bottom, left)
}

#[cfg(target_os = "macos")]
pub(crate) mod macos {
    use crate::view::EdgeInsets;

    /// Reads the main screen's safe area insets (0 on displays without a
    /// camera housing; non-zero in fullscreen on notched Macs). Returns `None`
    /// before AppKit is ready or on macOS versions without the selector.
    pub(crate) fn main_screen_safe_area_insets() -> Option<EdgeInsets> {
        use objc2::runtime::NSObjectProtocol;
        use objc2::sel;
        use objc2_app_kit::NSScreen;
        use objc2_foundation::MainThreadMarker;

        let marker = MainThreadMarker::new()?;
        let screen = NSScreen::mainScreen(marker)?;
        if !screen.respondsToSelector(sel!(safeAreaInsets)) {
            return None;
        }
        let insets = unsafe { screen.safeAreaInsets() };
        Some(super::macos_safe_area_from_points(
            insets.top,
            insets.right,
            insets.bottom,
            insets.left,
        ))
    }
}

#[cfg(target_os = "android")]
pub(crate) mod android {
    use crate::view::EdgeInsets;
    use std::sync::OnceLock;

    static ANDROID_APP: OnceLock<crate::app::AndroidApp> = OnceLock::new();

    pub(crate) fn register_android_app(app: crate::app::AndroidApp) {
        let _ = ANDROID_APP.set(app);
    }

    pub(crate) fn android_app() -> Option<&'static crate::app::AndroidApp> {
        ANDROID_APP.get()
    }

    pub(crate) fn content_rect_safe_area_insets() -> Option<EdgeInsets> {
        let app = ANDROID_APP.get()?;
        let window = app.native_window()?;
        let rect = app.content_rect();
        let win_w = window.width();
        let win_h = window.height();
        super::android_safe_area_from_content_rect(
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            win_w,
            win_h,
            app.config().density(),
        )
    }
}

#[cfg(target_os = "ios")]
pub(crate) mod ios {
    //! UIKit bridge helpers. The types come from the same objc2 crates winit
    //! uses, so no second Objective-C runtime is introduced.

    use crate::view::EdgeInsets;

    /// Reads the key window's safe area insets in logical pixels. Returns
    /// `None` before UIKit has a key window (for example during launch).
    pub(crate) fn key_window_safe_area_insets() -> Option<EdgeInsets> {
        use objc2_ui_kit::UIApplication;

        use objc2_foundation::MainThreadMarker;

        let Some(marker) = MainThreadMarker::new() else {
            // Safe-area queries must run on the main thread; the event loop
            // guarantees this for every redraw.
            return None;
        };
        let application = UIApplication::sharedApplication(marker);
        #[allow(deprecated)]
        let windows = application.windows();
        let window = windows
            .iter()
            .find(|window| window.isKeyWindow())
            .or_else(|| windows.iter().next())?;
        let insets = window.safeAreaInsets();
        let scale = window.screen().scale();
        Some(super::ios_safe_area_from_points(
            insets.top,
            insets.right,
            insets.bottom,
            insets.left,
            scale,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub fn desktop_platforms_map_primary_and_word_modifiers() {
        let command = KeyModifiers {
            super_key: true,
            ..Default::default()
        };
        let control = KeyModifiers {
            control: true,
            ..Default::default()
        };
        let option = KeyModifiers {
            alt: true,
            ..Default::default()
        };

        assert!(DesktopPlatform::MacOs.is_primary_modifier(command));
        assert!(!DesktopPlatform::MacOs.is_primary_modifier(control));
        assert!(DesktopPlatform::MacOs.is_word_modifier(option));
        for platform in [DesktopPlatform::Windows, DesktopPlatform::Linux] {
            assert!(platform.is_primary_modifier(control));
            assert!(!platform.is_primary_modifier(command));
            assert!(platform.is_word_modifier(control));
            assert!(!platform.is_word_modifier(option));
        }
    }

    #[test]
    pub fn desktop_scroll_profiles_have_os_specific_glide_decay() {
        let mac = ScrollPhysics::for_platform(DesktopPlatform::MacOs);
        let windows = ScrollPhysics::for_platform(DesktopPlatform::Windows);
        let linux = ScrollPhysics::for_platform(DesktopPlatform::Linux);
        assert!(mac.decay_seconds > linux.decay_seconds);
        assert!(linux.decay_seconds > windows.decay_seconds);
        assert!(mac.stop_velocity <= linux.stop_velocity);
        assert!(linux.stop_velocity <= windows.stop_velocity);
    }

    #[test]
    pub fn custom_scroll_physics_are_kept_inside_safe_ranges() {
        let physics = ScrollPhysics {
            delta_scale: f32::NAN,
            velocity_blend: 4.0,
            decay_seconds: -1.0,
            stop_velocity: 0.0,
            max_velocity: f32::INFINITY,
        }
        .normalized();
        assert_eq!(physics.delta_scale, 1.0);
        assert_eq!(physics.velocity_blend, 1.0);
        assert_eq!(physics.decay_seconds, 0.05);
        assert_eq!(physics.stop_velocity, 1.0);
        assert_eq!(physics.max_velocity, 4500.0);
    }

    #[test]
    pub fn file_dialog_builder_stores_properties() {
        let dialog = NativeFileDialog::new()
            .set_title("Open Project")
            .set_directory(std::path::PathBuf::from("/tmp"))
            .set_file_name("config.json")
            .add_filter("JSON Files", &["json"]);
        assert_eq!(dialog.title.as_deref(), Some("Open Project"));
        assert_eq!(
            dialog.directory.as_deref(),
            Some(std::path::Path::new("/tmp"))
        );
        assert_eq!(dialog.file_name.as_deref(), Some("config.json"));
        assert_eq!(dialog.filters.len(), 1);
        assert_eq!(dialog.filters[0].name, "JSON Files");
        assert_eq!(dialog.filters[0].extensions, vec!["json".to_string()]);
    }

    #[test]
    pub fn test_hooks_inject_scripted_file_results() {
        use std::path::PathBuf;
        test_hooks::clear();
        test_hooks::set_next_file_dialog(PathBuf::from("/tmp/scripted-open.ame"));
        assert_eq!(
            NativeFileDialog::new().pick_file(),
            Some(PathBuf::from("/tmp/scripted-open.ame"))
        );
        // One-shot: the override is consumed.
        assert_eq!(test_hooks::take_file(), None);
        test_hooks::set_next_save_dialog(PathBuf::from("/tmp/scripted-save.ameproj"));
        assert_eq!(
            NativeFileDialog::new().save_file(),
            Some(PathBuf::from("/tmp/scripted-save.ameproj"))
        );
        test_hooks::set_next_folder_dialog(PathBuf::from("/tmp/scripted-folder"));
        assert_eq!(
            NativeFileDialog::new().pick_folder(),
            Some(PathBuf::from("/tmp/scripted-folder"))
        );
        test_hooks::clear();
    }

    #[test]
    pub fn message_dialog_builder_stores_properties() {
        let dialog = NativeMessageDialog::new("Are you sure?")
            .set_title("Confirm Exit")
            .set_level(MessageDialogLevel::Warning)
            .set_buttons(MessageDialogButtons::OkCancel);
        assert_eq!(dialog.message, "Are you sure?");
        assert_eq!(dialog.title.as_deref(), Some("Confirm Exit"));
        assert_eq!(dialog.level, MessageDialogLevel::Warning);
        assert_eq!(dialog.buttons, MessageDialogButtons::OkCancel);
    }
}

/// Detects whether the current OS theme requests high-contrast rendering.
///
/// On Linux/Freedesktop the signal is the `HighContrast` Xsettings property
/// exposed by GTK-based environments; on KDE Plasma the `kdeglobals`
/// `Contrast` value is ≥ 3 when high contrast is enabled. On Windows the
/// registry flag under `HKCU\Control Panel\Accessibility\HighContrast` is
/// checked via a shell-out to `reg query` (the public API surface winit does
/// not yet expose). On macOS and iOS there is no public high-contrast API
/// detectable at build time.
///
/// The check is intentionally best-effort: any parse failure or missing
/// configuration falls back to `false` (non-high-contrast), matching the
/// default appearance.
pub(crate) fn parse_high_contrast_override(value: &str) -> bool {
    let normalized = value.trim().to_ascii_lowercase();
    matches!(normalized.as_str(), "1" | "true" | "yes" | "on")
}

pub fn detect_os_high_contrast() -> bool {
    use std::sync::OnceLock;
    static CACHED: OnceLock<bool> = OnceLock::new();
    if let Ok(value) = std::env::var("AMEUI_HIGH_CONTRAST") {
        return parse_high_contrast_override(&value);
    }
    if let Some(cached) = CACHED.get() {
        return *cached;
    }
    let detected = detect_os_high_contrast_uncached();
    let _ = CACHED.set(detected);
    detected
}

pub fn detect_os_high_contrast_uncached() -> bool {
    #[cfg(target_os = "linux")]
    {
        // 2) Xsettings property used by GTK-based desktops (GNOME/MATE/Cinnamon/Budgie).
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let xdg_config = std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".config")));
        if let Some(dir) = xdg_config {
            if let Ok(contents) = std::fs::read_to_string(dir.join("gtk-3.0/settings.ini"))
                && parse_gtk_settings_bool(&contents, "gtk-application-prefer-dark-theme")
                    .unwrap_or(false)
                && contents.contains("HighContrast")
            {
                return true;
            }
            // Plain settings.ini string used by many setups.
            for candidate in [
                dir.join("gtk-3.0/settings.ini"),
                dir.join("gtk-4.0/settings.ini"),
                dir.join("kdeglobals"),
                dir.join("xsettingsd.conf"),
            ] {
                if let Ok(contents) = std::fs::read_to_string(&candidate) {
                    if contents.contains("HighContrast")
                        || contents.contains("High-Contrast")
                        || contents.contains("HighContrastInverse")
                    {
                        return true;
                    }
                    // KDE Plasma: `[KDE]\nColorScheme=HighContrastWhite` etc.
                    if let Some(line) = contents.lines().find_map(|l| {
                        let trimmed = l.trim();
                        if trimmed.starts_with("ColorScheme=") {
                            Some(
                                trimmed
                                    .trim_start_matches("ColorScheme=")
                                    .to_ascii_lowercase(),
                            )
                        } else {
                            None
                        }
                    }) && (line.contains("highcontrast") || line.contains("high-contrast"))
                    {
                        return true;
                    }
                    // KDE Plasma stores contrast as an integer in kdeglobals
                    // (1 = normal, 4 = maximum contrast).
                    if candidate.ends_with("kdeglobals") {
                        for line in contents.lines() {
                            if let Some(value) = line.trim().strip_prefix("Contrast=")
                                && let Ok(level) = value.trim().parse::<i32>()
                                && level >= 3
                            {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        // 3) Xsettings via xprop if available — best-effort, only when present.
        if let Ok(output) = std::process::Command::new("xprop")
            .args(["-root", "_XSETTINGS_SETTINGS"])
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
            if stdout.contains("highcontrast") {
                return true;
            }
        }
        false
    }
    #[cfg(target_os = "windows")]
    {
        // HKCU\Control Panel\Accessibility\HighContrast\Flags — bit 0x1 set
        // means high-contrast active. Shell out to `reg query` rather than
        // adding a registry dependency. Gated behind `cfg(windows)`.
        use std::os::windows::process::CommandExt;
        if let Ok(output) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Control Panel\Accessibility\HighContrast",
                "/v",
                "Flags",
            ])
            .creation_flags(0x0800_0000)
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if let Some(line) = stdout.lines().find(|l| l.contains("Flags")) {
                let value = line
                    .split("REG_")
                    .nth(1)
                    .and_then(|s| s.split_whitespace().nth(1));
                if let Some(raw) = value
                    && let Ok(flags) = u32::from_str_radix(raw.trim_start_matches("0x"), 16)
                {
                    return flags & 0x1 != 0;
                }
            }
        }
        false
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
pub fn parse_gtk_settings_bool(contents: &str, key: &str) -> Option<bool> {
    for line in contents.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix(&format!("{key}=")) {
            let v = rest.trim().to_ascii_lowercase();
            return Some(matches!(v.as_str(), "1" | "true" | "yes"));
        }
    }
    None
}

#[cfg(test)]
mod safe_area_tests {
    use super::*;

    #[test]
    fn osascript_dialog_result_requires_exact_button_value() {
        assert!(osascript_dialog_confirmed("button returned:OK\n"));
        assert!(osascript_dialog_confirmed("button returned:Yes"));
        assert!(osascript_dialog_confirmed("button returned:ok\r\n"));
        assert!(!osascript_dialog_confirmed("button returned:OKAY"));
        assert!(!osascript_dialog_confirmed("button returned:Cancel"));
        assert!(!osascript_dialog_confirmed("button returned:No, gave up:false"));
        assert!(!osascript_dialog_confirmed("not OK"));
        assert!(!osascript_dialog_confirmed(""));
    }

    #[test]
    fn desktop_platforms_maintain_consistent_primary_modifier_and_font_defaults() {
        let mac = KeyModifiers {
            super_key: true,
            ..Default::default()
        };
        let win_lin = KeyModifiers {
            control: true,
            ..Default::default()
        };
        assert!(DesktopPlatform::MacOs.is_primary_modifier(mac));
        assert!(!DesktopPlatform::MacOs.is_primary_modifier(win_lin));
        for p in [DesktopPlatform::Windows, DesktopPlatform::Linux] {
            assert!(p.is_primary_modifier(win_lin));
            assert!(!p.is_primary_modifier(mac));
            assert!(p.is_word_modifier(win_lin));
        }
        assert!(!crate::widgets::DEFAULT_UI_FONT_FAMILY.is_empty());
    }

    #[test]
    fn safe_area_insets_override_and_host_combination() {
        let _guard = crate::platform::INSET_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        safe_area_test_hooks::set_safe_area_insets(Some(crate::view::EdgeInsets {
            top: 44,
            right: 0,
            bottom: 34,
            left: 0,
        }));
        let safe = safe_area_insets();
        assert_eq!(safe.top, 44);
        assert_eq!(safe.bottom, 34);
        let combined = combine_viewport_insets(
            crate::view::EdgeInsets {
                top: 8,
                right: 12,
                bottom: 8,
                left: 12,
            },
            safe,
        );
        assert_eq!(
            combined,
            crate::view::EdgeInsets {
                top: 52,
                right: 12,
                bottom: 42,
                left: 12,
            }
        );
        safe_area_test_hooks::set_safe_area_insets(None);
    }

    #[test]
    fn mobile_safe_area_math_scales_and_clamps_android_and_ios() {
        // Android xxhdpi (480 dpi -> 3.0x): 120px top bar = 40dp, 96px nav bar = 32dp
        let android =
            android_safe_area_from_content_rect(0, 120, 1080, 2304, 1080, 2400, Some(480))
                .expect("valid window dimensions");
        assert_eq!(
            android,
            crate::view::EdgeInsets {
                top: 40,
                right: 0,
                bottom: 32,
                left: 0,
            }
        );
        assert!(android_safe_area_from_content_rect(0, 0, 0, 0, 0, 100, None).is_none());
        // An uninitialized empty content rect must not collapse the viewport.
        assert!(android_safe_area_from_content_rect(0, 0, 0, 0, 1080, 2400, None).is_none());
        assert!(android_safe_area_from_content_rect(0, 0, 1080, 0, 1080, 2400, None).is_none());
        // Out-of-window content rect edges clamp to the window bounds.
        let clamped = android_safe_area_from_content_rect(-20, -10, 1200, 2600, 1080, 2400, None)
            .expect("edges clamp to window");
        assert_eq!(clamped, crate::view::EdgeInsets::default());

        // UIKit safeAreaInsets are already in logical points across 1x/2x/3x.
        for scale in [1.0, 2.0, 3.0, 0.0, f64::NAN] {
            let ios = ios_safe_area_from_points(47.0, 0.0, 34.0, -4.0, scale);
            assert_eq!(
                ios,
                crate::view::EdgeInsets {
                    top: 47,
                    right: 0,
                    bottom: 34,
                    left: 0,
                },
                "scale={scale}"
            );
        }
    }

    #[test]
    fn keyboard_inset_height_and_effective_bottom_inset() {
        let _guard = crate::platform::INSET_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        clear_keyboard_inset_height();
        assert_eq!(keyboard_inset_height(), 0);
        set_keyboard_inset_height(312);
        assert_eq!(keyboard_inset_height(), 312);
        assert_eq!(
            crate::platform::soft_keyboard_inset().height,
            312,
            "legacy height setter must feed the shared soft-keyboard inset"
        );
        assert_eq!(effective_bottom_inset(34, 312), 312);
        assert_eq!(effective_bottom_inset(34, 0), 34);
        clear_keyboard_inset_height();
        assert_eq!(keyboard_inset_height(), 0);
    }

    #[test]
    fn compose_viewport_insets_merges_keyboard_without_double_counting_safe_bottom() {
        let host = crate::view::EdgeInsets {
            top: 8,
            right: 12,
            bottom: 6,
            left: 12,
        };
        let safe = crate::view::EdgeInsets {
            top: 44,
            right: 0,
            bottom: 34,
            left: 0,
        };
        // Hidden keyboard keeps the safe-area bottom.
        assert_eq!(
            compose_viewport_insets(host, safe, 0),
            crate::view::EdgeInsets {
                top: 52,
                right: 12,
                bottom: 40,
                left: 12,
            }
        );
        // A keyboard shorter than the home indicator does not shrink it.
        assert_eq!(compose_viewport_insets(host, safe, 20).bottom, 40);
        // A taller keyboard replaces the safe bottom (host bottom still adds).
        assert_eq!(
            compose_viewport_insets(host, safe, 320),
            crate::view::EdgeInsets {
                top: 52,
                right: 12,
                bottom: 326,
                left: 12,
            }
        );
    }

    #[test]
    fn runtime_viewport_insets_use_window_override_and_soft_keyboard() {
        let _guard = crate::platform::INSET_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let id = 9_133_777;
        let _ = clear_window_safe_area_insets(id);
        set_window_safe_area_insets(
            id,
            crate::view::EdgeInsets {
                top: 20,
                right: 4,
                bottom: 10,
                left: 4,
            },
        );
        crate::platform::set_soft_keyboard_inset(crate::platform::SoftKeyboardInset::new(150, 0));
        let host = crate::view::EdgeInsets {
            top: 2,
            right: 0,
            bottom: 3,
            left: 0,
        };
        assert_eq!(
            runtime_viewport_insets_for_window(id, host),
            crate::view::EdgeInsets {
                top: 22,
                right: 4,
                bottom: 153,
                left: 4,
            }
        );
        crate::platform::clear_soft_keyboard_inset();
        let _ = clear_window_safe_area_insets(id);
        // Override cleared: falls back to the global safe area (0 in this
        // headless test), so only the host bottom remains.
        assert_eq!(runtime_viewport_insets_for_window(id, host).bottom, 3);
    }

    #[test]
    fn inset_changes_wake_registered_runtime_listener() {
        let _guard = crate::platform::INSET_TEST_MUTEX
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let wakes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let sink = std::sync::Arc::clone(&wakes);
        set_viewport_inset_wake_listener(Some(std::sync::Arc::new(move || {
            sink.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        })));
        let id = 9_133_778;
        set_window_safe_area_insets(
            id,
            crate::view::EdgeInsets {
                top: 1,
                ..Default::default()
            },
        );
        let after_safe = wakes.load(std::sync::atomic::Ordering::SeqCst);
        assert!(after_safe >= 1, "safe-area change must wake the runtime");
        crate::platform::set_soft_keyboard_inset(crate::platform::SoftKeyboardInset::new(120, 0));
        let after_keyboard = wakes.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            after_keyboard > after_safe,
            "keyboard change must wake the runtime"
        );
        crate::platform::clear_soft_keyboard_inset();
        let _ = clear_window_safe_area_insets(id);
        set_viewport_inset_wake_listener(None);
    }

    #[test]
    fn macos_safe_area_points_clamp_and_ignore_non_finite() {
        assert_eq!(
            macos_safe_area_from_points(32.0, 0.0, 0.0, 0.0),
            crate::view::EdgeInsets {
                top: 32,
                right: 0,
                bottom: 0,
                left: 0,
            }
        );
        assert_eq!(
            macos_safe_area_from_points(f64::NAN, -4.0, f64::INFINITY, 2.2),
            crate::view::EdgeInsets {
                top: 0,
                right: 0,
                bottom: 0,
                left: 3,
            }
        );
    }
}
