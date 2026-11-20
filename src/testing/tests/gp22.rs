#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn pixel_helpers_read_back_the_committed_frame() {
    use crate::app::Viewport;
    use crate::view::View;

    struct SolidApp;
    impl crate::app::App for SolidApp {
        fn view(&mut self) -> View {
            crate::view::Svg(
                "<svg xmlns='http://www.w3.org/2000/svg' width='64' height='48'><rect width='64' height='48' fill='#FF0000'/></svg>"
                    .to_owned(),
                64,
                48,
            )
        }
    }

    let mut harness = UiTestHarness::new(
        SolidApp,
        Viewport {
            width: 64,
            height: 48,
        },
    )
    .expect("harness must build");
    harness
        .set_full_bleed(true)
        .expect("full bleed must enable");
    assert_eq!(
        harness.pixel_at(32.0, 24.0).expect("pixel must read"),
        [255, 0, 0, 255]
    );
    assert_eq!(
        harness
            .uniform_rect(0.0, 0.0, 64.0, 48.0)
            .expect("red rect must be uniform"),
        [255, 0, 0, 255]
    );
    // Same-color samples are rejected, different ones accepted.
    assert!(harness.distinct_pixel((1.0, 1.0), (32.0, 24.0)).is_err());
}
