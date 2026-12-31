use super::*;

struct BorderlessAutofocusApp;
impl crate::app::App for BorderlessAutofocusApp {
    fn view(&mut self) -> View {
        View::surface(
            vec![crate::view::HStack(vec![
                View::TextField(
                    crate::view::TextFieldView::new("", "検索または URL を入力")
                        .autofocus(true)
                        .borderless(true),
                ),
            ])],
            None,
            None,
        )
    }
}

#[test]
fn repro_2586_pixels() {
    let mut harness = UiTestHarness::new(
        BorderlessAutofocusApp,
        crate::app::Viewport {
            width: 360,
            height: 120,
        },
    )
    .unwrap();
    let id = harness
        .find_text_field("検索または URL を入力")
        .expect("field");
    // first snapshot applies autofocus post-paint; second sees it painted.
    let _ = harness.pixel_at(1.0, 1.0).unwrap();
    harness.draw_current().unwrap();
    assert_eq!(harness.focused_widget_id(), Some(id));
    let [x, y, w, h] = harness.text_field_bounds(id).expect("bounds");
    let interior = harness
        .pixel_at((x + w - 12.0) as f32, (y + h * 0.5) as f32)
        .unwrap();
    let caret = harness
        .pixel_at((x + 12.0 + 0.5) as f32, (y + h * 0.5) as f32)
        .unwrap();
    let corner = harness.pixel_at(1.0, 1.0).unwrap();
    eprintln!(
        "bounds=({x},{y},{w},{h}) corner={corner:?} interior={interior:?} caret={caret:?} caret_x={:?}",
        harness.painted_caret_x(id)
    );
}
