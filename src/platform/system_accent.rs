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

/// Native OS accent color backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSystemAccentBackend;

impl SystemAccentBackend for NativeSystemAccentBackend {
    fn accent_color(&self) -> Option<AccentColorRgba> {
        native_accent_color()
    }
}

#[cfg(target_os = "linux")]
fn native_accent_color() -> Option<AccentColorRgba> {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return None;
    }
    let mut command = super::cli_runner::CliCommand::new("dbus-send");
    command
        .args(portal_accent_color_args())
        .timeout(std::time::Duration::from_secs(3));
    let output = command.run().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_portal_accent_color_response(&stdout)
}

#[cfg(target_os = "linux")]
fn portal_accent_color_args() -> Vec<String> {
    vec![
        "--session".to_string(),
        "--print-reply".to_string(),
        "--dest=org.freedesktop.portal.Desktop".to_string(),
        "/org/freedesktop/portal/desktop".to_string(),
        "org.freedesktop.portal.Settings.ReadOne".to_string(),
        "string:org.freedesktop.appearance".to_string(),
        "string:accent-color".to_string(),
    ]
}

/// Parses the `ReadOne("org.freedesktop.appearance", "accent-color")`
/// response into an opaque RGBA accent color.
#[must_use]
pub fn parse_portal_accent_color_response(response: &str) -> Option<AccentColorRgba> {
    let tokens: Vec<&str> = response.split_whitespace().collect();
    let mut components: Vec<f64> = Vec::new();
    let mut index = 0;
    while index + 1 < tokens.len() {
        if tokens[index] == "double" {
            if let Ok(value) = tokens[index + 1].parse::<f64>()
                && value.is_finite()
            {
                components.push(value);
            }
            index += 2;
            continue;
        }
        index += 1;
    }
    if components.len() < 3 {
        return None;
    }
    let to_u8 = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(AccentColorRgba::rgb(
        to_u8(components[0]),
        to_u8(components[1]),
        to_u8(components[2]),
    ))
}

#[cfg(target_os = "macos")]
fn native_accent_color() -> Option<AccentColorRgba> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    let color_class = AnyClass::get(c"NSColor")?;
    let space_class = AnyClass::get(c"NSColorSpace")?;
    // SAFETY: Objective-C message send uses the validated receiver and selector types.
    let color: *mut AnyObject = unsafe { msg_send![color_class, controlAccentColor] };
    if color.is_null() {
        return None;
    }
    // SAFETY: Objective-C message send uses the validated receiver and selector types.
    let srgb_space: *mut AnyObject = unsafe { msg_send![space_class, sRGBColorSpace] };
    let converted: *mut AnyObject = if srgb_space.is_null() {
        color
    } else {
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe { msg_send![color, colorUsingColorSpace: srgb_space] }
    };
    if converted.is_null() {
        return None;
    }
    // SAFETY: Objective-C message send uses the validated receiver and selector types.
    let r: f64 = unsafe { msg_send![converted, redComponent] };
    let g: f64 = unsafe { msg_send![converted, greenComponent] };
    let b: f64 = unsafe { msg_send![converted, blueComponent] };
    let a: f64 = unsafe { msg_send![converted, alphaComponent] };
    if ![r, g, b, a].iter().all(|v| v.is_finite()) {
        return None;
    }
    let to_u8 = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(AccentColorRgba {
        r: to_u8(r),
        g: to_u8(g),
        b: to_u8(b),
        a: to_u8(a),
    })
}

#[cfg(target_os = "windows")]
fn native_accent_color() -> Option<AccentColorRgba> {
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmGetColorizationColor(colorization_color: *mut u32, opaque_blend: *mut i32) -> i32;
    }
    let mut argb = 0u32;
    let mut blend = 0i32;
    // SAFETY: both pointers are valid writable locals.
    let hr = unsafe { DwmGetColorizationColor(&mut argb, &mut blend) };
    if hr != 0 {
        return None;
    }
    let r = ((argb >> 16) & 0xFF) as u8;
    let g = ((argb >> 8) & 0xFF) as u8;
    let b = (argb & 0xFF) as u8;
    Some(AccentColorRgba::rgb(r, g, b))
}

#[cfg(target_os = "android")]
fn native_accent_color() -> Option<AccentColorRgba> {
    use jni::objects::{JObject, JValue};
    use jni::{jni_sig, jni_str};
    use std::mem::ManuallyDrop;
    let app = crate::platform::android::android_app()?;
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return None;
    }
    // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr) };
    let raw = vm
        .attach_current_thread(
            |env: &mut jni::Env<'_>| -> Result<i32, jni::errors::Error> {
                let outcome = (|| -> Result<i32, jni::errors::Error> {
                    // SAFETY: the activity JNI pointer comes from the live AndroidApp handle and is borrowed without taking ownership.
                    let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                    let resources = env
                        .call_method(
                            &*activity,
                            jni_str!("getResources"),
                            jni_sig!("()Landroid/content/res/Resources;"),
                            &[],
                        )?
                        .l()?;
                    let name = env.new_string("system_accent1_500")?;
                    let kind = env.new_string("color")?;
                    let package = env.new_string("android")?;
                    let identifier: i32 = env
                        .call_method(
                            &resources,
                            jni_str!("getIdentifier"),
                            jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)I"),
                            &[
                                JValue::Object(&name),
                                JValue::Object(&kind),
                                JValue::Object(&package),
                            ],
                        )?
                        .i()?;
                    if identifier == 0 {
                        return Ok(0);
                    }
                    let color: i32 = env
                        .call_method(
                            &resources,
                            jni_str!("getColor"),
                            jni_sig!("(I)I"),
                            &[JValue::Int(identifier)],
                        )?
                        .i()?;
                    Ok(color)
                })();
                if outcome.is_err() {
                    let _ = crate::platform::clear_and_describe_exception(env);
                }
                outcome
            },
        )
        .ok()?;
    if raw == 0 {
        return None;
    }
    let argb = raw as u32;
    Some(AccentColorRgba {
        r: ((argb >> 16) & 0xFF) as u8,
        g: ((argb >> 8) & 0xFF) as u8,
        b: (argb & 0xFF) as u8,
        a: ((argb >> 24) & 0xFF) as u8,
    })
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    target_os = "android"
)))]
fn native_accent_color() -> Option<AccentColorRgba> {
    None
}

/// Returns the OS accent color using the default native platform backend.
#[must_use]
pub fn system_accent_color() -> Option<AccentColorRgba> {
    NativeSystemAccentBackend.accent_color()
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

    #[test]
    fn parses_portal_accent_color_variant() {
        let response = "method return\n   variant       struct {\n      double 0.25098039215686274\n      double 0.4784313725490196\n      double 0.8705882352941177\n   }\n";
        assert_eq!(
            parse_portal_accent_color_response(response),
            Some(AccentColorRgba::rgb(64, 122, 222))
        );
        assert_eq!(parse_portal_accent_color_response("method return"), None);
        let clamped = "double -1.0\ndouble 2.0\ndouble 0.5";
        assert_eq!(
            parse_portal_accent_color_response(clamped),
            Some(AccentColorRgba::rgb(0, 255, 128))
        );
    }
}
