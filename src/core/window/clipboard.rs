use super::*;

#[cfg(all(
    feature = "clipboard",
    any(target_os = "macos", target_os = "windows", target_os = "linux")
))]
pub(crate) struct SystemClipboard(arboard::Clipboard);

#[cfg(all(
    feature = "clipboard",
    any(target_os = "macos", target_os = "windows", target_os = "linux")
))]
impl SystemClipboard {
    pub(crate) fn new() -> Result<Self, String> {
        arboard::Clipboard::new()
            .map(Self)
            .map_err(|error| error.to_string())
    }
}

#[cfg(all(
    feature = "clipboard",
    any(target_os = "macos", target_os = "windows", target_os = "linux")
))]
impl ClipboardAccess for SystemClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        match self.0.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_text(&mut self, text: String) -> Result<(), String> {
        self.0.set_text(text).map_err(|error| error.to_string())
    }

    fn get_html(&mut self) -> Result<Option<String>, String> {
        match self.0.get().html() {
            Ok(html) => Ok(Some(html)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_html(&mut self, html: String) -> Result<(), String> {
        use crate::platform::{
            RichClipboardKind, html_to_plain_text, validate_rich_clipboard_payload,
        };
        validate_rich_clipboard_payload(RichClipboardKind::Html, &html)?;
        let fallback = html_to_plain_text(&html);
        self.0
            .set()
            .html(html, Some(fallback))
            .map_err(|error| error.to_string())
    }

    fn get_rtf(&mut self) -> Result<Option<String>, String> {
        crate::platform::read_native_rtf()
    }

    fn set_rtf(&mut self, rtf: String) -> Result<(), String> {
        use crate::platform::{
            RichClipboardKind, rtf_to_plain_text, validate_rich_clipboard_payload, write_native_rtf,
        };
        validate_rich_clipboard_payload(RichClipboardKind::Rtf, &rtf)?;
        let fallback = rtf_to_plain_text(&rtf);
        write_native_rtf(&rtf, Some(&fallback))
    }
}

#[cfg(any(target_os = "ios", target_os = "android"))]
pub(crate) struct SystemClipboard(crate::clipboard::Clipboard);

#[cfg(any(target_os = "ios", target_os = "android"))]
impl SystemClipboard {
    pub(crate) fn new() -> Result<Self, String> {
        crate::clipboard::Clipboard::new().map(Self)
    }
}

#[cfg(any(target_os = "ios", target_os = "android"))]
impl ClipboardAccess for SystemClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        self.0.read_text()
    }

    fn set_text(&mut self, text: String) -> Result<(), String> {
        self.0.write_text(text)
    }

    fn get_html(&mut self) -> Result<Option<String>, String> {
        self.0.read_html()
    }

    fn set_html(&mut self, html: String) -> Result<(), String> {
        self.0.write_html(html)
    }
}

#[cfg(not(any(
    all(
        feature = "clipboard",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ),
    target_os = "ios",
    target_os = "android"
)))]
pub(crate) struct SystemClipboard;

#[cfg(not(any(
    all(
        feature = "clipboard",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ),
    target_os = "ios",
    target_os = "android"
)))]
impl SystemClipboard {
    pub(crate) fn new() -> Result<Self, String> {
        Ok(Self)
    }
}

#[cfg(not(any(
    all(
        feature = "clipboard",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ),
    target_os = "ios",
    target_os = "android"
)))]
impl ClipboardAccess for SystemClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        Err("system clipboard is not available on this platform".to_owned())
    }

    fn set_text(&mut self, _text: String) -> Result<(), String> {
        Err("system clipboard is not available on this platform".to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClipboardCommand {
    Copy,
    Cut,
    Paste,
}

pub(crate) fn clipboard_command(
    key: &str,
    modifiers: KeyModifiers,
    platform: crate::platform::DesktopPlatform,
) -> Option<ClipboardCommand> {
    let primary_only = if platform.is_primary_modifier(KeyModifiers {
        super_key: true,
        ..KeyModifiers::default()
    }) {
        KeyModifiers {
            super_key: true,
            ..KeyModifiers::default()
        }
    } else {
        KeyModifiers {
            control: true,
            ..KeyModifiers::default()
        }
    };
    if modifiers != primary_only {
        return None;
    }
    match key {
        "c" | "C" => Some(ClipboardCommand::Copy),
        "x" | "X" => Some(ClipboardCommand::Cut),
        "v" | "V" => Some(ClipboardCommand::Paste),
        _ => None,
    }
}
