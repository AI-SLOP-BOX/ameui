#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(source) = std::str::from_utf8(bytes) {
        let _ = ameui_locale::Locale::parse(source);
        let _ = ameui_locale::parse_accept_language(source);
        let _ = ameui_locale::parse_os_locale(source);
    }
});
