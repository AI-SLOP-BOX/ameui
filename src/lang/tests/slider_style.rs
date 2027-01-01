use super::*;
use crate::app::Viewport;
use crate::testing::UiTestHarness;

const SOURCE: &str = r##"
app SliderStyle {
  window { title: "Slider style" size: 420, 220 min_size: 320, 160 }
  bind level: Float = 0.4;
  action changed;
  view {
    VStack(spacing: 8) {
      // `align_items: start` keeps the row from stretching both sliders to the
      // tallest one, so each control box keeps the height it asked for.
      HStack(spacing: 8, align_items: start) {
        Slider(level, min: 0.0, max: 1.0, action: changed, height: 20, track_thickness: 10, track_color: "#202225", active_color: "#E98245", thumb_color: "#FFFFFF")
        Slider(level, min: 0.0, max: 1.0, action: changed)
      }
    }
  }
}
"##;

/// Finds the slider whose `height` option is present (`styled`) or absent.
fn find_slider(node: &crate::view::ViewNode, styled: bool) -> Option<&crate::view::ViewNode> {
    if matches!(
        &node.kind,
        crate::view::ViewKind::Slider { height, .. } if height.is_some() == styled
    ) {
        return Some(node);
    }
    node.children
        .iter()
        .find_map(|child| find_slider(child, styled))
}

fn slider_ids(node: &crate::view::ViewNode, out: &mut Vec<crate::view::ViewId>) {
    if matches!(node.kind, crate::view::ViewKind::Slider { .. }) {
        out.push(node.id);
    }
    for child in &node.children {
        slider_ids(child, out);
    }
}

/// REQ-714: `.ame` can style a slider without forking the theme — track /
/// active / thumb colours, bar thickness, and the control box height all reach
/// the view tree, and the default slider keeps the shipped 32px box.
#[test]
fn slider_style_options_reach_the_view_and_the_layout() {
    let runtime = compile("slider_style.ame", SOURCE).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width: 420,
            height: 220,
        },
    )
    .expect("harness builds");

    // Force one frame so the layout bounds below are populated.
    harness.painted_nodes().expect("first frame paints");

    let mut ids = Vec::new();
    slider_ids(&harness.tree().root, &mut ids);
    assert_eq!(ids.len(), 2, "both sliders lower");

    let styled =
        find_slider(&harness.tree().root, true).expect("styled slider lowers with its height");
    let crate::view::ViewKind::Slider {
        track_color,
        active_color,
        thumb_color,
        track_thickness,
        height,
        ..
    } = &styled.kind
    else {
        unreachable!("matched above")
    };
    assert_eq!(track_color.as_deref(), Some("#202225"));
    assert_eq!(active_color.as_deref(), Some("#E98245"));
    assert_eq!(thumb_color.as_deref(), Some("#FFFFFF"));
    assert_eq!(*track_thickness, Some(10.0));
    assert_eq!(*height, Some(20.0));

    // The 20px request must actually size the laid-out box (the old slider had
    // a hard 32px preferred height and a 32px floor).
    let bounds = harness
        .layout_bounds(styled.id)
        .expect("styled slider has layout bounds");
    assert!(
        (bounds[3] - 20.0).abs() < 0.5,
        "styled slider box must be 20px tall, got {}",
        bounds[3]
    );

    // The unstyled sibling keeps the shipped height, so this is opt-in.
    let plain = find_slider(&harness.tree().root, false).expect("plain slider lowers");
    let plain_bounds = harness
        .layout_bounds(plain.id)
        .expect("plain slider has layout bounds");
    assert!(
        (plain_bounds[3] - 32.0).abs() < 0.5,
        "default slider box must stay 32px, got {}",
        plain_bounds[3]
    );
}

/// Style options are validated at parse time so a typo cannot silently paint a
/// default-coloured slider.
#[test]
fn slider_style_options_are_validated() {
    for (option, message) in [
        (r#"track_color: "blue""#, "track_color must be #RRGGBB"),
        (
            r#"track_color: "rgba(32, 34, 37, 0.5)""#,
            "track_color must be #RRGGBB",
        ),
        (
            r#"track_thickness: 40"#,
            "track_thickness must be between 2 and 24",
        ),
        (r#"height: 4"#, "height must be between 16 and 96"),
    ] {
        let source = format!(
            r##"
app BadSlider {{
  window {{ title: "Bad" size: 320, 200 min_size: 240, 160 }}
  bind level: Float = 0.5;
  action changed;
  view {{ Slider(level, min: 0.0, max: 1.0, action: changed, {option}) }}
}}
"##
        );
        let error = compile("bad_slider.ame", &source).expect_err("must be rejected");
        assert!(
            error.to_string().contains(message),
            "expected `{message}`, got {error}"
        );
    }
}
