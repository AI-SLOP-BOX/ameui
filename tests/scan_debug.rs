//! Temporary debug probe for REQ-383 — inspects what actually paints
//! after the modal closes (ghost or nothing). Remove before push.

use ame_ui::{
    app::Viewport,
    lang::AccessibilityAdaptation,
    view::{Text, View},
};
use std::{cell::Cell, rc::Rc};

struct ModalApp {
    open: Rc<Cell<bool>>,
}

impl ame_ui::app::App for ModalApp {
    fn theme(&self) -> ame_ui::theme::Theme {
        ame_ui::theme::Theme::dark()
    }

    fn view(&mut self) -> View {
        let open = self.open.get();
        View::ZStack(vec![
            View::surface_styled(
                vec![Text("Background")],
                Some("#182834".to_owned()),
                None,
                None,
                None,
            ),
            View::If {
                condition: open,
                then_view: Box::new(View::Center(vec![View::surface_styled(
                    vec![Text("Modal")],
                    Some("#ff8800".to_owned()),
                    None,
                    Some(8.0),
                    None,
                )])),
                else_view: None,
            },
        ])
    }

    fn accessibility_adaptation(&self) -> AccessibilityAdaptation {
        AccessibilityAdaptation {
            exit_retention: true,
            ..Default::default()
        }
    }
}

#[test]
fn inspect_closed_frame_colors() {
    let state = Rc::new(Cell::new(true));
    let mut harness = ame_ui::testing::UiTestHarness::new(
        ModalApp {
            open: Rc::clone(&state),
        },
        Viewport {
            width: 240,
            height: 120,
        },
    )
    .unwrap();

    // Open frame first (captures baseline; presence detection runs next frame).
    let open_image = harness.capture_snapshot().expect("open snapshot renders");
    let mut orange_open = (u32::MAX, u32::MAX, 0u32, 0u32, 0u32);
    for y in 0..open_image.height() {
        for x in 0..open_image.width() {
            let p = open_image.get_pixel(x, y).0;
            if p[0] > 200 && p[1] > 100 && p[2] < 60 {
                orange_open.0 = orange_open.0.min(x);
                orange_open.1 = orange_open.1.min(y);
                orange_open.2 = orange_open.2.max(x);
                orange_open.3 = orange_open.3.max(y);
                orange_open.4 += 1;
            }
        }
    }
    eprintln!(
        "open frame orange bbox (x0, y0, x1, y1, count): {:?}",
        orange_open
    );

    // Close the modal and render the ghost frame.
    state.set(false);
    harness.refresh().unwrap();
    let closed_image = harness.capture_snapshot().expect("closed snapshot renders");
    let mut orange = (u32::MAX, u32::MAX, 0u32, 0u32, 0u32);
    for y in 0..closed_image.height() {
        for x in 0..closed_image.width() {
            let p = closed_image.get_pixel(x, y).0;
            if p[0] > 200 && p[1] > 100 && p[2] < 60 {
                orange.0 = orange.0.min(x);
                orange.1 = orange.1.min(y);
                orange.2 = orange.2.max(x);
                orange.3 = orange.3.max(y);
                orange.4 += 1;
            }
        }
    }
    eprintln!(
        "orange bbox in closed frame (max, min, max, max, count): {:?}",
        orange
    );
}
