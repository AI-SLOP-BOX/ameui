#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(source) = std::str::from_utf8(bytes) {
        let _ = ame_ui::platform::classify_shared_text(source);
        let _ = ame_ui::platform::validate_shared_file_path(source, None);
        let _ = ame_ui::platform::validate_shared_file_path(source, Some("/tmp/ameui-share"));
    }
});
