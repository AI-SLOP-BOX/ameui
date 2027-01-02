#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(source) = std::str::from_utf8(bytes) {
        // Poppler `pdfinfo` output is parsed as untrusted process output.
        let _ = ame_ui::platform::parse_pdfinfo_page_count(source);
        let _ = ame_ui::platform::parse_pdfinfo_page_size(source);
    }
});
