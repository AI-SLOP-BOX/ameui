//! Safe outgoing external URL launcher contract (`open_external_url`) (#873).
//!
//! Backends must hand the validated URL directly to the OS default-handler
//! API or spawn the handler with the URL as one literal argument. They must
//! never invoke a shell or interpolate the URL into a command string.

/// Allowed outgoing URL schemes for `open_external_url`.
pub const ALLOWED_URL_SCHEMES: &[&str] = &["https", "http", "mailto"];

/// Maximum accepted external URL length in bytes.
pub const MAX_EXTERNAL_URL_LEN: usize = 2048;

fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch as u32,
        0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069
    )
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn has_percent_encoded_control(url: &str) -> bool {
    let bytes = url.as_bytes();
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == b'%'
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            let value = high * 16 + low;
            if value < 0x20 || value == 0x7F {
                return true;
            }
            index += 3;
            continue;
        }
        index += 1;
    }
    false
}

fn validate_port(port: &str) -> Result<(), String> {
    if port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("external URL authority has an invalid port".to_string());
    }
    port.parse::<u16>()
        .map(|_| ())
        .map_err(|_| "external URL authority has an invalid port".to_string())
}

fn validate_host(host: &str) -> Result<(), String> {
    if host.is_empty() || host == "." || host == ".." || host.starts_with('.') {
        return Err("external URL authority has an invalid host".to_string());
    }
    if host.len() > 253 {
        return Err("external URL authority host is too long".to_string());
    }
    if host.chars().any(|ch| {
        ch.is_whitespace()
            || ch.is_control()
            || matches!(ch, '/' | '\\' | '@' | '?' | '#' | ':' | '[' | ']')
    }) {
        return Err("external URL authority has an invalid host".to_string());
    }
    Ok(())
}

fn validate_http_authority(authority: &str) -> Result<(), String> {
    if authority.is_empty() {
        return Err("external URL must include an authority".to_string());
    }
    if authority.contains('@') {
        return Err("external URL must not include credentials".to_string());
    }
    if let Some(without_open) = authority.strip_prefix('[') {
        let Some((host, after)) = without_open.split_once(']') else {
            return Err("external URL authority has an invalid IPv6 host".to_string());
        };
        if host.is_empty()
            || !host
                .chars()
                .all(|ch| ch.is_ascii_hexdigit() || matches!(ch, ':' | '.' | '%'))
        {
            return Err("external URL authority has an invalid IPv6 host".to_string());
        }
        if !after.is_empty() {
            let port = after
                .strip_prefix(':')
                .ok_or_else(|| "external URL authority has an invalid host".to_string())?;
            validate_port(port)?;
        }
        return Ok(());
    }
    if authority.matches(':').count() > 1 {
        return Err("external URL authority has an invalid host".to_string());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    validate_host(host)?;
    if let Some(port) = port {
        validate_port(port)?;
    }
    Ok(())
}

fn validate_http_url(rest: &str) -> Result<(), String> {
    let Some(authority_and_path) = rest.strip_prefix("//") else {
        return Err("http URL must include an authority".to_string());
    };
    if rest.contains('\\') {
        return Err("http URL must not contain backslashes".to_string());
    }
    let authority = authority_and_path
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    validate_http_authority(authority)
}

fn validate_mailto_url(rest: &str) -> Result<(), String> {
    let address = rest.split('?').next().unwrap_or_default();
    if address.is_empty() {
        return Err("mailto URL must include an address".to_string());
    }
    for mailbox in address.split(',') {
        let Some((local, domain)) = mailbox.split_once('@') else {
            return Err("mailto URL address is invalid".to_string());
        };
        if local.is_empty()
            || domain.is_empty()
            || domain.contains('@')
            || mailbox
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err("mailto URL address is invalid".to_string());
        }
    }
    Ok(())
}

/// Extracts the lowercased URL scheme from `url`, when present.
#[must_use]
pub fn url_scheme(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let (scheme, rest) = trimmed.split_once(':')?;
    if scheme.is_empty() || rest.is_empty() {
        return None;
    }
    Some(scheme.to_ascii_lowercase())
}

/// Validates that `url` uses an allowlisted scheme, has a valid authority,
/// and contains no control, bidirectional, or percent-encoded control
/// characters. Error messages never include the URL.
pub fn validate_external_url(url: &str) -> Result<(), String> {
    if url.len() > MAX_EXTERNAL_URL_LEN {
        return Err("external URL exceeds maximum length".to_string());
    }
    if url
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return Err("external URL must not contain control characters".to_string());
    }
    if url.chars().any(is_bidi_control) {
        return Err("external URL must not contain bidirectional control characters".to_string());
    }
    if has_percent_encoded_control(url) {
        return Err("external URL must not contain percent-encoded control characters".to_string());
    }
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("external URL must not be empty".to_string());
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err("external URL must not contain whitespace".to_string());
    }
    let Some((scheme, rest)) = trimmed.split_once(':') else {
        return Err("external URL is missing a scheme".to_string());
    };
    if rest.is_empty() {
        return Err("external URL body must not be empty".to_string());
    }
    let lower = scheme.to_ascii_lowercase();
    if !ALLOWED_URL_SCHEMES.contains(&lower.as_str()) {
        return Err("external URL scheme is not allowed".to_string());
    }
    match lower.as_str() {
        "http" | "https" => validate_http_url(rest),
        "mailto" => validate_mailto_url(rest),
        _ => Err("external URL scheme is not allowed".to_string()),
    }
}

/// Shared URL validation for the portal and external-URL allowlists.
pub(crate) fn validate_allowed_url<'a>(
    url: &'a str,
    allowed: &[&str],
    label: &str,
) -> Result<&'a str, String> {
    validate_external_url(url)?;
    let scheme = url_scheme(url).ok_or_else(|| format!("{label} is missing a scheme"))?;
    if !allowed
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(&scheme))
    {
        return Err(format!("{label} scheme is not allowed"));
    }
    Ok(url)
}

/// Returns `true` when `url` passes [`validate_external_url`].
#[must_use]
pub fn is_allowed_external_url(url: &str) -> bool {
    validate_external_url(url).is_ok()
}

/// Host backend contract for opening validated external URLs in the OS default handler.
///
/// Implementations must launch the URL directly without a shell: never use
/// `sh -c`, `cmd /C`, command concatenation, or string interpolation.
pub trait ExternalUrlBackend {
    fn open_url(&self, url: &str) -> Result<(), String>;
}

/// Default no-op backend returning an explicit unsupported error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopExternalUrlBackend;

impl ExternalUrlBackend for NoopExternalUrlBackend {
    fn open_url(&self, _url: &str) -> Result<(), String> {
        Err("open_external_url is not connected on this platform".to_string())
    }
}

/// Validates and opens `url` via `backend`.
pub fn open_external_url_with(url: &str, backend: &dyn ExternalUrlBackend) -> Result<(), String> {
    validate_external_url(url)?;
    backend.open_url(url.trim())
}

/// Native OS default-handler backend.
///
/// Every platform launches the already validated URL directly without a
/// shell. On unsupported targets the backend returns an explicit error.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeExternalUrlBackend;

impl ExternalUrlBackend for NativeExternalUrlBackend {
    fn open_url(&self, url: &str) -> Result<(), String> {
        native_open_url(url)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run_url_handler(program: &str, args: &[&str]) -> Result<(), String> {
    let mut command = super::cli_runner::CliCommand::new(program);
    command.args(args.iter().map(|arg| (*arg).to_string()));
    command
        .run_checked()
        .map(|_| ())
        .map_err(|_| "could not launch the default URL handler".to_string())
}

#[cfg(target_os = "linux")]
fn native_open_url(url: &str) -> Result<(), String> {
    run_url_handler("xdg-open", &[url])
}

#[cfg(target_os = "macos")]
fn native_open_url(url: &str) -> Result<(), String> {
    run_url_handler("/usr/bin/open", &["--", url])
}

#[cfg(target_os = "windows")]
fn native_open_url(url: &str) -> Result<(), String> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> *mut std::ffi::c_void;
    }
    let operation: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: both wide strings are NUL-terminated and outlive the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if (result as usize) <= 32 {
        Err("could not launch the default URL handler".to_string())
    } else {
        Ok(())
    }
}

#[cfg(target_os = "ios")]
fn native_open_url(url: &str) -> Result<(), String> {
    use objc2_foundation::{MainThreadMarker, NSString, NSURL};
    use objc2_ui_kit::UIApplication;
    let text = NSString::from_str(url);
    // SAFETY: `text` is a live NSString; `URLWithString` returns an autoreleased NSURL or nil, checked by the `let ... else`.
    let Some(ns_url) = (unsafe { NSURL::URLWithString(&text) }) else {
        return Err("external URL could not be represented as an NSURL".to_string());
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return Err("open_external_url must run on the main thread on iOS".to_string());
    };
    let app = UIApplication::sharedApplication(mtm);
    #[allow(deprecated)]
    // SAFETY: `app` and `ns_url` are live Objective-C objects and `openURL:` takes one argument matching the selector signature.
    let ok: bool = unsafe { objc2::msg_send![&*app, openURL: &*ns_url] };
    if ok {
        Ok(())
    } else {
        Err("could not launch the default URL handler".to_string())
    }
}

#[cfg(target_os = "android")]
fn native_open_url(url: &str) -> Result<(), String> {
    use jni::objects::JValue;
    use jni::{jni_sig, jni_str};
    let app = crate::platform::android::android_app()
        .ok_or_else(|| "AndroidApp is not registered".to_string())?;
    let Some((vm, act_ptr)) = crate::platform::android::jni_vm_and_activity(app) else {
        return Err("Android JVM or activity pointer is null".to_string());
    };
    let result =
        vm.attach_current_thread(|env: &mut jni::Env<'_>| -> Result<(), jni::errors::Error> {
            let activity = crate::platform::android::activity_ref(env, act_ptr);
            let parsed = (|| -> Result<(), jni::errors::Error> {
                let uri_text = env.new_string(url)?;
                let uri = env
                    .call_static_method(
                        jni_str!("android/net/Uri"),
                        jni_str!("parse"),
                        jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                        &[JValue::Object(&uri_text)],
                    )?
                    .l()?;
                let action = env.new_string("android.intent.action.VIEW")?;
                let intent = env.new_object(
                    jni_str!("android/content/Intent"),
                    jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"),
                    &[JValue::Object(&action), JValue::Object(&uri)],
                )?;
                env.call_method(
                    &*activity,
                    jni_str!("startActivity"),
                    jni_sig!("(Landroid/content/Intent;)V"),
                    &[JValue::Object(&intent)],
                )?;
                Ok(())
            })();
            if parsed.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
                return Err(jni::errors::Error::JavaException);
            }
            Ok(())
        });
    result.map_err(|_| "could not launch the default URL handler".to_string())
}

#[cfg(target_arch = "wasm32")]
fn native_open_url(url: &str) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| "browser Window is unavailable".to_string())?;
    match window.open_with_url(url) {
        Ok(Some(_)) => Ok(()),
        _ => Err("could not open the URL in a new browser window".to_string()),
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "macos",
    target_os = "windows",
    target_os = "ios",
    target_os = "android",
    target_arch = "wasm32"
)))]
fn native_open_url(_url: &str) -> Result<(), String> {
    Err("open_external_url is not connected on this platform".to_string())
}

/// Validates and opens `url` using the default platform backend.
pub fn open_external_url(url: &str) -> Result<(), String> {
    open_external_url_with(url, &NativeExternalUrlBackend)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingUrl(RefCell<Vec<String>>);
    impl ExternalUrlBackend for RecordingUrl {
        fn open_url(&self, url: &str) -> Result<(), String> {
            self.0.borrow_mut().push(url.to_string());
            Ok(())
        }
    }

    #[test]
    fn allowlists_schemes_and_forwards_valid_urls() {
        assert_eq!(url_scheme("HTTPS://example.com"), Some("https".to_string()));
        assert_eq!(url_scheme("no-scheme"), None);
        assert!(is_allowed_external_url("https://example.com"));
        assert!(is_allowed_external_url(
            "http://example.com:8080/path?q=1#frag"
        ));
        assert!(is_allowed_external_url("https://[::1]:8443/path"));
        assert!(is_allowed_external_url("mailto:test@example.com"));
        assert!(!is_allowed_external_url("javascript:alert(1)"));

        assert!(open_external_url("javascript:alert(1)").is_err());
        assert!(open_external_url("file:///etc/passwd").is_err());
        assert!(open_external_url("https://example.com\n").is_err());
        assert!(is_allowed_external_url("https://example.com"));

        let backend = RecordingUrl(RefCell::new(Vec::new()));
        open_external_url_with("https://example.com", &backend).unwrap();
        open_external_url_with("mailto:test@example.com", &backend).unwrap();
        assert_eq!(
            backend.0.borrow().as_slice(),
            &["https://example.com", "mailto:test@example.com"]
        );
    }

    #[test]
    fn rejects_length_control_bidi_and_encoded_newline_inputs() {
        let long = format!("https://example.com/{}", "a".repeat(MAX_EXTERNAL_URL_LEN));
        assert!(validate_external_url(&long).is_err());
        assert!(validate_external_url("https://example.com/path\t").is_err());
        assert!(validate_external_url("https://example.com/\u{202E}gnp.exe").is_err());
        assert!(validate_external_url("https://example.com/\u{2066}hidden").is_err());
        assert!(validate_external_url("https://example.com/%0aHost:evil").is_err());
        assert!(validate_external_url("https://example.com/%0D%0AHeader").is_err());
        assert!(validate_external_url("https://example.com/%00").is_err());
        assert!(validate_external_url("https://example.com/100%25").is_ok());
    }

    #[test]
    fn rejects_malformed_authorities_and_mailto_addresses() {
        assert!(validate_external_url("https:").is_err());
        assert!(validate_external_url("https:example.com").is_err());
        assert!(validate_external_url("https:/example.com").is_err());
        assert!(validate_external_url("https:///path").is_err());
        assert!(validate_external_url("https://").is_err());
        assert!(validate_external_url("https://user:pass@example.com").is_err());
        assert!(validate_external_url("https://example.com@evil.test").is_err());
        assert!(validate_external_url("https://:443").is_err());
        assert!(validate_external_url("https://example.com:").is_err());
        assert!(validate_external_url("https://example.com:99999").is_err());
        assert!(validate_external_url("https://example.com:abc").is_err());
        assert!(validate_external_url("https://[::1").is_err());
        assert!(validate_external_url("https://[zz]/").is_err());
        assert!(validate_external_url("https://example.com\\evil.test").is_err());
        assert!(validate_external_url("mailto:").is_err());
        assert!(validate_external_url("mailto:not-an-address").is_err());
        assert!(validate_external_url("mailto:a@b@c").is_err());
        assert!(validate_external_url("mailto:test@example.com?subject=hello").is_ok());
    }

    #[test]
    fn allowed_url_rejects_schemes_outside_the_caller_slice() {
        assert!(validate_allowed_url("https://example.com", &["https"], "portal uri").is_ok());
        assert_eq!(
            validate_allowed_url("http://example.com", &["https"], "portal uri").unwrap_err(),
            "portal uri scheme is not allowed"
        );
        assert_eq!(
            validate_allowed_url("mailto:test@example.com", &["https"], "portal uri").unwrap_err(),
            "portal uri scheme is not allowed"
        );
        assert!(validate_allowed_url("javascript:alert(1)", &["https"], "portal uri").is_err());
        assert!(
            validate_allowed_url("https://example.com", ALLOWED_URL_SCHEMES, "portal uri").is_ok()
        );
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn url_handler_propagates_nonzero_exit_status() {
        assert!(run_url_handler("false", &[]).is_err());
        assert!(run_url_handler("true", &[]).is_ok());
    }

    #[test]
    fn errors_do_not_echo_url_or_credentials() {
        let credential_url = "https://user:super-secret@example.com";
        let error = validate_external_url(credential_url).unwrap_err();
        assert!(!error.contains("super-secret"));
        assert!(!error.contains(credential_url));

        let long = format!("https://example.com/{}", "secret".repeat(500));
        let error = validate_external_url(&long).unwrap_err();
        assert!(!error.contains("secret"));

        let unsupported =
            open_external_url_with("https://user:secret@example.com", &NoopExternalUrlBackend)
                .unwrap_err();
        assert!(!unsupported.contains("secret"));
    }
}
