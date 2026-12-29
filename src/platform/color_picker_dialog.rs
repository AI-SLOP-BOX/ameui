//! OS native color picker dialog contract (`NSColorPanel` / `ChooseColorW` / portal) (#894).

use std::sync::{Arc, RwLock};

/// Outcome of presenting the OS native color picker dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColorPickerResult {
    /// The user selected a color as `[r, g, b, a]` bytes.
    Picked([u8; 4]),
    /// The user dismissed the dialog without choosing a color.
    Cancelled,
    /// No native color picker is reachable on this host.
    Unavailable(String),
}

impl ColorPickerResult {
    /// Returns the picked RGBA bytes, or `None` for cancellation/unavailability.
    #[must_use]
    pub fn color(self) -> Option<[u8; 4]> {
        match self {
            Self::Picked(color) => Some(color),
            Self::Cancelled | Self::Unavailable(_) => None,
        }
    }

    /// Returns `true` when the user explicitly cancelled the dialog.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }

    /// Returns `true` when no native backend was available.
    #[must_use]
    pub fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable(_))
    }
}

/// Host backend contract for presenting the OS native color picker dialog.
pub trait ColorPickerDialogBackend: Send + Sync {
    /// Opens the native color picker initialized with `initial` RGBA bytes.
    fn pick_color(&self, initial: Option<[u8; 4]>) -> Option<[u8; 4]>;

    /// Detailed variant distinguishing cancellation from backend unavailability.
    fn pick_color_result(&self, initial: Option<[u8; 4]>) -> ColorPickerResult {
        match self.pick_color(initial) {
            Some(color) => ColorPickerResult::Picked(color),
            None => ColorPickerResult::Cancelled,
        }
    }
}

/// Default no-op backend returning `None` when no native color picker is wired.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopColorPickerDialogBackend;

impl ColorPickerDialogBackend for NoopColorPickerDialogBackend {
    fn pick_color(&self, _initial: Option<[u8; 4]>) -> Option<[u8; 4]> {
        None
    }

    fn pick_color_result(&self, _initial: Option<[u8; 4]>) -> ColorPickerResult {
        ColorPickerResult::Unavailable("no color picker backend is registered".to_string())
    }
}

/// Native color picker backend using the host OS dialog
/// (`osascript` / Windows Forms `ColorDialog` / `zenity` or `kdialog`).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeColorPickerDialogBackend;

impl ColorPickerDialogBackend for NativeColorPickerDialogBackend {
    fn pick_color(&self, initial: Option<[u8; 4]>) -> Option<[u8; 4]> {
        self.pick_color_result(initial).color()
    }

    fn pick_color_result(&self, initial: Option<[u8; 4]>) -> ColorPickerResult {
        pick_native_color(initial)
    }
}

static COLOR_PICKER_BACKEND: RwLock<Option<Arc<dyn ColorPickerDialogBackend>>> = RwLock::new(None);

/// Registers a host-provided color picker backend overriding the platform default.
pub fn set_color_picker_dialog_backend(backend: Arc<dyn ColorPickerDialogBackend>) {
    if let Ok(mut guard) = COLOR_PICKER_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any host-registered color picker backend.
pub fn clear_color_picker_dialog_backend() {
    if let Ok(mut guard) = COLOR_PICKER_BACKEND.write() {
        *guard = None;
    }
}

fn registered_color_picker_backend() -> Option<Arc<dyn ColorPickerDialogBackend>> {
    COLOR_PICKER_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Opens the native color picker dialog via `backend`.
pub fn pick_color_dialog_with(
    initial: Option<[u8; 4]>,
    backend: &dyn ColorPickerDialogBackend,
) -> Option<[u8; 4]> {
    backend.pick_color(initial)
}

/// Opens the native color picker dialog via `backend`, preserving cancel vs unavailable.
pub fn pick_color_dialog_detailed_with(
    initial: Option<[u8; 4]>,
    backend: &dyn ColorPickerDialogBackend,
) -> ColorPickerResult {
    backend.pick_color_result(initial)
}

/// Opens the native color picker dialog using a host-registered backend, or the
/// platform backend when none is registered.
pub fn pick_color_dialog_detailed(initial: Option<[u8; 4]>) -> ColorPickerResult {
    if let Some(backend) = registered_color_picker_backend() {
        return backend.pick_color_result(initial);
    }
    pick_color_dialog_detailed_with(initial, &NativeColorPickerDialogBackend)
}

/// Opens the native color picker dialog using the default platform backend.
pub fn pick_color_dialog(initial: Option<[u8; 4]>) -> Option<[u8; 4]> {
    pick_color_dialog_detailed(initial).color()
}

/// Converts an `[r, g, b, a]` color into a CSS-style `#RRGGBBAA` string.
pub fn format_rgba_hex(rgba: [u8; 4]) -> String {
    format!(
        "#{:02X}{:02X}{:02X}{:02X}",
        rgba[0], rgba[1], rgba[2], rgba[3]
    )
}

/// Parses a CSS-style hex color (`#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA`) into RGBA bytes.
#[must_use]
pub fn parse_rgba_hex(hex: &str) -> Option<[u8; 4]> {
    let raw = hex.trim();
    let digits = raw.strip_prefix('#').unwrap_or(raw);
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match digits.len() {
        3 => {
            let r = parse_hex_nibble(digits.as_bytes()[0])?;
            let g = parse_hex_nibble(digits.as_bytes()[1])?;
            let b = parse_hex_nibble(digits.as_bytes()[2])?;
            Some([r * 17, g * 17, b * 17, 255])
        }
        4 => {
            let r = parse_hex_nibble(digits.as_bytes()[0])?;
            let g = parse_hex_nibble(digits.as_bytes()[1])?;
            let b = parse_hex_nibble(digits.as_bytes()[2])?;
            let a = parse_hex_nibble(digits.as_bytes()[3])?;
            Some([r * 17, g * 17, b * 17, a * 17])
        }
        6 => {
            let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
            let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
            let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
            Some([r, g, b, 255])
        }
        8 => {
            let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
            let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
            let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
            let a = u8::from_str_radix(&digits[6..8], 16).ok()?;
            Some([r, g, b, a])
        }
        _ => None,
    }
}

const fn parse_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_rgb_components(text: &str, max: u32) -> Option<[u8; 4]> {
    let mut values = text
        .split(',')
        .map(str::trim)
        .map(|part| part.parse::<u32>().ok());
    let r = values.next()??;
    let g = values.next()??;
    let b = values.next()??;
    if values.next().is_some() || r > max || g > max || b > max {
        return None;
    }
    let to_u8 = |v: u32| {
        if max == 255 {
            v as u8
        } else {
            ((v as u64 * 255 + u64::from(max) / 2) / u64::from(max)) as u8
        }
    };
    Some([to_u8(r), to_u8(g), to_u8(b), 255])
}

/// Parses the macOS `choose color` result (`"r,g,b"` with 0..=65535 components).
#[must_use]
pub fn parse_applescript_color(output: &str) -> Option<[u8; 4]> {
    parse_rgb_components(output.trim(), 65535)
}

/// Parses a Windows Forms `ColorDialog` result (`"r,g,b"` with 0..=255 components).
#[must_use]
pub fn parse_windows_color(output: &str) -> Option<[u8; 4]> {
    parse_rgb_components(output.trim(), 255)
}

/// Parses Linux `zenity --color-selection` (`rgb(r,g,b)` / `rgba(r,g,b,a)`) or
/// `kdialog --getcolor` (`#RRGGBB`) output.
#[must_use]
pub fn parse_linux_color(output: &str) -> Option<[u8; 4]> {
    let trimmed = output.trim();
    for prefix in ["rgba(", "rgb("] {
        if let Some(inner) = trimmed
            .strip_prefix(prefix)
            .and_then(|s| s.strip_suffix(')'))
        {
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            let rgb = parse_rgb_components(
                &parts.iter().take(3).copied().collect::<Vec<_>>().join(","),
                255,
            )?;
            if parts.len() == 4 {
                let alpha = parts[3].parse::<f32>().ok().filter(|a| a.is_finite())?;
                let alpha = (if alpha <= 1.0 { alpha * 255.0 } else { alpha })
                    .clamp(0.0, 255.0)
                    .round() as u8;
                return Some([rgb[0], rgb[1], rgb[2], alpha]);
            }
            return Some(rgb);
        }
    }
    parse_rgba_hex(trimmed)
}

fn is_cancel_stderr(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("cancel") || lower.contains("-128")
}

#[cfg(any(target_os = "macos", test))]
fn applescript_color_script(initial: Option<[u8; 4]>) -> String {
    let default_clause = initial
        .map(|c| {
            format!(
                " default color {{{}, {}, {}}}",
                u16::from(c[0]) * 257,
                u16::from(c[1]) * 257,
                u16::from(c[2]) * 257
            )
        })
        .unwrap_or_default();
    format!(
        "set c to choose color{default_clause}\nset r to (item 1 of c) as integer\nset g to (item 2 of c) as integer\nset b to (item 3 of c) as integer\nreturn (r as text) & \",\" & (g as text) & \",\" & (b as text)"
    )
}

#[cfg(any(target_os = "windows", test))]
fn powershell_color_script(initial: Option<[u8; 4]>) -> String {
    let (r, g, b) = initial.map_or((0, 0, 0), |c| (c[0], c[1], c[2]));
    format!(
        "Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $d = New-Object System.Windows.Forms.ColorDialog; $d.FullOpen = $true; $d.Color = [System.Drawing.Color]::FromArgb({r}, {g}, {b}); if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {{ '{{0}},{{1}},{{2}}' -f $d.Color.R, $d.Color.G, $d.Color.B }} else {{ 'CANCELLED' }}"
    )
}

#[cfg(any(target_os = "linux", test))]
fn zenity_color_args(initial: Option<[u8; 4]>) -> Vec<String> {
    let mut args = vec![
        "--color-selection".to_string(),
        "--show-palette".to_string(),
    ];
    if let Some(c) = initial {
        args.push(format!("--color=#{:02X}{:02X}{:02X}", c[0], c[1], c[2]));
    }
    args
}

fn pick_native_color(initial: Option<[u8; 4]>) -> ColorPickerResult {
    #[cfg(target_os = "macos")]
    {
        let script = applescript_color_script(initial);
        match std::process::Command::new("osascript")
            .arg("-e")
            .arg(&script)
            .output()
        {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                match parse_applescript_color(&text) {
                    Some(color) => ColorPickerResult::Picked(color),
                    None => ColorPickerResult::Unavailable(format!(
                        "unrecognized macOS color output: {}",
                        text.trim()
                    )),
                }
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                if is_cancel_stderr(&stderr) {
                    ColorPickerResult::Cancelled
                } else {
                    ColorPickerResult::Unavailable(format!(
                        "osascript color picker failed: {}",
                        stderr.trim()
                    ))
                }
            }
            Err(error) => {
                ColorPickerResult::Unavailable(format!("osascript could not be launched: {error}"))
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        let script = powershell_color_script(initial);
        match std::process::Command::new("powershell")
            .args(["-NoProfile", "-Sta", "-Command", &script])
            .creation_flags(0x0800_0000)
            .output()
        {
            Ok(output) if output.status.success() => {
                let text = String::from_utf8_lossy(&output.stdout);
                if text.trim().eq_ignore_ascii_case("cancelled") {
                    ColorPickerResult::Cancelled
                } else {
                    match parse_windows_color(&text) {
                        Some(color) => ColorPickerResult::Picked(color),
                        None => ColorPickerResult::Unavailable(format!(
                            "unrecognized Windows color output: {}",
                            text.trim()
                        )),
                    }
                }
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                ColorPickerResult::Unavailable(format!(
                    "Windows color dialog failed: {}",
                    stderr.trim()
                ))
            }
            Err(error) => {
                ColorPickerResult::Unavailable(format!("powershell could not be launched: {error}"))
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        let output = std::process::Command::new("zenity")
            .args(zenity_color_args(initial))
            .output();
        match output {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                return match parse_linux_color(&text) {
                    Some(color) => ColorPickerResult::Picked(color),
                    None => ColorPickerResult::Unavailable(format!(
                        "unrecognized zenity color output: {}",
                        text.trim()
                    )),
                };
            }
            Ok(out) if out.status.code() == Some(1) => return ColorPickerResult::Cancelled,
            Ok(_) | Err(_) => {}
        }
        let mut cmd = std::process::Command::new("kdialog");
        if let Some(c) = initial {
            cmd.arg("--default")
                .arg(format_rgba_hex(c)[..7].to_string());
        }
        cmd.arg("--getcolor");
        match cmd.output() {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                match parse_linux_color(&text) {
                    Some(color) => ColorPickerResult::Picked(color),
                    None => ColorPickerResult::Unavailable(format!(
                        "unrecognized kdialog color output: {}",
                        text.trim()
                    )),
                }
            }
            Ok(out) if out.status.code() == Some(1) => ColorPickerResult::Cancelled,
            Ok(out) => ColorPickerResult::Unavailable(format!(
                "kdialog color picker failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(error) => ColorPickerResult::Unavailable(format!(
                "neither zenity nor kdialog could be launched: {error}"
            )),
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = initial;
        ColorPickerResult::Unavailable(
            "no native color picker dialog is available on this platform".to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static BRIDGE_LOCK: Mutex<()> = Mutex::new(());

    struct FixedColorBackend(Option<[u8; 4]>);

    impl ColorPickerDialogBackend for FixedColorBackend {
        fn pick_color(&self, initial: Option<[u8; 4]>) -> Option<[u8; 4]> {
            self.0.or(initial)
        }
    }

    struct CancelledBackend;

    impl ColorPickerDialogBackend for CancelledBackend {
        fn pick_color(&self, _initial: Option<[u8; 4]>) -> Option<[u8; 4]> {
            None
        }

        fn pick_color_result(&self, _initial: Option<[u8; 4]>) -> ColorPickerResult {
            ColorPickerResult::Cancelled
        }
    }

    #[test]
    fn picks_and_formats_rgba_color() {
        assert_eq!(
            pick_color_dialog_with(Some([1, 2, 3, 255]), &NoopColorPickerDialogBackend),
            None
        );
        assert!(matches!(
            pick_color_dialog_detailed_with(Some([1, 2, 3, 255]), &NoopColorPickerDialogBackend),
            ColorPickerResult::Unavailable(_)
        ));

        let backend = FixedColorBackend(Some([0x12, 0x34, 0xAB, 0xFF]));
        let picked = pick_color_dialog_with(None, &backend).expect("picked color");
        assert_eq!(picked, [0x12, 0x34, 0xAB, 0xFF]);
        assert_eq!(format_rgba_hex(picked), "#1234ABFF");

        let fallback = FixedColorBackend(None);
        assert_eq!(
            pick_color_dialog_with(Some([10, 20, 30, 255]), &fallback),
            Some([10, 20, 30, 255])
        );
    }

    #[test]
    fn reports_cancellation_consistently() {
        let cancelled = pick_color_dialog_detailed_with(Some([1, 2, 3, 255]), &CancelledBackend);
        assert!(cancelled.is_cancelled());
        assert_eq!(cancelled.color(), None);

        let picked =
            pick_color_dialog_detailed_with(None, &FixedColorBackend(Some([1, 2, 3, 255])));
        assert_eq!(picked, ColorPickerResult::Picked([1, 2, 3, 255]));
    }

    #[test]
    fn host_bridge_overrides_the_default_backend() {
        let _guard = BRIDGE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_color_picker_dialog_backend(Arc::new(FixedColorBackend(Some([9, 8, 7, 255]))));
        assert_eq!(
            pick_color_dialog_detailed(Some([0, 0, 0, 255])),
            ColorPickerResult::Picked([9, 8, 7, 255])
        );
        clear_color_picker_dialog_backend();
        assert!(registered_color_picker_backend().is_none());
    }

    #[test]
    fn parses_native_dialog_output_and_scripts() {
        assert_eq!(
            parse_applescript_color("65535, 0, 32896\n"),
            Some([255, 0, 128, 255])
        );
        assert_eq!(parse_applescript_color("0,0,0"), Some([0, 0, 0, 255]));
        assert_eq!(parse_applescript_color("70000,0,0"), None);

        assert_eq!(parse_windows_color("12, 34, 171"), Some([12, 34, 171, 255]));
        assert_eq!(parse_windows_color("256,0,0"), None);

        assert_eq!(
            parse_linux_color("rgb(255, 0, 128)"),
            Some([255, 0, 128, 255])
        );
        assert_eq!(parse_linux_color("#ff008080"), Some([255, 0, 128, 128]));
        assert_eq!(parse_rgba_hex("1é234"), None);
        assert_eq!(parse_rgba_hex("#12é456"), None);
        assert_eq!(parse_rgba_hex("#gggggg"), None);
        assert_eq!(
            parse_linux_color("rgba(255, 0, 128, 0.5)"),
            Some([255, 0, 128, 128])
        );
        assert_eq!(parse_linux_color("rgba(1, 2, 3, NaN)"), None);
        assert_eq!(parse_linux_color("rgba(1, 2, 3, inf)"), None);

        assert!(applescript_color_script(Some([255, 0, 128, 255])).contains("{65535, 0, 32896}"));
        assert!(!applescript_color_script(None).contains("default color"));
        assert!(powershell_color_script(Some([1, 2, 3, 255])).contains("FromArgb(1, 2, 3)"));
        assert!(powershell_color_script(None).contains("FromArgb(0, 0, 0)"));
        assert_eq!(
            zenity_color_args(Some([255, 0, 128, 255])),
            vec!["--color-selection", "--show-palette", "--color=#FF0080"]
        );
    }

    #[test]
    fn native_backend_smoke_runs_when_enabled() {
        if std::env::var_os("AMEUI_PLATFORM_SMOKE").is_none() {
            return;
        }
        // Interactive: presents the real OS color picker and checks cancellation
        // or an RGBA color is returned deterministically.
        let result = pick_color_dialog_detailed(Some([255, 0, 0, 255]));
        match result {
            ColorPickerResult::Picked(color) => assert_eq!(color[3], 255),
            ColorPickerResult::Cancelled | ColorPickerResult::Unavailable(_) => {}
        }
    }
}
