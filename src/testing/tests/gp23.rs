#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn pixel_helpers_report_mismatches() {
    use crate::app::Viewport;
    use crate::view::View;

    struct HalvesApp;
    impl crate::app::App for HalvesApp {
        fn view(&mut self) -> View {
            crate::view::Svg(
                "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='48'><rect width='32' height='48' fill='#FF0000'/><rect x='32' width='32' height='48' fill='#0000FF'/></svg>"
                    .to_owned(),
                64,
                48,
            )
        }
    }

    let mut harness = UiTestHarness::new(
        HalvesApp,
        Viewport {
            width: 64,
            height: 48,
        },
    )
    .expect("harness must build");
    harness
        .set_full_bleed(true)
        .expect("full bleed must enable");
    harness
        .uniform_rect(0.0, 0.0, 64.0, 48.0)
        .expect_err("mixed rect must not be uniform");
    harness
        .distinct_pixel((1.0, 24.0), (33.0, 24.0))
        .expect("red vs blue halves must differ");
    assert_eq!(
        harness.pixel_at(1.0, 24.0).expect("pixel must read"),
        [255, 0, 0, 255]
    );
    assert_eq!(
        harness.pixel_at(33.0, 24.0).expect("pixel must read"),
        [0, 0, 255, 255]
    );
}
