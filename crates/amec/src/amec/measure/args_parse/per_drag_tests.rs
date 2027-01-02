use super::super::MeasureInteraction;
use super::parse_arguments;

#[test]
fn per_drag_steps_parsing_and_conflict_diagnostics() {
    let parsed = parse_arguments(vec![
        "--drag".into(),
        "10,20->100,20@12".into(),
        "--drag".into(),
        "30,40->30,200@45".into(),
    ])
    .expect("per-drag steps parse");
    assert_eq!(parsed.interactions.len(), 2);
    match (&parsed.interactions[0], &parsed.interactions[1]) {
        (
            MeasureInteraction::Drag {
                steps: Some(12), ..
            },
            MeasureInteraction::Drag {
                steps: Some(45), ..
            },
        ) => {}
        _other => panic!("unexpected drag interactions"),
    }

    let global = parse_arguments(vec![
        "--drag".into(),
        "10,20->100,20".into(),
        "--drag-steps".into(),
        "24".into(),
    ])
    .expect("global drag-steps parses");
    assert_eq!(global.drag_steps, 24);
    assert!(matches!(
        global.interactions[0],
        MeasureInteraction::Drag { steps: None, .. }
    ));

    let conflict = parse_arguments(vec![
        "--drag".into(),
        "10,20->100,20@12".into(),
        "--drag-steps".into(),
        "24".into(),
    ]);
    assert!(conflict.is_err());

    let region = parse_arguments(vec![
        "--assert-region-color".into(),
        "10,10,20,20=#ff0000,4,0.95".into(),
    ])
    .expect("parses --assert-region-color");
    assert_eq!(region.region_color_requests.len(), 1);
}

#[test]
fn parses_relative_drag_flags_and_visual_changed_thresholds() {
    let parsed = parse_arguments(vec![
        "--drag-canvas".into(),
        "probe.timeline:80,0@10".into(),
        "--drag-widget".into(),
        "Scrubber:-20,5".into(),
        "--assert-visual-changed".into(),
        "--min-changed-ratio".into(),
        "0.02".into(),
    ])
    .expect("parses relative drag flags");
    assert!(parsed.assert_visual_changed);
    assert_eq!(parsed.min_changed_ratio, Some(0.02));
    assert!(matches!(
        &parsed.interactions[0],
        MeasureInteraction::DragCanvas {
            canvas_id,
            dx,
            dy,
            steps: Some(10),
            ..
        } if canvas_id == "probe.timeline" && (*dx - 80.0).abs() < 1e-6 && dy.abs() < 1e-6
    ));
    assert!(matches!(
        &parsed.interactions[1],
        MeasureInteraction::DragWidget {
            label,
            dx,
            dy,
            steps: None,
            ..
        } if label == "Scrubber" && (*dx + 20.0).abs() < 1e-6 && (*dy - 5.0).abs() < 1e-6
    ));
}

#[test]
fn parses_drag_modifiers_and_tactile_assertions() {
    let parsed = parse_arguments(vec![
        "--drag".into(),
        "0,0->100,0@10".into(),
        "--drag-modifiers".into(),
        "shift".into(),
        "--drag-modifiers-at".into(),
        "0.5=".into(),
        "--drag-canvas".into(),
        "kagari.viewport:40,0@5".into(),
        "--shift".into(),
        "--assert-region-diff".into(),
        "10,10,20,20=0.05".into(),
        "--assert-no-jump".into(),
        "20".into(),
        "--assert-snap-stable".into(),
        "3".into(),
    ])
    .expect("parses drag modifiers and tactile assertions");
    assert_eq!(parsed.region_diff_requests.len(), 1);
    assert_eq!(parsed.region_diff_requests[0].min_ratio, 0.05);
    assert_eq!(parsed.no_jump_max_px, Some(20.0));
    assert_eq!(parsed.snap_stable_frames, Some(3));
    match &parsed.interactions[0] {
        MeasureInteraction::Drag {
            modifiers,
            modifiers_at,
            ..
        } => {
            assert!(modifiers.shift);
            assert_eq!(modifiers_at.len(), 1);
            assert_eq!(modifiers_at[0].0, 0.5);
            assert!(modifiers_at[0].1.is_empty());
        }
        _ => panic!("expected drag interaction"),
    }
    match &parsed.interactions[1] {
        MeasureInteraction::DragCanvas { modifiers, .. } => assert!(modifiers.shift),
        _ => panic!("expected drag-canvas interaction"),
    }
    assert!(
        parse_arguments(vec!["--drag-modifiers".into(), "shift".into()]).is_err(),
        "--drag-modifiers without a drag must fail"
    );
    assert!(
        parse_arguments(vec![
            "--drag".into(),
            "0,0->10,10".into(),
            "--drag-modifiers-at".into(),
            "1.5=shift".into(),
        ])
        .is_err(),
        "out-of-range modifier switch fraction must fail"
    );
    assert!(
        parse_arguments(vec![
            "--assert-region-diff".into(),
            "10,10,20,20=2.0".into()
        ])
        .is_err(),
        "region diff ratio above 1 must fail"
    );
}

#[test]
fn default_measure_layout_is_full_bleed() {
    let parsed = parse_arguments(vec!["--viewport".into(), "390x844".into()])
        .expect("default measure arguments parse");
    assert!(
        parsed.full_bleed,
        "measure must render the root edge-to-edge without implicit chrome margins"
    );
}

#[test]
fn strict_locales_is_rejected_in_measure() {
    let err = match parse_arguments(vec!["--strict-locales".into()]) {
        Ok(_) => panic!("--strict-locales must be rejected"),
        Err(err) => err,
    };
    assert!(err.contains("usage"), "unexpected error: {err}");
}

#[test]
fn numeric_ranges_report_flag_specific_errors() {
    let cases = [
        ("--max-changed-ratio", "NaN", "maximum changed ratio"),
        ("--max-changed-ratio", "1.5", "maximum changed ratio"),
        (
            "--max-click-dispatch-ms",
            "NaN",
            "maximum click dispatch time",
        ),
        (
            "--max-click-dispatch-ms",
            "-1",
            "maximum click dispatch time",
        ),
        (
            "--max-headless-frame-ms",
            "NaN",
            "maximum headless frame time",
        ),
        ("--center-tolerance", "NaN", "center tolerance"),
        ("--center-tolerance", "-1", "center tolerance"),
    ];
    for (flag, value, expected) in cases {
        let err = match parse_arguments(vec![flag.into(), value.into()]) {
            Ok(_) => panic!("{flag} {value} must be rejected"),
            Err(err) => err,
        };
        assert!(
            err.contains(expected),
            "{flag} {value}: unexpected error: {err}"
        );
    }
}
