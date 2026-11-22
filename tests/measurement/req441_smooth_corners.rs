use super::*;

use ame_ui::testing::compare_snapshots;
use ame_ui::view::ViewId;

/// REQ-441 completion pin: `corner_smoothing: 0.6` must change the painted
/// corner pixels of a Surface relative to `0.0`. The only difference between
/// the two frames is the smoothing factor — same theme, same children, same
/// radius, same viewport — so any changed pixels are attributable to the
/// continuous-corner path.
struct SmoothCornerApp {
    smoothing: f32,
}

impl App for SmoothCornerApp {
    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        View::surface_smoothed(
            vec![View::Text("corners".to_owned())],
            Some("#ffffff".to_owned()),
            Some("#ffffff".to_owned()),
            Some(36.0),
            self.smoothing,
        )
        .frame(Some(180), Some(140))
    }
}

fn find_card(node: &ViewNode) -> Option<ViewId> {
    if matches!(node.kind, ViewKind::CardStyled { .. }) {
        return Some(node.id);
    }
    node.children.iter().find_map(find_card)
}

fn harness(smoothing: f32) -> UiTestHarness<SmoothCornerApp> {
    UiTestHarness::new(
        SmoothCornerApp { smoothing },
        Viewport {
            width: 180,
            height: 140,
        },
    )
    .expect("harness builds")
}

fn lowered_smoothing(harness: &UiTestHarness<SmoothCornerApp>) -> Option<f32> {
    let mut smoothing = None;
    fn visit(node: &ViewNode, out: &mut Option<f32>) {
        if let ViewKind::CardStyled {
            corner_smoothing, ..
        } = &node.kind
        {
            *out = *corner_smoothing;
        }
        for child in &node.children {
            visit(child, out);
        }
    }
    visit(&harness.tree().root, &mut smoothing);
    assert!(
        find_card(&harness.tree().root).is_some(),
        "Surface lowers to CardStyled"
    );
    smoothing
}

/// Count pixels in the top-left corner box whose largest RGBA-channel delta
/// exceeds `threshold`. Corner-only analysis avoids counting antialiasing
/// differences anywhere else in the frame.
fn changed_corner_pixels(
    base: &image::RgbaImage,
    smooth: &image::RgbaImage,
    left: u32,
    top: u32,
    size: u32,
    threshold: u8,
) -> u64 {
    let mut changed = 0;
    for y in top..top + size {
        for x in left..left + size {
            let a = base.get_pixel(x, y).0;
            let b = smooth.get_pixel(x, y).0;
            if (0..4).any(|channel| a[channel].abs_diff(b[channel]) > threshold) {
                changed += 1;
            }
        }
    }
    changed
}

/// PIN (REQ-441): the corner pixels for smoothing 0.6 differ significantly
/// from 0.0. Neutering the paint path (e.g. always generating a circular
/// corner) makes both snapshots byte-identical and trips the assertion below.
#[test]
fn req441_corner_smoothing_changes_corner_pixels() {
    let mut circular = harness(0.0);
    let mut smoothed = harness(0.6);

    // The option must survive lowering before any pixels are compared.
    assert_eq!(lowered_smoothing(&circular), Some(0.0));
    assert_eq!(lowered_smoothing(&smoothed), Some(0.6));

    // The suite already has mandatory offscreen-snapshot tests (grp01), so a
    // missing adapter is a harness failure here too: the completion condition
    // is specifically a *pixel* difference, never just a lowered field.
    let base = circular.capture_snapshot().expect("baseline frame renders");
    let smooth = smoothed.capture_snapshot().expect("smoothed frame renders");
    {
        let diff = compare_snapshots(&base, &smooth, 8).expect("snapshot statistics");
        assert!(
            diff.changed_pixels >= 60,
            "corner_smoothing 0.6 must repaint the surface: changed={} total={} ratio={:.4}",
            diff.changed_pixels,
            diff.total_pixels,
            diff.changed_ratio
        );

        // The changed pixels must sit in the corner region, not in the text or
        // the flat interior of the card.
        let card = find_card(&smoothed.tree().root).expect("card node");
        let bounds = smoothed.layout_metrics(card).expect("card layout").bounds;
        let radius = 36.0f32;
        let corner_size = (radius + 6.0) as u32;
        let corner_changed = changed_corner_pixels(
            &base,
            &smooth,
            bounds[0] as u32,
            bounds[1] as u32,
            corner_size,
            8,
        );
        assert!(
            corner_changed >= 30,
            "top-left corner must differ for smoothing 0.6 vs 0.0: \
             changed corner pixels={corner_changed}, whole frame={}",
            diff.changed_pixels
        );

        // The card interior and the far-away frame edges stay untouched: the
        // difference is a localized shape change, not a global repaint.
        let interior_left = (bounds[0] + radius + 12.0) as u32;
        let interior_top = (bounds[1] + radius + 12.0) as u32;
        let interior_changed = changed_corner_pixels(
            &base,
            &smooth,
            interior_left,
            interior_top,
            12,
            8,
        );
        assert_eq!(
            interior_changed, 0,
            "smoothing must not change the flat card interior"
        );
    }
}
