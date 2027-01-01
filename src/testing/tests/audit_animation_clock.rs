use super::*;

#[test]
fn measurement_report_animation_progress_uses_harness_clock() {
    let runtime = crate::lang::compile(
        "anim_clock_probe.ame",
        r#"
app AnimClockProbe {
  window { title: "Anim" size: 240, 160 min_size: 200, 120 }
  bind fade: Float = 0.2;
  action bump { fade = 1.0; }
  view {
    VStack(spacing: 8) {
      Button("Bump", action: bump)
      Text("Hello").opacity(fade).animate(duration_ms: 200, easing: ease_out)
    }
  }
}
"#,
    )
    .expect("compile");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 240,
            height: 160,
        },
    )
    .unwrap();
    harness.invoke_action("bump", None).expect("invoke bump");
    harness
        .advance_animation_time(Duration::from_millis(100))
        .expect("advance");
    let report = harness.measurement_report().expect("report");
    let progress = report
        .nodes
        .iter()
        .filter_map(|node| node.animation_progress)
        .next()
        .expect("active animation progress reported");
    assert_eq!(progress.elapsed_ms, 100, "{progress:?}");
    assert!((progress.time_fraction - 0.5).abs() < 0.05, "{progress:?}");
}
