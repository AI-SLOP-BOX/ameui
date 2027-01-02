#![no_main]

use ame_ui::platform::{
    RichClipboardKind, html_to_plain_text, rtf_to_plain_text, validate_rich_clipboard_payload,
};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(source) = std::str::from_utf8(bytes) {
        let _ = html_to_plain_text(source);
        let _ = rtf_to_plain_text(source);
        let _ = validate_rich_clipboard_payload(RichClipboardKind::Html, source);
        let _ = validate_rich_clipboard_payload(RichClipboardKind::Rtf, source);
    }
});
