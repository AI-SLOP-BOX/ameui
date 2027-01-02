#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(source) = std::str::from_utf8(bytes) {
        let _ = ame_ui::unstable::markdown_lite::parse_markdown(source);
        let _ = ame_ui::unstable::markdown_lite::parse_inline(source);
    }
});
