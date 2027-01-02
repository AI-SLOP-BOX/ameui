#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(source) = std::str::from_utf8(bytes) {
        if let Ok(spans) = ame_ui::unstable::rich_text_html::spans_from_html(source) {
            let html = ame_ui::unstable::rich_text_html::spans_to_html(&spans);
            let _ = ame_ui::unstable::rich_text_html::spans_from_html(&html);
        }
    }
});
