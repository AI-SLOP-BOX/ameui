#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(url) = std::str::from_utf8(bytes) {
        let _ = ame_ui::deep_link::parse_deep_link(url);
        let _ = ame_ui::deep_link::validate_deep_link(url);
    }
});
