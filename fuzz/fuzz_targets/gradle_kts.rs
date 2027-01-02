#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(source) = std::str::from_utf8(bytes) {
        let _ = amec::direct_apk_config::parse_gradle_kts(source);
        let _ = amec::direct_apk_config::parse_manifest_activity(source);
    }
});
