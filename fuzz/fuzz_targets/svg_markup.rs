#![no_main]

use ame_ui::{svg::SvgRasterizer, view::ImageFit};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    if let Ok(source) = std::str::from_utf8(bytes) {
        let mut rasterizer = SvgRasterizer::default();
        let _ = rasterizer.rasterize(source, 32, 32, ImageFit::Contain);
    }
});
