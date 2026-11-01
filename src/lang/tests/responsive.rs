use super::*;

#[test]
fn responsive_can_use_a_container_width_binding() {
    let source = r#"
app ContainerResponsiveTest {
  window { title: "Responsive" size: 640, 480 min_size: 400, 300 }
  bind panel_width: Int = 500;
  view {
    Responsive(breakpoint: 900, width_binding: panel_width) {
      narrow: Text("Narrow")
      wide: Text("Wide")
    }
  }
}
"#;
    let mut runtime = compile("container_responsive.ame", source).unwrap();
    assert!(
        matches!(runtime.view_tree().unwrap().root.kind, ViewKind::Text(ref text) if text == "Narrow")
    );

    runtime
        .set_binding("panel_width", Value::Int(1100))
        .unwrap();
    assert!(
        matches!(runtime.view_tree().unwrap().root.kind, ViewKind::Text(ref text) if text == "Wide")
    );
}

#[test]
fn content_max_width_can_be_defaulted_overridden_or_disabled() {
    let app = |setting: &str| {
        compile(
                "content_width.ame",
                &format!(
                    "app ContentWidth {{ {setting} window {{ title: \"Content width\" size: 1440, 900 min_size: 320, 240 }} view {{ Text(\"Workspace\") }} }}"
                ),
            )
            .unwrap()
    };

    let default = app("");
    assert_eq!(
        App::content_max_width(&default),
        Some(crate::app::DEFAULT_CONTENT_MAX_WIDTH)
    );

    let bounded = app("content_max_width: 1600;");
    assert_eq!(App::content_max_width(&bounded), Some(1600.0));

    let workspace = app("content_max_width: none;");
    assert_eq!(App::content_max_width(&workspace), None);
}

#[test]
fn responsive_selects_compact_regular_and_wide_layouts() {
    let source = r#"
app ThreeTierResponsiveTest {
  window { title: "Responsive" size: 1200, 800 min_size: 320, 240 }
  view {
    Responsive(breakpoint: 600, regular_breakpoint: 1000) {
      compact: Text("Compact")
      regular: Text("Regular")
      wide: Text("Wide")
    }
  }
}
"#;
    for (width, expected) in [(500, "Compact"), (800, "Regular"), (1200, "Wide")] {
        let runtime = compile("three_tier_responsive.ame", source).unwrap();
        let mut harness = crate::testing::UiTestHarness::new(
            runtime,
            crate::app::Viewport { width, height: 800 },
        )
        .unwrap();
        assert!(matches!(
            harness.tree().root.kind,
            ViewKind::Responsive { .. }
        ));
        let active = harness
            .measurement_report()
            .unwrap()
            .nodes
            .into_iter()
            .filter_map(|node| node.label)
            .filter(|label| ["Compact", "Regular", "Wide"].contains(&label.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(active, [expected], "viewport width {width}");
    }
}

#[test]
fn responsive_branches_use_their_parent_container_width() {
    let source = r#"
app ContainerResponsiveBranches {
  window { title: "Container responsive" size: 1440, 900 min_size: 320, 240 }
  content_max_width: none;
  view {
    VStack(spacing: 12) {
      Responsive(breakpoint: 600) {
        compact: Text("Narrow panel")
        wide: Text("Wide panel")
      }.frame(width: 480)
      Responsive(breakpoint: 600) {
        compact: Text("Narrow panel")
        wide: Text("Wide panel")
      }.frame(width: 900)
    }
  }
}
"#;
    let runtime = compile("container_responsive_branches.ame", source).unwrap();
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 1440,
            height: 900,
        },
    )
    .unwrap();

    let labels = harness
        .measurement_report()
        .unwrap()
        .nodes
        .into_iter()
        .filter_map(|node| node.label)
        .filter(|label| ["Narrow panel", "Wide panel"].contains(&label.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(labels, ["Narrow panel", "Wide panel"]);
}

#[test]
fn responsive_metric_function_tracks_the_runtime_viewport() {
    let source = r#"
app FluidPanel {
  window { title: "Fluid" size: 1440, 900 min_size: 400, 300 }
  fn inspectorWidth(): Int { ViewportWidth() < 600 ? 72 : ResponsiveLength(248, 1440, 200, 340) }
  view { Text("Inspector").frame(width: inspectorWidth(), height: 64) }
}
"#;
    let mut runtime = compile("fluid_panel.ame", source).unwrap();
    let frame_width = |runtime: &AmeRuntime| match runtime.view_tree().unwrap().root.kind {
        ViewKind::Frame { width, .. } => width,
        _ => panic!("expected framed responsive panel"),
    };

    assert_eq!(frame_width(&runtime), Some(248));
    App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::Resized {
            width: 480,
            height: 900,
        },
    );
    assert_eq!(frame_width(&runtime), Some(72));
    App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::Resized {
            width: 720,
            height: 900,
        },
    );
    assert_eq!(frame_width(&runtime), Some(200));
    App::on_event(
        &mut runtime,
        &crate::event::AmeEvent::Resized {
            width: 2880,
            height: 900,
        },
    );
    assert_eq!(frame_width(&runtime), Some(340));
}

#[test]
fn bounded_yureru_style_layout_metric_tracks_breakpoints_and_caps() {
    let source = r#"
app SharedInsets {
  window { title: "Shared insets" size: 1440, 900 min_size: 320, 300 }
  fn horizontalInset(): Int {
    ViewportWidth() < 600
      ? Clamp((ViewportWidth() * 45 + 500) / 1000, 12, 20)
      : (ViewportWidth() < 1000
          ? Clamp((ViewportWidth() * 25 + 500) / 1000, 20, 28)
          : Clamp((ViewportWidth() * 22 + 500) / 1000, 28, 48))
  }
  view { Text(horizontalInset()) }
}
"#;
    let mut runtime = compile("shared_insets.ame", source).unwrap();
    let inset = |runtime: &AmeRuntime| match runtime.view_tree().unwrap().root.kind {
        ViewKind::Text(ref text) => text.clone(),
        _ => panic!("expected inset text"),
    };

    for (width, expected) in [
        (1440, "32"),
        (320, "14"),
        (480, "20"),
        (600, "20"),
        (900, "23"),
        (1000, "28"),
        (2880, "48"),
    ] {
        App::on_event(
            &mut runtime,
            &crate::event::AmeEvent::Resized { width, height: 900 },
        );
        assert_eq!(inset(&runtime), expected, "viewport width {width}");
    }
}

#[test]
fn clamp_rejects_non_int_arguments_and_inverted_bounds() {
    let wrong_type = r#"
app BadClampType {
  window { title: "Bad clamp" size: 640, 480 min_size: 320, 240 }
  view { Text(Clamp(true, 0, 1)) }
}
"#;
    assert!(
        compile("bad_clamp_type.ame", wrong_type)
            .unwrap_err()
            .message
            .contains("Clamp requires three Int arguments")
    );

    let inverted_bounds = r#"
app BadClampBounds {
  window { title: "Bad clamp" size: 640, 480 min_size: 320, 240 }
  view { Text(Clamp(3, 4, 2)) }
}
"#;
    let runtime = compile("bad_clamp_bounds.ame", inverted_bounds).unwrap();
    assert!(
        runtime
            .view_tree()
            .unwrap_err()
            .message
            .contains("Clamp requires min <= max")
    );
}

#[test]
fn viewport_width_expression_supports_breakpoint_layout_rules() {
    let source = r#"
app BreakpointPanel {
  window { title: "Breakpoints" size: 1440, 900 min_size: 400, 300 }
  view {
    Text("Inspector").frame(
      width: ViewportWidth() < 600 ? 120 : (ViewportWidth() < 1000 ? 240 : ResponsiveLength(300, 1440, 260, 400)),
      height: 64
    )
  }
}
"#;
    let mut runtime = compile("breakpoint_panel.ame", source).unwrap();
    let frame_width = |runtime: &AmeRuntime| match runtime.view_tree().unwrap().root.kind {
        ViewKind::Frame { width, .. } => width,
        _ => panic!("expected framed breakpoint panel"),
    };

    assert_eq!(frame_width(&runtime), Some(300));
    for (width, expected) in [(599, 120), (600, 240), (999, 240), (1000, 260), (2880, 400)] {
        App::on_event(
            &mut runtime,
            &crate::event::AmeEvent::Resized { width, height: 900 },
        );
        assert_eq!(
            frame_width(&runtime),
            Some(expected),
            "viewport width {width}"
        );
    }
}

#[test]
fn viewport_height_expression_tracks_height_only_resizes() {
    let source = r#"
app ResponsiveHeightPanel {
  window { title: "Height" size: 1000, 900 min_size: 400, 300 }
  view {
    Text("Canvas").frame(
      width: 240,
      height: ViewportHeight() < 500 ? 180 : ResponsiveHeight(400, 900, 300, 700)
    )
  }
}
"#;
    let mut runtime = compile("responsive_height.ame", source).unwrap();
    let frame_height = |runtime: &AmeRuntime| match runtime.view_tree().unwrap().root.kind {
        ViewKind::Frame { height, .. } => height,
        _ => panic!("expected framed responsive canvas"),
    };

    assert_eq!(frame_height(&runtime), Some(400));
    for (height, expected) in [(499, 180), (500, 300), (1800, 700)] {
        App::on_event(
            &mut runtime,
            &crate::event::AmeEvent::Resized {
                width: 1000,
                height,
            },
        );
        assert_eq!(
            frame_height(&runtime),
            Some(expected),
            "viewport height {height}"
        );
    }
}
