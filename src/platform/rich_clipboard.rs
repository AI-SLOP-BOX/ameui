//! Rich-text (HTML/RTF) clipboard adapters, plain-text fallbacks, and size validation (#2286).

/// Maximum accepted size in bytes for a rich clipboard payload (HTML or RTF).
pub const MAX_RICH_CLIPBOARD_BYTES: usize = 8 * 1024 * 1024;

/// Rich clipboard flavor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RichClipboardKind {
    Html,
    Rtf,
}

impl RichClipboardKind {
    /// Stable lowercase name used in validation errors.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Html => "html",
            Self::Rtf => "rtf",
        }
    }
}

/// Validates a rich clipboard payload against the default size limit.
pub fn validate_rich_clipboard_payload(
    kind: RichClipboardKind,
    payload: &str,
) -> Result<(), String> {
    validate_rich_clipboard_payload_with_limit(kind, payload, MAX_RICH_CLIPBOARD_BYTES)
}

/// Validates a rich clipboard payload against `limit` bytes and rejects blanks.
pub fn validate_rich_clipboard_payload_with_limit(
    kind: RichClipboardKind,
    payload: &str,
    limit: usize,
) -> Result<(), String> {
    if payload.trim().is_empty() {
        return Err(format!(
            "{} clipboard payload must not be empty",
            kind.as_str()
        ));
    }
    validate_rich_payload_len(kind, payload.len(), limit)
}

fn validate_rich_payload_len(
    kind: RichClipboardKind,
    len: usize,
    limit: usize,
) -> Result<(), String> {
    if len > limit {
        return Err(format!(
            "{} clipboard payload is {} bytes, exceeding the {} byte limit",
            kind.as_str(),
            len,
            limit
        ));
    }
    Ok(())
}

/// Extracts a plain-text fallback from HTML for the clipboard's text flavor.
#[must_use]
pub fn html_to_plain_text(html: &str) -> String {
    let without_scripts = strip_script_and_style(html);
    let with_blocks = strip_tags_preserving_blocks(&without_scripts);
    normalize_whitespace(&decode_html_entities(&with_blocks))
}

/// Extracts a plain-text fallback from RTF for the clipboard's text flavor.
#[must_use]
pub fn rtf_to_plain_text(rtf: &str) -> String {
    let bytes = rtf.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'}' => i += 1,
            b'\\' => {
                i += 1;
                if i >= bytes.len() {
                    break;
                }
                match bytes[i] {
                    b'\\' | b'{' | b'}' => {
                        out.push(bytes[i] as char);
                        i += 1;
                    }
                    b'~' => {
                        out.push(' ');
                        i += 1;
                    }
                    b'\'' => {
                        if i + 2 < bytes.len()
                            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                            && let Ok(byte) = u8::from_str_radix(hex, 16)
                        {
                            out.push(cp1252_char(byte));
                            i += 3;
                        } else {
                            i += 1;
                        }
                    }
                    b'u' => {
                        i += 1;
                        let start = i;
                        if i < bytes.len() && bytes[i] == b'-' {
                            i += 1;
                        }
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                        if let Ok(code) = std::str::from_utf8(&bytes[start..i])
                            .unwrap_or("")
                            .parse::<i32>()
                        {
                            let code = if code < 0 { code + 65536 } else { code } as u32;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        if i < bytes.len() && !matches!(bytes[i], b'\\' | b'{' | b'}') {
                            i += rtf
                                .get(i..)
                                .and_then(|tail| tail.chars().next())
                                .map_or(1, char::len_utf8);
                        }
                    }
                    b'\n' | b'\r' => {
                        out.push('\n');
                        i += 1;
                    }
                    _ => {
                        let start = i;
                        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                            i += 1;
                        }
                        let word = std::str::from_utf8(&bytes[start..i]).unwrap_or("");
                        if i < bytes.len() && bytes[i] == b'-' {
                            i += 1;
                        }
                        while i < bytes.len() && bytes[i].is_ascii_digit() {
                            i += 1;
                        }
                        if i < bytes.len() && bytes[i] == b' ' {
                            i += 1;
                        }
                        match word {
                            "par" | "line" => out.push('\n'),
                            "tab" => out.push('\t'),
                            _ => {}
                        }
                    }
                }
            }
            b'\r' | b'\n' => i += 1,
            other if other < 0x80 => {
                out.push(cp1252_char(other));
                i += 1;
            }
            _ => {
                let Some(ch) = rtf[i..].chars().next() else {
                    break;
                };
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    normalize_whitespace(&out)
}

/// Maps a byte from RTF's default `\ansi` (Windows-1252) charset to Unicode.
fn cp1252_char(byte: u8) -> char {
    match byte {
        0x80 => '\u{20AC}',
        0x82 => '\u{201A}',
        0x83 => '\u{0192}',
        0x84 => '\u{201E}',
        0x85 => '\u{2026}',
        0x86 => '\u{2020}',
        0x87 => '\u{2021}',
        0x88 => '\u{02C6}',
        0x89 => '\u{2030}',
        0x8A => '\u{0160}',
        0x8B => '\u{2039}',
        0x8C => '\u{0152}',
        0x8E => '\u{017D}',
        0x91 => '\u{2018}',
        0x92 => '\u{2019}',
        0x93 => '\u{201C}',
        0x94 => '\u{201D}',
        0x95 => '\u{2022}',
        0x96 => '\u{2013}',
        0x97 => '\u{2014}',
        0x98 => '\u{02DC}',
        0x99 => '\u{2122}',
        0x9A => '\u{0161}',
        0x9B => '\u{203A}',
        0x9C => '\u{0153}',
        0x9E => '\u{017E}',
        0x9F => '\u{0178}',
        _ => char::from(byte),
    }
}

fn strip_script_and_style(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len());
    let mut pos = 0;
    while pos < html.len() {
        let script = lower[pos..].find("<script").map(|offset| pos + offset);
        let style = lower[pos..].find("<style").map(|offset| pos + offset);
        let next = match (script, style) {
            (Some(script), Some(style)) if style < script => Some((style, "</style")),
            (Some(script), _) => Some((script, "</script")),
            (None, Some(style)) => Some((style, "</style")),
            (None, None) => None,
        };
        let Some((idx, close_tag)) = next else {
            out.push_str(&html[pos..]);
            break;
        };
        out.push_str(&html[pos..idx]);
        match lower[idx..].find(close_tag) {
            Some(offset) => {
                let close_idx = idx + offset;
                match html[close_idx..].find('>') {
                    Some(gt) => pos = close_idx + gt + 1,
                    None => pos = html.len(),
                }
            }
            None => pos = html.len(),
        }
    }
    out
}

fn strip_tags_preserving_blocks(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end_rel) = rest[start..].find('>') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let tag = &rest[start + 1..start + end_rel];
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            name.as_str(),
            "br" | "p"
                | "div"
                | "li"
                | "tr"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "blockquote"
                | "pre"
        ) {
            out.push('\n');
        }
        rest = &rest[start + end_rel + 1..];
    }
    out.push_str(rest);
    out
}

fn decode_html_entities(text: &str) -> String {
    const MAX_ENTITY_BODY_BYTES: usize = 32;
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        let after = &rest[idx..];
        let body = &after[1..];
        let scan_len = body.len().min(MAX_ENTITY_BODY_BYTES + 1);
        let semi = body.as_bytes()[..scan_len]
            .iter()
            .position(|&byte| byte == b';')
            .map(|end| end + 1);
        if let Some(semi) = semi {
            let entity = &after[1..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ => {
                    if let Some(hex) = entity
                        .strip_prefix("#x")
                        .or_else(|| entity.strip_prefix("#X"))
                    {
                        u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                    } else if let Some(dec) = entity.strip_prefix('#') {
                        dec.parse::<u32>().ok().and_then(char::from_u32)
                    } else {
                        None
                    }
                }
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &after[1..];
    }
    out.push_str(rest);
    out
}

fn normalize_whitespace(text: &str) -> String {
    let mut lines = Vec::new();
    for line in text.lines() {
        let joined = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !joined.is_empty() {
            lines.push(joined);
        }
    }
    lines.join("\n")
}

/// Decodes RTF clipboard bytes: UTF-8 when valid, otherwise the RTF default
/// Windows-1252 charset.
fn rtf_bytes_to_string(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|&byte| cp1252_char(byte)).collect(),
    }
}

#[cfg(target_os = "linux")]
fn linux_prefers_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty())
}

#[cfg(target_os = "windows")]
fn powershell_single_quoted(path: &std::path::Path) -> String {
    super::escape_powershell_single_quoted(&path.to_string_lossy())
}

/// Reads RTF from the native desktop clipboard (`Ok(None)` when no RTF is present).
pub fn read_native_rtf() -> Result<Option<String>, String> {
    let rtf = read_native_rtf_unbounded()?;
    if let Some(payload) = &rtf {
        validate_rich_payload_len(
            RichClipboardKind::Rtf,
            payload.len(),
            MAX_RICH_CLIPBOARD_BYTES,
        )?;
    }
    Ok(rtf)
}

fn read_native_rtf_unbounded() -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeRTF};
        use objc2_foundation::MainThreadMarker;
        let Some(_mtm) = MainThreadMarker::new() else {
            return Err("native RTF clipboard reads must run on the main thread".to_string());
        };
        // SAFETY: `MainThreadMarker` proves main-thread affinity for NSPasteboard's shared singleton.
        let pasteboard = unsafe { NSPasteboard::generalPasteboard() };
        // SAFETY: `pasteboard` is a live singleton and `NSPasteboardTypeRTF` is a valid type constant; may return nil.
        let Some(data) = (unsafe { pasteboard.dataForType(NSPasteboardTypeRTF) }) else {
            return Ok(None);
        };
        validate_rich_payload_len(
            RichClipboardKind::Rtf,
            data.length(),
            MAX_RICH_CLIPBOARD_BYTES,
        )?;
        let bytes = data.bytes().to_vec();
        Ok(Some(rtf_bytes_to_string(&bytes)))
    }
    #[cfg(target_os = "windows")]
    {
        let script = concat!(
            "Add-Type -AssemblyName System.Windows.Forms; ",
            "$d = [System.Windows.Forms.Clipboard]::GetDataObject(); ",
            "if ($d -and $d.GetDataPresent('Rich Text Format')) { ",
            "$v = $d.GetData('Rich Text Format'); ",
            "if ($v -is [System.IO.MemoryStream]) { [Convert]::ToBase64String($v.ToArray()) } ",
            "elseif ($v -is [string]) { [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($v)) } ",
            "}"
        );
        let output = super::cli_runner::powershell_command(script)
            .run()
            .map_err(|error| format!("powershell could not be launched: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "Windows RTF clipboard read failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let encoded = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if encoded.is_empty() {
            return Ok(None);
        }
        use base64::Engine as _;
        let encoded_limit = MAX_RICH_CLIPBOARD_BYTES.div_ceil(3) * 4;
        if encoded.len() > encoded_limit {
            return Err(format!(
                "RTF clipboard payload exceeds {MAX_RICH_CLIPBOARD_BYTES} bytes"
            ));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|error| format!("RTF base64 decode failed: {error}"))?;
        if bytes.len() > MAX_RICH_CLIPBOARD_BYTES {
            return Err(format!(
                "RTF clipboard payload exceeds {MAX_RICH_CLIPBOARD_BYTES} bytes"
            ));
        }
        Ok(Some(rtf_bytes_to_string(&bytes)))
    }
    #[cfg(target_os = "linux")]
    {
        let mut candidates: Vec<(&str, Vec<&str>)> = Vec::new();
        let wayland_session = linux_prefers_wayland();
        let x11_session = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        if wayland_session {
            candidates.push(("wl-paste", vec!["--no-newline", "--type", "text/rtf"]));
        }
        if !wayland_session || x11_session {
            candidates.push((
                "xclip",
                vec!["-selection", "clipboard", "-o", "-t", "text/rtf"],
            ));
        }
        let mut saw_tool = false;
        let mut environment_error: Option<String> = None;
        for (program, args) in candidates {
            let output = match super::cli_runner::CliCommand::new(program)
                .args(&args)
                .timeout(std::time::Duration::from_secs(10))
                .run()
            {
                Ok(output) => output,
                Err(super::cli_runner::CliError::Missing { .. }) => continue,
                Err(error) => return Err(error.to_string()),
            };
            saw_tool = true;
            if output.status.success() {
                if output.stdout.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(rtf_bytes_to_string(&output.stdout)));
            }
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            if !super::primary_selection::selection_failure_is_empty(&stderr) {
                environment_error = Some(format!("{program} failed: {}", stderr.trim()));
            }
        }
        if let Some(error) = environment_error {
            Err(error)
        } else if saw_tool {
            Ok(None)
        } else {
            Err("neither wl-paste nor xclip is available for RTF clipboard reads".to_string())
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Err("native RTF clipboard is unavailable on this platform".to_string())
    }
}

#[cfg(any(target_os = "windows", test))]
fn stage_rtf_clipboard_files(
    rtf: &str,
    plain_fallback: Option<&str>,
) -> Result<
    (
        crate::atomic_file::TempFileGuard,
        Option<crate::atomic_file::TempFileGuard>,
    ),
    String,
> {
    use crate::atomic_file::{TempFileGuard, create_private_temp_file};
    use std::io::Write as _;

    let parent = std::env::temp_dir();
    let (rtf_path, mut rtf_file) = create_private_temp_file(&parent, "ameui-rtf-", ".rtf")
        .map_err(|error| format!("could not stage the RTF clipboard payload: {error}"))?;
    let rtf_guard = TempFileGuard::new(rtf_path);
    rtf_file
        .write_all(rtf.as_bytes())
        .map_err(|error| format!("could not stage the RTF clipboard payload: {error}"))?;
    rtf_file
        .sync_all()
        .map_err(|error| format!("could not stage the RTF clipboard payload: {error}"))?;
    drop(rtf_file);
    let plain_guard = match plain_fallback {
        Some(text) => {
            let (plain_path, mut plain_file) =
                create_private_temp_file(&parent, "ameui-rtf-", ".txt").map_err(|error| {
                    format!("could not stage the RTF plain-text fallback: {error}")
                })?;
            let guard = TempFileGuard::new(plain_path);
            plain_file
                .write_all(text.as_bytes())
                .map_err(|error| format!("could not stage the RTF plain-text fallback: {error}"))?;
            plain_file
                .sync_all()
                .map_err(|error| format!("could not stage the RTF plain-text fallback: {error}"))?;
            drop(plain_file);
            Some(guard)
        }
        None => None,
    };
    Ok((rtf_guard, plain_guard))
}

/// Writes RTF (and an optional plain-text fallback) to the native desktop clipboard.
pub fn write_native_rtf(rtf: &str, plain_fallback: Option<&str>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeRTF, NSPasteboardTypeString};
        use objc2_foundation::{MainThreadMarker, NSData, NSString};
        let Some(_mtm) = MainThreadMarker::new() else {
            return Err("native RTF clipboard writes must run on the main thread".to_string());
        };
        // SAFETY: `MainThreadMarker` proves main-thread affinity for NSPasteboard's shared singleton.
        let pasteboard = unsafe { NSPasteboard::generalPasteboard() };
        // SAFETY: `pasteboard` is a live singleton owned by the main thread.
        unsafe { pasteboard.clearContents() };
        let data = NSData::from_vec(rtf.as_bytes().to_vec());
        // SAFETY: `pasteboard` and `data` are live objects and the type is a valid pasteboard type constant.
        if !unsafe { pasteboard.setData_forType(Some(&data), NSPasteboardTypeRTF) } {
            return Err("macOS pasteboard rejected the RTF payload".to_string());
        }
        if let Some(text) = plain_fallback {
            let string = NSString::from_str(text);
            // SAFETY: `pasteboard` and `string` are live objects and the type is a valid pasteboard type constant.
            unsafe { pasteboard.setString_forType(&string, NSPasteboardTypeString) };
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let (rtf_guard, plain_guard) = stage_rtf_clipboard_files(rtf, plain_fallback)?;
        let rtf_path = powershell_single_quoted(rtf_guard.path());
        let text_setup = match &plain_guard {
            Some(guard) => {
                let plain_path = powershell_single_quoted(guard.path());
                format!(
                    "$d.SetText([System.IO.File]::ReadAllText('{plain_path}', [System.Text.Encoding]::UTF8)); "
                )
            }
            None => String::new(),
        };
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $bytes = [System.IO.File]::ReadAllBytes('{rtf_path}'); $ms = New-Object System.IO.MemoryStream; $ms.Write($bytes, 0, $bytes.Length); $d = New-Object System.Windows.Forms.DataObject; $d.SetData('Rich Text Format', $ms); {text_setup}[System.Windows.Forms.Clipboard]::SetDataObject($d, $true)"
        );
        let output = super::cli_runner::powershell_command(&script)
            .run()
            .map_err(|error| format!("powershell could not be launched: {error}"))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "Windows RTF clipboard write failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    }
    #[cfg(target_os = "linux")]
    {
        let mut candidates: Vec<(&str, Vec<&str>)> = Vec::new();
        let wayland_session = linux_prefers_wayland();
        let x11_session = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        if wayland_session {
            candidates.push(("wl-copy", vec!["--type", "text/rtf"]));
        }
        if !wayland_session || x11_session {
            candidates.push((
                "xclip",
                vec!["-selection", "clipboard", "-i", "-t", "text/rtf"],
            ));
        }
        let mut saw_tool = false;
        let mut last_error = None;
        for (program, args) in candidates {
            let output = match super::cli_runner::CliCommand::new(program)
                .args(&args)
                .stdin(rtf.as_bytes())
                .timeout(std::time::Duration::from_secs(10))
                .run()
            {
                Ok(output) => output,
                Err(super::cli_runner::CliError::Missing { .. }) => continue,
                Err(error) => {
                    saw_tool = true;
                    last_error = Some(error.to_string());
                    continue;
                }
            };
            saw_tool = true;
            if output.status.success() {
                return Ok(());
            }
            last_error = Some(format!("{program} rejected the RTF clipboard payload"));
        }
        let _ = plain_fallback;
        if saw_tool {
            Err(last_error
                .unwrap_or_else(|| "RTF clipboard helpers rejected the payload".to_string()))
        } else {
            Err("neither wl-copy nor xclip is available for RTF clipboard writes".to_string())
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (rtf, plain_fallback);
        Err("native RTF clipboard is unavailable on this platform".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_rtf_clipboard_files_privately_and_cleans_up() {
        let (rtf_guard, plain_guard) =
            stage_rtf_clipboard_files("{\\rtf1 hi}", Some("plain fallback")).unwrap();
        let rtf_path = rtf_guard.path().to_path_buf();
        let plain_path = plain_guard.as_ref().unwrap().path().to_path_buf();
        assert_ne!(rtf_path, plain_path);
        assert_eq!(std::fs::read_to_string(&rtf_path).unwrap(), "{\\rtf1 hi}");
        assert_eq!(
            std::fs::read_to_string(&plain_path).unwrap(),
            "plain fallback"
        );
        let file_name = rtf_path.file_name().unwrap().to_string_lossy();
        assert!(file_name.starts_with("ameui-rtf-"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&rtf_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        drop(plain_guard);
        drop(rtf_guard);
        assert!(!rtf_path.exists());
        assert!(!plain_path.exists());
    }

    #[test]
    fn validates_payload_size_and_blank_input() {
        assert!(validate_rich_clipboard_payload(RichClipboardKind::Html, "<b>ok</b>").is_ok());
        assert!(validate_rich_clipboard_payload(RichClipboardKind::Rtf, "{\\rtf1 hi}").is_ok());
        assert!(validate_rich_clipboard_payload(RichClipboardKind::Html, "   ").is_err());
        assert!(
            validate_rich_clipboard_payload_with_limit(RichClipboardKind::Html, "<b>1234</b>", 8)
                .unwrap_err()
                .contains("limit")
        );
        assert!(
            validate_rich_clipboard_payload_with_limit(RichClipboardKind::Rtf, "{\\rtf1}", 8)
                .is_ok()
        );
        let huge = "a".repeat(MAX_RICH_CLIPBOARD_BYTES + 1);
        assert!(validate_rich_clipboard_payload(RichClipboardKind::Html, &huge).is_err());
    }

    #[test]
    fn bounds_native_payload_length_before_copying() {
        assert!(
            validate_rich_payload_len(
                RichClipboardKind::Rtf,
                MAX_RICH_CLIPBOARD_BYTES,
                MAX_RICH_CLIPBOARD_BYTES
            )
            .is_ok()
        );
        let error = validate_rich_payload_len(
            RichClipboardKind::Rtf,
            MAX_RICH_CLIPBOARD_BYTES + 1,
            MAX_RICH_CLIPBOARD_BYTES,
        )
        .unwrap_err();
        assert!(error.contains("exceeding"));
    }

    #[test]
    fn extracts_html_plain_text_fallback() {
        assert_eq!(
            html_to_plain_text("<p>Hello <b>world</b> &amp; friends</p>"),
            "Hello world & friends"
        );
        assert_eq!(
            html_to_plain_text("<style>p{color:red}</style><p>One</p><p>Two<br>Three</p>"),
            "One\nTwo\nThree"
        );
        assert_eq!(
            html_to_plain_text("<script>alert(1)</script>Plain&#32;text&nbsp;here"),
            "Plain text here"
        );
        assert_eq!(html_to_plain_text("<div>a</div><div>b</div>"), "a\nb");
        assert_eq!(
            html_to_plain_text("<script>var x = '</style>'; leak();</script>safe"),
            "safe"
        );
    }

    #[test]
    fn extracts_rtf_plain_text_fallback() {
        assert_eq!(
            rtf_to_plain_text("{\\rtf1\\ansi Hello \\b world\\b0\\par Second line}"),
            "Hello world\nSecond line"
        );
        assert_eq!(
            rtf_to_plain_text("{\\rtf1 caf\\'e9 \\u8212? dash}"),
            "café — dash"
        );
        assert_eq!(rtf_to_plain_text("{\\rtf1 a\\tab b}"), "a b");
        assert_eq!(
            rtf_to_plain_text("{\\rtf1 raw café 日本語}"),
            "raw café 日本語"
        );
        assert_eq!(
            rtf_to_plain_text(&rtf_bytes_to_string(&[b'{', b'c', b'a', b'f', 0xE9, b'}'])),
            "café"
        );
        assert_eq!(
            rtf_to_plain_text("{\\rtf1 \\'93quoted\\'94 \\'96 \\'80}"),
            "“quoted” – €"
        );
    }

    #[test]
    fn plain_text_fallback_keeps_lone_less_than_and_bounds_entity_scans() {
        assert_eq!(html_to_plain_text("2 < 3 & 4"), "2 < 3 & 4");
        assert_eq!(html_to_plain_text("<p>a &amp; b</p>"), "a & b");
        let many_ampersands = "&".repeat(4096);
        assert_eq!(html_to_plain_text(&many_ampersands), many_ampersands);
    }

    #[test]
    fn rtf_unicode_fallback_skips_a_whole_multibyte_character() {
        assert_eq!(rtf_to_plain_text(r"{\rtf1 \u65あrest}"), "Arest");
    }

    #[test]
    fn decodes_utf8_and_cp1252_rtf_bytes() {
        assert_eq!(
            rtf_bytes_to_string("{\\rtf1 caf\\'e9}".as_bytes()),
            "{\\rtf1 caf\\'e9}"
        );
        assert_eq!(
            rtf_bytes_to_string(&[b'{', b'c', b'a', b'f', 0xE9, b'}']),
            "{café}"
        );
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn write_native_rtf_rejects_off_main_thread() {
        let result = std::thread::spawn(|| write_native_rtf("{\\rtf1 hi}", None))
            .join()
            .expect("write thread should not panic");
        let error = result.expect_err("off-main-thread RTF write should fail");
        assert!(error.contains("main thread"));
    }

    #[test]
    fn native_rtf_round_trip_smoke_runs_when_enabled() {
        if std::env::var_os("AMEUI_PLATFORM_SMOKE").is_none() {
            return;
        }
        let rtf = "{\\rtf1\\ansi \\b AmeUI\\b0\\par smoke}";
        if write_native_rtf(rtf, Some("AmeUI\nsmoke")).is_ok() {
            let read = read_native_rtf().expect("rtf read after write");
            assert_eq!(read.as_deref(), Some(rtf));
        }
    }
}
