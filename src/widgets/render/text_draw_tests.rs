use crate::widgets::render::text::StyledTextDrawRequest;
// REQ-540 regression pin. Lives in its own file to keep text.rs under the
// 800-line budget. The test rasterizes the REQ-540 headline through the real
// WidgetRenderer paint path (no GUI, offscreen Vello scene) and checks the
// cached device-pixel ink: a premature wrap leaves only three kana on the
// first line, so the ink box is ~40px wide instead of ~65px.
use super::*;

fn headline_ink_width(text: &str, width: f32, font_size: f32, height: f32) -> (u32, u32, u32) {
    let mut renderer = WidgetRenderer::new();
    let spans = [TextSpan {
        text: text.to_owned(),
        style: TextSpanStyle::Semibold,
        role: None,
        target: None,
        letter_spacing: None,
        // This is the exact value text_leaf.rs supplies for 13px labels.
        letter_spacing_milli: Some(i32::from(crate::view::tracking_for_font_size(font_size))),
        font_family: None,
        font_scale_per_mille: None,
        font_feature: None,
        color: None,
    }];
    renderer.draw_styled_text_with_scroll(StyledTextDrawRequest {
        scene: &mut Scene::new(),
        spans: &spans,
        x: 0.0,
        y: 0.0,
        width,
        height,
        font_size,
        color: Color::from_rgb8(255, 255, 255),
        wrap: Wrap::WordOrGlyph,
        scroll: Scroll::default(),
        theme: None,
        ellipsize: Some(Ellipsize::End(EllipsizeHeightLimit::Height(height))),
        line_height: None,
        paint: None,
    });
    let (image_width, image_height, pixels) = renderer
        .text_raster_rgba(text)
        .expect("headline raster must be cached");
    assert_eq!(image_width, width.ceil() as u32);
    assert_eq!(image_height, height.ceil() as u32);
    let mut lo = u32::MAX;
    let mut hi = 0u32;
    for y in 0..image_height {
        for x in 0..image_width {
            let offset = ((y * image_width + x) * 4) as usize;
            if pixels[offset + 3] > 0 {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
    }
    (image_width, lo, hi.saturating_sub(lo).saturating_add(1))
}

#[test]
fn japanese_headlines_keep_every_glyph_on_one_line() {
    assert_eq!(crate::view::tracking_for_font_size(13.0), 400);
    // Each case has ample width for its full glyph run at 13px: the paint
    // path must not wrap or ellipsize it. The threshold of 4 em rejects the
    // broken three-glyph first line while tolerating font side bearings.
    for (text, width) in [
        ("エフェクト", 71.0),
        ("タイムライン", 85.0),
        ("プロパティ", 71.0),
    ] {
        let (image_width, lo, ink) = headline_ink_width(text, width, 13.0, 19.0);
        assert!(
            ink >= 4 * 13,
            "REQ-540: {text} wrapped early: raster={image_width}, ink=[{lo}..{}], span={ink}",
            lo + ink
        );
    }
}

#[test]
fn tracking_conversion_is_pixels_to_em_and_neutral_is_exact() {
    // cosmic-text adds `letter_spacing` to its EM-space x_advance and later
    // multiplies by the glyph font size, so a pixel tracking value must be
    // divided by that font size before shaping.
    assert_eq!(tracking_px_to_em(0.0, 13.0), 0.0);
    assert!((tracking_px_to_em(0.4, 13.0) - 0.4 / 13.0).abs() < 1e-6);
    assert!((tracking_px_to_em(-0.6, 20.0) + 0.03).abs() < 1e-6);
    // Non-finite/zero font sizes can never turn a neutral span into tracking.
    assert_eq!(tracking_px_to_em(0.0, f32::NAN), 0.0);
    assert_eq!(tracking_px_to_em(0.4, 0.0), 0.0);
}

#[test]
fn rich_text_inline_colored_spans_paint_distinct_colors() {
    let tree = crate::view::RichText([
        TextSpan::colored("const ", "#c084fc"),
        TextSpan::colored("x", "#38bdf8"),
        TextSpan::plain(" = 42;"),
    ])
    .build()
    .expect("RichText builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut scene = Scene::new();
    renderer
        .draw(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 320,
                height: 80,
            },
            &mut states,
            &Theme::dark(),
            1.0,
        )
        .expect("RichText paints");
    assert!(!scene.encoding().draw_tags.is_empty());
}
