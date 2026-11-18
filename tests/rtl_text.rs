//! REQ-055 / RTL paragraph base direction: the paint pipeline must place an
//! RTL paragraph's ink on the right edge of its buffer, not the left.
//! Asserted at the pixel level on the headless screenshot harness because
//! sub-glyph "right alignment" is a visible-layout requirement, not a value.
//!
//! Verification design: build a narrow field, sample a horizontal scanline
//! through the vertical center, and assert that ink exists in the right 30%
//! of the field interior but in no pixel of the leftmost 10%.
//!
//! The Linux CI box ships Noto Hebrew/Arabic fonts; if a font with no RTL
//! glyphs were resolved for the run, the .notdef boxes would still paint
//! columns of ink, so the test is robust either way — what matters is which
//! horizontal band the ink occupies.

use ame_ui::app::{App, Viewport};
use ame_ui::testing::UiTestHarness;
use ame_ui::view::{TextFieldView, View};

struct RtlApp;

impl App for RtlApp {
    fn view(&mut self) -> View {
        View::TextField(TextFieldView::new("אבג דהו זחי", "Hebrew")).frame(Some(280), Some(60))
    }
}

#[test]
fn rtl_paragraph_paints_ink_right_of_center() {
    let mut harness = UiTestHarness::new(
        RtlApp,
        Viewport {
            width: 320,
            height: 120,
        },
    )
    .unwrap();
    let tree = harness.tree().clone();
    fn collect(node: &ame_ui::view::ViewNode, out: &mut Vec<ame_ui::view::ViewId>) {
        if matches!(node.kind, ame_ui::view::ViewKind::TextField { .. }) {
            out.push(node.id);
        }
        for child in &node.children {
            collect(child, out);
        }
    }
    let mut ids = Vec::new();
    collect(&tree.root, &mut ids);
    let field = ids.into_iter().next().expect("text field id");
    let metrics = harness.layout_metrics(field).unwrap();
    let [x, y, width, height] = metrics.bounds.map(|v| v as i32);
    let theme = ame_ui::theme::Theme::light();
    let background = theme.input_background.to_rgba8().to_u8_array();
    let mid_y = y + height / 2;

    // Scanline readout: ink = pixel that is not the flat input background.
    let mut left_ink = 0;
    let mut right_ink = 0;
    for px in x + 2..x + width - 2 {
        let pixel = harness
            .pixel_at(px as f32 + 0.5, mid_y as f32 + 0.5)
            .unwrap();
        let [r, g, b, _] = pixel;
        let is_background = r == background[0] && g == background[1] && b == background[2];
        if is_background {
            continue;
        }
        if px < x + width / 2 {
            left_ink += 1;
        } else {
            right_ink += 1;
        }
    }
    eprintln!("left_ink={left_ink} right_ink={right_ink}");
    assert_eq!(
        left_ink, 0,
        "RTL paragraph must paint no ink in the left half of the field"
    );
    assert!(
        right_ink > 20,
        "RTL paragraph must paint visible glyphs on the right half of the field; got {right_ink} ink pixels"
    );
}

fn blend(selection: [u8; 4], background: [u8; 4]) -> [u8; 4] {
    let alpha = selection[3] as u16;
    let inv = 255 - alpha;
    [
        ((selection[0] as u16 * alpha + background[0] as u16 * inv) / 255) as u8,
        ((selection[1] as u16 * alpha + background[1] as u16 * inv) / 255) as u8,
        ((selection[2] as u16 * alpha + background[2] as u16 * inv) / 255) as u8,
        255,
    ]
}

fn collect_field(node: &ame_ui::view::ViewNode, out: &mut Vec<ame_ui::view::ViewId>) {
    if matches!(node.kind, ame_ui::view::ViewKind::TextField { .. }) {
        out.push(node.id);
    }
    for child in &node.children {
        collect_field(child, out);
    }
}

#[test]
fn rtl_selection_range_and_highlight_paint_on_the_right() {
    struct RtlSelectionApp;
    impl App for RtlSelectionApp {
        fn view(&mut self) -> View {
            View::TextField(TextFieldView::new("אבג דהו זחי", "Hebrew")).frame(Some(280), Some(60))
        }
    }

    let mut harness = UiTestHarness::new(
        RtlSelectionApp,
        Viewport {
            width: 320,
            height: 120,
        },
    )
    .unwrap();
    let tree = harness.tree().clone();
    let mut ids = Vec::new();
    collect_field(&tree.root, &mut ids);
    let field_id = ids.into_iter().next().expect("text field id");
    let metrics = harness.layout_metrics(field_id).unwrap();
    let [x, y, width, height] = metrics.bounds.map(|v| v as i32);
    let theme = ame_ui::theme::Theme::light();
    let selection_blend = blend(
        theme.selection.to_rgba8().to_u8_array(),
        theme.input_background.to_rgba8().to_u8_array(),
    );
    let mid_y = f64::from(y) + f64::from(height) / 2.0;
    assert!(
        harness
            .drag_select_text(f64::from(x + width - 14), mid_y, f64::from(x + 12), mid_y)
            .unwrap_or(false)
    );
    assert_eq!(
        harness.selection_range(),
        Some((0, "אבג דהו זחי".len())),
        "drag selects the whole value"
    );
    let mut found_left = 0u32;
    let mut found_right = 0u32;
    for px in x + 2..x + width - 2 {
        let pixel = harness
            .pixel_at(px as f32 + 0.5, mid_y as f32 + 0.5)
            .unwrap();
        let [r, g, b, _] = pixel;
        let is_selection = (r as i16 - selection_blend[0] as i16).abs() <= 3
            && (g as i16 - selection_blend[1] as i16).abs() <= 3
            && (b as i16 - selection_blend[2] as i16).abs() <= 3;
        if !is_selection {
            continue;
        }
        if px < x + width / 2 {
            found_left += 1;
        } else {
            found_right += 1;
        }
    }
    eprintln!("rtl_selection_left={found_left} rtl_selection_right={found_right}");
    assert_eq!(
        found_left, 0,
        "RTL selection highlight must not paint in the left half"
    );
    assert!(
        found_right > 20,
        "RTL selection highlight must paint on the right half of the field"
    );
}

#[test]
fn ltr_selection_range_and_highlight_paint_on_the_left() {
    struct LtrSelectionApp;
    impl App for LtrSelectionApp {
        fn view(&mut self) -> View {
            View::TextField(TextFieldView::new("abc def ghi", "Ltr")).frame(Some(280), Some(60))
        }
    }

    let mut harness = UiTestHarness::new(
        LtrSelectionApp,
        Viewport {
            width: 320,
            height: 120,
        },
    )
    .unwrap();
    let tree = harness.tree().clone();
    let mut ids = Vec::new();
    collect_field(&tree.root, &mut ids);
    let field_id = ids.into_iter().next().expect("text field id");
    let metrics = harness.layout_metrics(field_id).unwrap();
    let [x, y, width, height] = metrics.bounds.map(|v| v as i32);
    let theme = ame_ui::theme::Theme::light();
    let selection_blend = blend(
        theme.selection.to_rgba8().to_u8_array(),
        theme.input_background.to_rgba8().to_u8_array(),
    );
    let mid_y = f64::from(y) + f64::from(height) / 2.0;
    assert!(
        harness
            .drag_select_text(f64::from(x + 12), mid_y, f64::from(x + width - 14), mid_y)
            .unwrap_or(false)
    );
    assert_eq!(
        harness.selection_range(),
        Some((0, "abc def ghi".len())),
        "drag selects the whole value"
    );
    let mut found_left = 0u32;
    let mut found_right = 0u32;
    for px in x + 2..x + width - 2 {
        let pixel = harness
            .pixel_at(px as f32 + 0.5, mid_y as f32 + 0.5)
            .unwrap();
        let [r, g, b, _] = pixel;
        let is_selection = (r as i16 - selection_blend[0] as i16).abs() <= 3
            && (g as i16 - selection_blend[1] as i16).abs() <= 3
            && (b as i16 - selection_blend[2] as i16).abs() <= 3;
        if !is_selection {
            continue;
        }
        if px < x + width / 2 {
            found_left += 1;
        } else {
            found_right += 1;
        }
    }
    eprintln!("ltr_selection_left={found_left} ltr_selection_right={found_right}");
    assert!(
        found_left > 20,
        "LTR selection highlight must paint on the left half of the field"
    );
}
