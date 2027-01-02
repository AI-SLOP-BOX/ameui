#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    // Untrusted `.amec` package: header, view tree, and embedded path validation.
    let _ = ame_ui::lang::decode_packed_amec(bytes);
});
