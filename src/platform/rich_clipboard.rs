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
    if payload.len() > limit {
        return Err(format!(
            "{} clipboard payload is {} bytes, exceeding the {} byte limit",
            kind.as_str(),
            payload.len(),
            limit
        ));
    }
    Ok(())
}

fn clamp_rich_payload(input: &str) -> &str {
    if input.len() <= MAX_RICH_CLIPBOARD_BYTES {
        return input;
    }
    let mut end = MAX_RICH_CLIPBOARD_BYTES;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    &input[..end]
}

/// Extracts a plain-text fallback from HTML for the clipboard's text flavor.
#[must_use]
pub fn html_to_plain_text(html: &str) -> String {
    let html = clamp_rich_payload(html);
    let without_scripts = strip_script_and_style(html);
    let with_blocks = strip_tags_preserving_blocks(&without_scripts);
    normalize_whitespace(&decode_html_entities(&with_blocks))
}

/// Extracts a plain-text fallback from RTF for the clipboard's text flavor.
#[must_use]
pub fn rtf_to_plain_text(rtf: &str) -> String {
    let rtf = clamp_rich_payload(rtf);
    let bytes = rtf.as_bytes();
    let mut out = String::new();
    let mut groups = vec![RtfGroupState { skip: false, uc: 1 }];
    let mut i = 0;
    while i < bytes.len() {
        let skip = groups.last().is_some_and(|group| group.skip);
        match bytes[i] {
            b'{' => {
                let inherited =
                    groups
                        .last()
                        .map_or(RtfGroupState { skip: false, uc: 1 }, |group| {
                            RtfGroupState {
                                skip: group.skip,
                                uc: group.uc,
                            }
                        });
                groups.push(inherited);
                i += 1;
            }
            b'}' => {
                if groups.len() > 1 {
                    groups.pop();
                }
                i += 1;
            }
            b'\\' => {
                i += 1;
                if i >= bytes.len() {
                    break;
                }
                let symbol = bytes[i];
                if symbol.is_ascii_alphabetic() {
                    let start = i;
                    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word = &rtf[start..i];
                    let (param, next) = parse_rtf_number(bytes, i);
                    i = next;
                    if i < bytes.len() && bytes[i] == b' ' {
                        i += 1;
                    }
                    match word {
                        "u" => {
                            let uc = groups.last().map_or(1, |group| group.uc);
                            if let Some(code) = param
                                && let Some(ch) = decode_rtf_unicode(code)
                                && !skip
                            {
                                out.push(ch);
                            }
                            i = skip_rtf_fallback_chars(rtf, i, uc);
                        }
                        "uc" => {
                            if let Some(group) = groups.last_mut() {
                                group.uc = param.unwrap_or(1).clamp(0, 32) as usize;
                            }
                        }
                        "bin" => {
                            let count = param.unwrap_or(0).max(0) as usize;
                            i = i.saturating_add(count).min(bytes.len());
                        }
                        _ if RTF_SKIP_DESTINATIONS.contains(&word) => {
                            if let Some(group) = groups.last_mut() {
                                group.skip = true;
                            }
                        }
                        "par" | "line" => {
                            if !skip {
                                out.push('\n');
                            }
                        }
                        "tab" => {
                            if !skip {
                                out.push('\t');
                            }
                        }
                        _ => {}
                    }
                } else {
                    match symbol {
                        b'\\' | b'{' | b'}' => {
                            if !skip {
                                out.push(symbol as char);
                            }
                            i += 1;
                        }
                        b'~' => {
                            if !skip {
                                out.push(' ');
                            }
                            i += 1;
                        }
                        b'_' => {
                            if !skip {
                                out.push('-');
                            }
                            i += 1;
                        }
                        b'\n' | b'\r' => {
                            if !skip {
                                out.push('\n');
                            }
                            i += 1;
                        }
                        b'*' => {
                            if let Some(group) = groups.last_mut() {
                                group.skip = true;
                            }
                            i += 1;
                        }
                        b'\'' => {
                            if i + 2 < bytes.len()
                                && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                                && let Ok(byte) = u8::from_str_radix(hex, 16)
                            {
                                if !skip {
                                    out.push(cp1252_char(byte));
                                }
                                i += 3;
                            } else {
                                i += 1;
                            }
                        }
                        _ => i += 1,
                    }
                }
            }
            b'\r' | b'\n' => i += 1,
            _ => {
                let Some(ch) = rtf[i..].chars().next() else {
                    break;
                };
                if !skip {
                    out.push(ch);
                }
                i += ch.len_utf8();
            }
        }
    }
    normalize_whitespace(&out)
}

const RTF_SKIP_DESTINATIONS: &[&str] = &[
    "bkmkend",
    "bkmkstart",
    "colortbl",
    "colorschememapping",
    "datastore",
    "filetbl",
    "fldinst",
    "fonttbl",
    "footer",
    "footerf",
    "footerl",
    "footerr",
    "generator",
    "header",
    "headerf",
    "headerl",
    "headerr",
    "info",
    "latentstyles",
    "listoverridetable",
    "listtable",
    "nonshppict",
    "object",
    "pict",
    "revtbl",
    "rsidtbl",
    "shp",
    "shpinst",
    "stylesheet",
    "themedata",
    "xmlnstbl",
];

struct RtfGroupState {
    skip: bool,
    uc: usize,
}

fn parse_rtf_number(bytes: &[u8], start: usize) -> (Option<i32>, usize) {
    let mut i = start;
    let negative = if i < bytes.len() && bytes[i] == b'-' {
        i += 1;
        true
    } else {
        false
    };
    let digits_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if digits_start == i {
        return (None, start);
    }
    let value = std::str::from_utf8(&bytes[digits_start..i])
        .ok()
        .and_then(|digits| digits.parse::<i64>().ok())
        .unwrap_or(0);
    let value = if negative { -value } else { value };
    let value = value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    (Some(value), i)
}

fn decode_rtf_unicode(code: i32) -> Option<char> {
    let code = if code < 0 { code + 65536 } else { code };
    u32::try_from(code).ok().and_then(char::from_u32)
}

fn skip_rtf_fallback_chars(rtf: &str, mut i: usize, count: usize) -> usize {
    let bytes = rtf.as_bytes();
    for _ in 0..count {
        if i >= bytes.len() {
            break;
        }
        match bytes[i] {
            b'{' | b'}' => break,
            b'\\' => {
                if i + 1 >= bytes.len() {
                    i += 1;
                } else if bytes[i + 1] == b'\'' && i + 3 < bytes.len() {
                    i += 4;
                } else if bytes[i + 1].is_ascii_alphabetic() {
                    break;
                } else {
                    i += 2;
                }
            }
            _ => {
                let len = rtf[i..].chars().next().map_or(1, char::len_utf8);
                i += len;
            }
        }
    }
    i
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
        let script = find_html_open_tag(&lower, pos, "script");
        let style = find_html_open_tag(&lower, pos, "style");
        let next = match (script, style) {
            (Some(script), Some(style)) if style < script => Some((style, "style")),
            (Some(script), _) => Some((script, "script")),
            (None, Some(style)) => Some((style, "style")),
            (None, None) => None,
        };
        let Some((idx, tag)) = next else {
            out.push_str(&html[pos..]);
            break;
        };
        out.push_str(&html[pos..idx]);
        match find_html_close_tag(&lower, idx + 1 + tag.len(), tag) {
            Some(close_idx) => match html[close_idx..].find('>') {
                Some(gt) => pos = close_idx + gt + 1,
                None => pos = html.len(),
            },
            None => pos = html.len(),
        }
    }
    out
}

fn find_html_open_tag(lower: &str, from: usize, name: &str) -> Option<usize> {
    let needle = format!("<{name}");
    let mut search = from;
    while let Some(rel) = lower[search..].find(&needle) {
        let idx = search + rel;
        let after = idx + needle.len();
        if is_html_tag_boundary(lower.as_bytes().get(after).copied(), true) {
            return Some(idx);
        }
        search = after;
    }
    None
}

fn find_html_close_tag(lower: &str, from: usize, name: &str) -> Option<usize> {
    let needle = format!("</{name}");
    let mut search = from;
    while let Some(rel) = lower[search..].find(&needle) {
        let idx = search + rel;
        let after = idx + needle.len();
        if is_html_tag_boundary(lower.as_bytes().get(after).copied(), false) {
            return Some(idx);
        }
        search = after;
    }
    None
}

fn is_html_tag_boundary(byte: Option<u8>, allow_slash: bool) -> bool {
    match byte {
        None => true,
        Some(byte) => byte.is_ascii_whitespace() || byte == b'>' || (allow_slash && byte == b'/'),
    }
}

fn strip_tags_preserving_blocks(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(end_rel) = rest[start..].find('>') else {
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
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        let after = &rest[idx..];
        if let Some(semi) = after.find(';') {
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
    path.to_string_lossy().replace('\'', "''")
}

/// Reads RTF from the native desktop clipboard (`Ok(None)` when no RTF is present).
pub fn read_native_rtf() -> Result<Option<String>, String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeRTF};
        let pasteboard = unsafe { NSPasteboard::generalPasteboard() };
        let Some(data) = (unsafe { pasteboard.dataForType(NSPasteboardTypeRTF) }) else {
            return Ok(None);
        };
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
        use std::os::windows::process::CommandExt;
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Sta", "-Command", script])
            .creation_flags(0x0800_0000)
            .output()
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
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|error| format!("RTF base64 decode failed: {error}"))?;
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
        for (program, args) in candidates {
            let output = match std::process::Command::new(program).args(&args).output() {
                Ok(output) => output,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("{program} could not be launched: {error}")),
            };
            saw_tool = true;
            if output.status.success() {
                if output.stdout.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(rtf_bytes_to_string(&output.stdout)));
            }
        }
        if saw_tool {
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

/// Writes RTF (and an optional plain-text fallback) to the native desktop clipboard.
pub fn write_native_rtf(rtf: &str, plain_fallback: Option<&str>) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeRTF, NSPasteboardTypeString};
        use objc2_foundation::{NSData, NSString};
        let pasteboard = unsafe { NSPasteboard::generalPasteboard() };
        unsafe { pasteboard.clearContents() };
        let data = NSData::from_vec(rtf.as_bytes().to_vec());
        if !unsafe { pasteboard.setData_forType(Some(&data), NSPasteboardTypeRTF) } {
            return Err("macOS pasteboard rejected the RTF payload".to_string());
        }
        if let Some(text) = plain_fallback {
            let string = NSString::from_str(text);
            unsafe { pasteboard.setString_forType(&string, NSPasteboardTypeString) };
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let base = std::env::temp_dir().join(format!("ameui-rtf-{}-{stamp}", std::process::id()));
        let rtf_path = base.with_extension("rtf");
        let plain_path = base.with_extension("txt");
        let write_result = (|| -> Result<(), String> {
            std::fs::write(&rtf_path, rtf.as_bytes())
                .map_err(|error| format!("could not stage the RTF clipboard payload: {error}"))?;
            let rtf_path = powershell_single_quoted(&rtf_path);
            let text_setup = match plain_fallback {
                Some(text) => {
                    std::fs::write(&plain_path, text.as_bytes()).map_err(|error| {
                        format!("could not stage the RTF plain-text fallback: {error}")
                    })?;
                    let plain_path = powershell_single_quoted(&plain_path);
                    format!(
                        "$d.SetText([System.IO.File]::ReadAllText('{plain_path}', [System.Text.Encoding]::UTF8)); "
                    )
                }
                None => String::new(),
            };
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; $bytes = [System.IO.File]::ReadAllBytes('{rtf_path}'); $ms = New-Object System.IO.MemoryStream; $ms.Write($bytes, 0, $bytes.Length); $d = New-Object System.Windows.Forms.DataObject; $d.SetData('Rich Text Format', $ms); {text_setup}[System.Windows.Forms.Clipboard]::SetDataObject($d, $true)"
            );
            use std::os::windows::process::CommandExt;
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Sta", "-Command", &script])
                .creation_flags(0x0800_0000)
                .output()
                .map_err(|error| format!("powershell could not be launched: {error}"))?;
            if output.status.success() {
                Ok(())
            } else {
                Err(format!(
                    "Windows RTF clipboard write failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                ))
            }
        })();
        let _ = std::fs::remove_file(&rtf_path);
        let _ = std::fs::remove_file(&plain_path);
        write_result
    }
    #[cfg(target_os = "linux")]
    {
        use std::io::Write as _;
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
            let mut child = match std::process::Command::new(program)
                .args(&args)
                .stdin(std::process::Stdio::piped())
                .spawn()
            {
                Ok(child) => child,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    saw_tool = true;
                    last_error = Some(format!("{program} could not be launched: {error}"));
                    continue;
                }
            };
            saw_tool = true;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(rtf.as_bytes());
            }
            match child.wait() {
                Ok(status) if status.success() => return Ok(()),
                Ok(_) => {
                    last_error = Some(format!("{program} rejected the RTF clipboard payload"));
                }
                Err(error) => {
                    last_error = Some(format!("{program} failed: {error}"));
                }
            }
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
            rtf_to_plain_text("{\\rtf1 \\'93quoted\\'94 \\'96 \\'80}"),
            "“quoted” – €"
        );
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
    fn decodes_utf8_text_in_rtf_payloads() {
        assert_eq!(rtf_to_plain_text("{\\rtf1 café — 日本語}"), "café — 日本語");
    }

    #[test]
    fn skips_rtf_metadata_groups() {
        let rtf = concat!(
            "{\\rtf1",
            "{\\fonttbl{\\f0 Arial;}}",
            "{\\colortbl;\\red255\\green0\\blue0;}",
            "{\\stylesheet{\\s0 Normal;}}",
            "{\\info{\\title Secret}}",
            "{\\*\\generator AmeUI;}",
            "{\\pict\\pngblip 89504e47}",
            "Hello}"
        );
        assert_eq!(rtf_to_plain_text(rtf), "Hello");
    }

    #[test]
    fn honors_rtf_unicode_fallback_counts() {
        assert_eq!(rtf_to_plain_text("{\\rtf1\\uc2\\u9731?? snow}"), "☃ snow");
        assert_eq!(rtf_to_plain_text("{\\rtf1\\uc0\\u9731?}"), "☃?");
        assert_eq!(
            rtf_to_plain_text("{\\rtf1\\uc0{\\u9731}A{\\uc1\\u9732?}B}"),
            "☃A☄B"
        );
        assert_eq!(rtf_to_plain_text("{\\rtf1\\u9731\\'3f snow}"), "☃ snow");
        assert_eq!(
            rtf_to_plain_text("{\\rtf1\\ul underlined\\ulnone text}"),
            "underlined text"
        );
    }

    #[test]
    fn matches_exact_script_and_style_tags() {
        assert_eq!(html_to_plain_text("<scripture>keep</scripture>"), "keep");
        assert_eq!(html_to_plain_text("<styles>keep</styles>"), "keep");
        assert_eq!(html_to_plain_text("<stylesheet>keep</stylesheet>"), "keep");
        assert_eq!(
            html_to_plain_text("<script type=\"text/javascript\">alert(1)</script>safe"),
            "safe"
        );
        assert_eq!(
            html_to_plain_text("<style media=\"all\">p{color:red}</style>styled"),
            "styled"
        );
    }

    #[test]
    fn standalone_converters_clamp_oversized_payloads() {
        let huge = "a".repeat(MAX_RICH_CLIPBOARD_BYTES + 17);
        assert_eq!(html_to_plain_text(&huge).len(), MAX_RICH_CLIPBOARD_BYTES);
        assert_eq!(rtf_to_plain_text(&huge).len(), MAX_RICH_CLIPBOARD_BYTES);
        let multibyte = format!("a{}", "é".repeat(MAX_RICH_CLIPBOARD_BYTES / 2 + 2));
        assert!(html_to_plain_text(&multibyte).len() <= MAX_RICH_CLIPBOARD_BYTES);
        assert!(rtf_to_plain_text(&multibyte).len() <= MAX_RICH_CLIPBOARD_BYTES);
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
