use super::*;

struct BorderlessAutofocusApp;
impl crate::app::App for BorderlessAutofocusApp {
    fn view(&mut self) -> View {
        View::surface_styled(
            vec![crate::view::HStack(vec![
                View::TextField(
                    crate::view::TextFieldView::new("", "検索または URL を入力")
                        .autofocus(true)
                        .borderless(true),
                ),
            ])],
            Some("#FFFFFF".to_owned()),
            None,
            Some(24.0),
            None,
        )
    }
}

fn is_dark(pixel: [u8; 4]) -> bool {
    pixel[0] < 100 && pixel[1] < 100 && pixel[2] < 100
}

#[test]
fn borderless_autofocus_paints_caret_without_focus_fill() {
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
    // First snapshot applies autofocus post-paint; the next frame paints it.
    let _ = harness.pixel_at(1.0, 1.0).unwrap();
    harness.draw_current().unwrap();
    assert_eq!(harness.focused_widget_id(), Some(id));
    let [x, y, w, h] = harness.text_field_bounds(id).expect("bounds");
    let mid_y = (y + h * 0.5) as f32;
    let interior = harness
        .pixel_at((x + w - 12.0) as f32, mid_y)
        .unwrap();
    assert_eq!(
        interior,
        [255, 255, 255, 255],
        "focused borderless field must keep its surface transparent"
    );
    let caret_x = (x + 12.5) as f32;
    assert!(
        is_dark(harness.pixel_at(caret_x, mid_y).unwrap()),
        "focused borderless field must paint its caret"
    );

    // The blink toggle must keep a focused caret presentable even while the
    // retained scene is replayed from cache.
    harness.draw_current().unwrap();
    assert!(
        harness.renderer.last_frame_reused_scene(),
        "unchanged focused frame replays the retained scene"
    );
    assert!(
        !harness.renderer.should_skip_gpu_presentation(),
        "a focused text caret forces GPU presentation so blinking is visible"
    );
    harness.renderer.toggle_caret_visibility();
    harness.draw_current().unwrap();
    assert!(!harness.renderer.should_skip_gpu_presentation());
    assert_eq!(
        harness.pixel_at(caret_x, mid_y).unwrap(),
        [255, 255, 255, 255],
        "hidden blink phase clears the caret"
    );
    harness.renderer.toggle_caret_visibility();
    harness.draw_current().unwrap();
    assert!(!harness.renderer.should_skip_gpu_presentation());
    assert!(
        is_dark(harness.pixel_at(caret_x, mid_y).unwrap()),
        "visible blink phase restores the caret"
    );
}
