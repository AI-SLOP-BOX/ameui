use super::*;

use ame_ui::testing::compare_snapshots;
use ame_ui::view::{SoftShadowSpec, ViewId};

/// REQ-449 completion pin. Two frames differ in exactly one way: the Surface
/// carries an inner shadow or it does not. Same theme, size, radius, colors,
/// and viewport. The pin measures the luminance of pixels *just inside* the
/// card border and requires a falloff when the shadow is present, while the
/// unshadowed frame stays flat.
struct InnerShadowApp {
    with_shadow: bool,
}

impl App for InnerShadowApp {
    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        let mut surface = View::surface_styled(
            vec![],
            Some("#ffffff".to_owned()),
            Some("#888888".to_owned()),
            Some(8.0),
            Some(true),
        );
        if self.with_shadow {
            surface = surface.inner_shadow("#000000", 12.0, [0.0, 0.0]);
        }
        surface.frame(Some(180), Some(140))
    }
}

fn find_card(node: &ViewNode) -> Option<ViewId> {
    if matches!(node.kind, ViewKind::CardStyled { .. }) {
        return Some(node.id);
    }
    node.children.iter().find_map(find_card)
}

fn lowered_inner(node: &ViewNode) -> Option<(String, f32, [f32; 2])> {
    if let ViewKind::CardStyled { shadows, .. } = &node.kind {
        return shadows.as_ref().and_then(|effects| effects.inner.as_ref()).map(|spec| {
            (spec.color.clone(), spec.blur, spec.offset)
        });
    }
    node.children.iter().find_map(lowered_inner)
}

fn harness(with_shadow: bool) -> UiTestHarness<InnerShadowApp> {
    UiTestHarness::new(
        InnerShadowApp { with_shadow },
        Viewport {
            width: 180,
            height: 140,
        },
    )
    .expect("harness builds")
}

fn luminance(pixel: &image::Rgba<u8>) -> f64 {
    let [r, g, b, _] = pixel.0;
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

/// Luminance along the mid-height scanline, starting 2px inside the left
/// border, which is past the 1px outline and inside the surface fill.
fn inside_border_profile(
    image: &image::RgbaImage,
    left: u32,
    top: u32,
    height: u32,
    samples: u32,
) -> Vec<f64> {
    let y = top + height / 2;
    (0..samples)
        .map(|index| luminance(image.get_pixel(left + 2 + index, y)))
        .collect()
}

fn changed_in_box(
    base: &image::RgbaImage,
    shadowed: &image::RgbaImage,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
) -> u64 {
    let mut changed = 0;
    for y in top..top + height {
        for x in left..left + width {
            let a = base.get_pixel(x, y).0;
            let b = shadowed.get_pixel(x, y).0;
            if (0..4).any(|channel| a[channel].abs_diff(b[channel]) > 8) {
                changed += 1;
            }
        }
    }
    changed
}

/// PIN (REQ-449): removing the inner-shadow paint (or dropping the view option)
/// makes both frames identical and collapses the inside-border gradient to
/// zero, which fails the assertions below.
#[test]
fn req449_inner_shadow_changes_inside_border_luminance_gradient() {
    let mut plain = harness(false);
    let mut shadowed = harness(true);

    // The option must survive view lowering before any pixels are compared.
    assert_eq!(lowered_inner(&plain.tree().root), None);
    assert_eq!(
        lowered_inner(&shadowed.tree().root),
        Some(("#000000".to_owned(), 12.0, [0.0, 0.0]))
    );

    let base = plain.capture_snapshot().expect("baseline frame renders");
    let with_shadow = shadowed.capture_snapshot().expect("inner-shadow frame renders");

    // The option actually repaints the surface, not just the tree metadata.
    let diff = compare_snapshots(&base, &with_shadow, 8).expect("snapshot statistics");
    assert!(
        diff.changed_pixels >= 100,
        "inner shadow must repaint the border band: changed={} total={}",
        diff.changed_pixels,
        diff.total_pixels
    );

    let card = find_card(&shadowed.tree().root).expect("surface lowers to CardStyled");
    let bounds = shadowed.layout_metrics(card).expect("card layout").bounds;
    let left = bounds[0] as u32;
    let top = bounds[1] as u32;
    let height = bounds[3] as u32;
    let plain_profile = inside_border_profile(&base, left, top, height, 14);
    let shadow_profile = inside_border_profile(&with_shadow, left, top, height, 14);

    // Without the shadow the band is a flat white surface fill.
    let plain_span = plain_profile.last().unwrap() - plain_profile.first().unwrap();
    assert!(
        plain_span.abs() < 5.0,
        "unshadowed inside-border band should be flat, got {plain_profile:?}"
    );

    // With the shadow the edge is darkened and luminance rises toward the
    // interior over roughly the 12px blur radius.
    let shadow_span = shadow_profile.last().unwrap() - shadow_profile.first().unwrap();
    assert!(
        shadow_span >= 40.0,
        "inner shadow must create an inside-border luminance gradient: \
         profile={shadow_profile:?}, span={shadow_span}"
    );
    assert!(
        shadow_profile.first().unwrap() + 30.0 < *plain_profile.first().unwrap(),
        "the pixel just inside the border must be darker with the shadow: \
         plain={:?}, shadow={:?}",
        plain_profile.first(),
        shadow_profile.first()
    );
    let non_decreasing = shadow_profile
        .windows(2)
        .filter(|pair| pair[1] + 2.0 >= pair[0])
        .count();
    assert!(
        non_decreasing >= shadow_profile.len() - 3,
        "luminance should fade monotonically inward: {shadow_profile:?}"
    );

    // The change is confined to the border band; the flat interior is intact.
    let interior_changed = changed_in_box(
        &base,
        &with_shadow,
        left + 24,
        top + height / 2 - 8,
        48,
        16,
    );
    assert_eq!(
        interior_changed, 0,
        "inner shadow must not repaint the card interior"
    );
}

struct SoftShadowApp;

impl App for SoftShadowApp {
    fn view(&mut self) -> View {
        View::surface(vec![], None, None).soft_shadow(SoftShadowSpec::new(
            [3.0, 6.0],
            8.0,
            72,
            18.0,
            24,
        ))
    }
}

/// PIN (REQ-449): the two-layer (key + ambient) soft shadow option survives
/// lowering to the built CardStyled node that the paint path reads.
#[test]
fn req449_soft_shadow_option_survives_lowering() {
    let harness = UiTestHarness::new(
        SoftShadowApp,
        Viewport {
            width: 120,
            height: 80,
        },
    )
    .expect("harness builds");
    let spec = {
        fn visit(node: &ViewNode) -> Option<SoftShadowSpec> {
            if let ViewKind::CardStyled { shadows, .. } = &node.kind {
                return shadows
                    .as_ref()
                    .and_then(|effects| effects.soft.clone());
            }
            node.children.iter().find_map(visit)
        }
        visit(&harness.tree().root).expect("soft shadow lowers to CardStyled")
    };
    assert_eq!(spec.key_offset, [3.0, 6.0]);
    assert_eq!((spec.key_blur, spec.key_alpha), (8.0, 72));
    assert_eq!((spec.ambient_blur, spec.ambient_alpha), (18.0, 24));
    assert!(
        spec.ambient_blur > spec.key_blur && spec.ambient_alpha < spec.key_alpha,
        "ambient layer must be wider and fainter than the key layer"
    );
}
