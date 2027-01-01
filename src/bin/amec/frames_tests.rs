//! Unit tests for the `amec frames` sequence-QC command. They exercise the real
//! parser, pixel metrics, diff, gate evaluation and JSON report on synthetic
//! in-memory RGBA8 frames, with no filesystem or GUI dependency.

use crate::frames::{
    FramesArgs, LoadedFrame, analyze_frame, analyze_sequence, build_report, compare_frames,
    gate_failures, parse_frames_args,
};

fn parse(extra: &[&str]) -> FramesArgs {
    let mut arguments = vec!["frames-dir".to_owned()];
    arguments.extend(extra.iter().map(|item| (*item).to_owned()));
    parse_frames_args(arguments).expect("frames args parse")
}

fn solid(name: &str, width: u32, height: u32, rgb: [u8; 3]) -> LoadedFrame {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..width * height {
        rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
    }
    LoadedFrame {
        file: name.to_owned(),
        width,
        height,
        rgba,
    }
}

#[test]
fn parser_accepts_flags_and_defaults() {
    let defaults = parse(&[]);
    assert_eq!(defaults.format, "json");
    assert_eq!(defaults.clip_white, 250);
    assert_eq!(defaults.clip_black, 5);
    assert_eq!(defaults.black_frame_luma, 2.0);
    assert_eq!(defaults.color_tolerance, 0);
    assert!(defaults.regions.is_empty());
    assert!(defaults.min_mean_luma.is_none());
    assert!(defaults.raw_size.is_none());

    let full = parse(&[
        "--format",
        "text",
        "--output",
        "report.json",
        "--raw",
        "64x32",
        "--clip-white",
        "240",
        "--clip-black",
        "8",
        "--black-frame-luma",
        "4.5",
        "--color-tolerance",
        "3",
        "--region",
        "hero=1,2,10,20",
        "--region",
        "3,4,5,6",
        "--min-mean-luma",
        "10",
        "--max-mean-luma",
        "200",
        "--min-max-luma",
        "128",
        "--max-clipped-white-ratio",
        "0.1",
        "--max-clipped-black-ratio",
        "0.2",
        "--max-flicker",
        "12.5",
        "--min-motion",
        "0.5",
        "--max-static-frames",
        "1",
        "--max-black-frames",
        "0",
        "--max-single-color-ratio",
        "0.9",
        "--min-region-luma",
        "5",
        "--max-region-luma",
        "180",
        "--max-region-single-color-ratio",
        "0.8",
    ]);
    assert_eq!(full.format, "text");
    assert_eq!(full.output.unwrap().to_string_lossy(), "report.json");
    assert_eq!(full.raw_size, Some((64, 32)));
    assert_eq!(full.clip_white, 240);
    assert_eq!(full.clip_black, 8);
    assert_eq!(full.black_frame_luma, 4.5);
    assert_eq!(full.color_tolerance, 3);
    assert_eq!(full.regions.len(), 2);
    assert_eq!(full.regions[0].name, "hero");
    assert_eq!(
        (
            full.regions[0].rect.x,
            full.regions[0].rect.y,
            full.regions[0].rect.width,
            full.regions[0].rect.height
        ),
        (1, 2, 10, 20)
    );
    assert_eq!(full.regions[1].name, "region_1");
    assert_eq!(full.min_mean_luma, Some(10.0));
    assert_eq!(full.max_mean_luma, Some(200.0));
    assert_eq!(full.min_max_luma, Some(128.0));
    assert_eq!(full.max_clipped_white_ratio, Some(0.1));
    assert_eq!(full.max_clipped_black_ratio, Some(0.2));
    assert_eq!(full.max_flicker, Some(12.5));
    assert_eq!(full.min_motion, Some(0.5));
    assert_eq!(full.max_static_frames, Some(1));
    assert_eq!(full.max_black_frames, Some(0));
    assert_eq!(full.max_single_color_ratio, Some(0.9));
    assert_eq!(full.min_region_luma, Some(5.0));
    assert_eq!(full.max_region_luma, Some(180.0));
    assert_eq!(full.max_region_single_color_ratio, Some(0.8));
}

#[test]
fn parser_rejects_bad_inputs() {
    let alias = parse(&["--max-clipped-ratio", "0.25"]);
    assert_eq!(alias.max_clipped_white_ratio, Some(0.25));
    assert_eq!(alias.max_clipped_black_ratio, Some(0.25));
    let err = parse_frames_args(vec!["--help".to_owned()]).unwrap_err();
    assert!(err.starts_with("__HELP__\n"), "{err}");
    assert!(parse_frames_args(Vec::new()).is_err());
    assert!(parse_frames_args(vec!["a".into(), "b".into()]).is_err());
    assert!(parse_frames_args(vec!["dir".into(), "--bogus".into()]).is_err());
    for bad in [
        vec!["dir", "--max-clipped-white-ratio", "1.5"],
        vec!["dir", "--max-single-color-ratio", "-0.1"],
        vec!["dir", "--min-mean-luma", "NaN"],
        vec!["dir", "--max-flicker", "inf"],
        vec!["dir", "--region", "1,2,3"],
        vec!["dir", "--region", "0,0,0,4"],
        vec!["dir", "--raw", "0x10"],
        vec!["dir", "--raw", "abc"],
        vec!["dir", "--clip-black", "200", "--clip-white", "100"],
        vec!["dir", "--max-static-frames", "-1"],
    ] {
        assert!(
            parse_frames_args(bad.iter().map(|s| (*s).to_owned()).collect()).is_err(),
            "expected rejection for {bad:?}"
        );
    }
    let err = parse_frames_args(
        ["--min-mean-luma", "--max-flicker"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    )
    .unwrap_err();
    assert!(err.contains("--min-mean-luma requires"), "{err}");
}

#[test]
fn solid_frame_reports_exact_luma_and_dominant_colour() {
    let args = parse(&[]);
    let frame = solid("f000.png", 4, 4, [100, 100, 100]);
    let metrics = analyze_frame(&frame.rgba, 4, 4, &args).expect("frame analyzes");
    assert!((metrics.mean_luma - 100.0).abs() < 1e-9);
    assert!((metrics.max_luma - 100.0).abs() < 1e-9);
    assert!((metrics.min_luma - 100.0).abs() < 1e-9);
    assert_eq!(metrics.clipped_white_ratio, 0.0);
    assert_eq!(metrics.clipped_black_ratio, 0.0);
    assert_eq!(metrics.dominant_color, [100, 100, 100]);
    assert_eq!(metrics.dominant_ratio, 1.0);
    assert_eq!(metrics.histogram[100 / 16], 16);
    assert_eq!(metrics.histogram.iter().sum::<u64>(), 16);
}

#[test]
fn clipped_white_and_black_ratios_use_luma_thresholds() {
    let args = parse(&[]);
    let mut rgba = Vec::new();
    rgba.extend_from_slice(&[255, 255, 255, 255]);
    rgba.extend_from_slice(&[255, 255, 255, 255]);
    rgba.extend_from_slice(&[0, 0, 0, 255]);
    rgba.extend_from_slice(&[0, 0, 0, 255]);
    let metrics = analyze_frame(&rgba, 2, 2, &args).expect("frame analyzes");
    assert!((metrics.mean_luma - 127.5).abs() < 1e-9);
    assert!((metrics.max_luma - 255.0).abs() < 1e-9);
    assert!((metrics.min_luma).abs() < 1e-9);
    assert_eq!(metrics.clipped_white_ratio, 0.5);
    assert_eq!(metrics.clipped_black_ratio, 0.5);
    assert_eq!(metrics.dominant_ratio, 0.5);

    let saturated = solid("f.png", 2, 2, [255, 255, 255]);
    let metrics = analyze_frame(&saturated.rgba, 2, 2, &args).unwrap();
    assert_eq!(metrics.clipped_white_ratio, 1.0);
    let black = solid("f.png", 2, 2, [0, 0, 0]);
    let metrics = analyze_frame(&black.rgba, 2, 2, &args).unwrap();
    assert_eq!(metrics.clipped_black_ratio, 1.0);
}

#[test]
fn colour_tolerance_buckets_near_identical_colours() {
    let exact = parse(&[]);
    let mut rgba = Vec::new();
    rgba.extend_from_slice(&[10, 20, 30, 255]);
    rgba.extend_from_slice(&[12, 20, 30, 255]);
    rgba.extend_from_slice(&[10, 20, 30, 255]);
    rgba.extend_from_slice(&[12, 20, 30, 255]);
    let metrics = analyze_frame(&rgba, 2, 2, &exact).unwrap();
    assert_eq!(metrics.dominant_ratio, 0.5);

    let tolerant = parse(&["--color-tolerance", "4"]);
    let metrics = analyze_frame(&rgba, 2, 2, &tolerant).unwrap();
    assert_eq!(metrics.dominant_ratio, 1.0);
    assert_eq!(metrics.dominant_color, [11, 20, 30]);
}

#[test]
fn compare_frames_measures_mean_absolute_luma_diff_and_changed_pixels() {
    let before = solid("a", 2, 2, [0, 0, 0]);
    let mut after = before.rgba.clone();
    after[0..4].copy_from_slice(&[255, 255, 255, 255]);
    let diff = compare_frames(&before.rgba, &after, 2, 2);
    assert!((diff.mean_abs_diff - 255.0 / 4.0).abs() < 1e-9);
    assert_eq!(diff.changed_pixels, 1);
    assert_eq!(diff.changed_ratio, 0.25);
    assert_eq!(diff.max_channel_diff, 255);

    let identical = compare_frames(&before.rgba, &before.rgba, 2, 2);
    assert_eq!(identical.mean_abs_diff, 0.0);
    assert_eq!(identical.changed_pixels, 0);
    assert_eq!(identical.max_channel_diff, 0);
}

#[test]
fn static_sequence_is_detected_and_gated() {
    let frames = vec![
        solid("f000.png", 2, 2, [90, 90, 90]),
        solid("f001.png", 2, 2, [90, 90, 90]),
        solid("f002.png", 2, 2, [90, 90, 90]),
    ];
    let args = parse(&["--min-motion", "0.1"]);
    let records = analyze_sequence(&args, &frames).unwrap();
    assert!(records[0].diff_prev.is_none());
    assert!(!records[0].static_pair);
    assert!(records[1].static_pair && records[2].static_pair);
    let failures = gate_failures(&args, &records);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].contains("static"), "{failures:?}");
    let report = build_report(&args, &records, &failures);
    assert_eq!(report["status"], "FAIL");
    assert_eq!(report["aggregate"]["motion_still"], true);
    assert_eq!(report["aggregate"]["static_pairs"], 2);
    assert_eq!(report["aggregate"]["flicker"]["max"], 0.0);
    assert_eq!(report["frames"][0]["diff_prev"], serde_json::Value::Null);

    let moving = parse(&["--min-motion", "0.1"]);
    let moving_frames = vec![
        solid("f000.png", 2, 2, [0, 0, 0]),
        solid("f001.png", 2, 2, [100, 100, 100]),
    ];
    let records = analyze_sequence(&moving, &moving_frames).unwrap();
    assert!(gate_failures(&moving, &records).is_empty());
    let report = build_report(&moving, &records, &[]);
    assert_eq!(report["status"], "PASS");
    assert_eq!(report["aggregate"]["motion_still"], false);
    assert_eq!(report["aggregate"]["flicker"]["max"], 100.0);

    let static_gate = parse(&["--max-static-frames", "1"]);
    let records = analyze_sequence(&static_gate, &frames).unwrap();
    let failures = gate_failures(&static_gate, &records);
    assert!(
        failures
            .iter()
            .any(|failure| failure.contains("--max-static-frames")),
        "{failures:?}"
    );
}

#[test]
fn black_frames_are_detected_and_gated() {
    let frames = vec![
        solid("f000.png", 2, 2, [0, 0, 0]),
        solid("f001.png", 2, 2, [80, 80, 80]),
    ];
    let args = parse(&["--max-black-frames", "0"]);
    let records = analyze_sequence(&args, &frames).unwrap();
    assert!(records[0].black);
    assert!(!records[1].black);
    let failures = gate_failures(&args, &records);
    assert_eq!(failures.len(), 1, "{failures:?}");
    assert!(failures[0].contains("black"), "{failures:?}");
    assert!(failures[0].contains("f000.png"), "{failures:?}");
    let report = build_report(&args, &records, &failures);
    assert_eq!(report["aggregate"]["black_frames"]["count"], 1);
    assert_eq!(report["aggregate"]["black_frames"]["files"][0], "f000.png");
    assert_eq!(report["frames"][0]["black"], true);

    let allowed = parse(&["--max-black-frames", "1"]);
    let records = analyze_sequence(&allowed, &frames).unwrap();
    assert!(gate_failures(&allowed, &records).is_empty());
}

#[test]
fn luma_and_single_colour_gates_report_failures() {
    let frames = vec![
        solid("dark.png", 2, 2, [10, 10, 10]),
        solid("flat.png", 2, 2, [200, 200, 200]),
    ];
    let args = parse(&[
        "--min-mean-luma",
        "50",
        "--max-mean-luma",
        "150",
        "--min-max-luma",
        "100",
        "--max-clipped-white-ratio",
        "0.0",
        "--max-clipped-black-ratio",
        "0.0",
        "--max-single-color-ratio",
        "0.9",
        "--max-flicker",
        "10",
    ]);
    let records = analyze_sequence(&args, &frames).unwrap();
    let failures = gate_failures(&args, &records);
    let joined = failures.join("\n");
    assert!(joined.contains("dark.png: mean_luma"), "{joined}");
    assert!(joined.contains("--min-mean-luma"), "{joined}");
    assert!(joined.contains("--min-max-luma"), "{joined}");
    assert!(joined.contains("flat.png: mean_luma"), "{joined}");
    assert!(joined.contains("--max-mean-luma"), "{joined}");
    assert!(joined.contains("--max-single-color-ratio"), "{joined}");
    assert!(joined.contains("--max-flicker"), "{joined}");
    let report = build_report(&args, &records, &failures);
    assert_eq!(report["passed"], false);
    assert_eq!(report["status"], "FAIL");
    assert_eq!(report["frames"].as_array().unwrap().len(), 2);
    assert_eq!(report["aggregate"]["mean_luma"]["min"], 10.0);
    assert_eq!(report["aggregate"]["mean_luma"]["max"], 200.0);
    assert_eq!(report["aggregate"]["mean_luma"]["avg"], 105.0);
    assert_eq!(report["thresholds"]["max_flicker"], 10.0);
}

#[test]
fn regions_report_luma_colour_and_gate_breakdowns() {
    let mut rgba = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            let value = if x < 2 { 255 } else { 0 };
            let _ = y;
            rgba.extend_from_slice(&[value, value, value, 255]);
        }
    }
    let frame = LoadedFrame {
        file: "split.png".to_owned(),
        width: 4,
        height: 4,
        rgba,
    };
    let args = parse(&[
        "--region",
        "left=0,0,2,4",
        "--region",
        "right=2,0,2,4",
        "--min-region-luma",
        "100",
        "--max-region-single-color-ratio",
        "0.9",
    ]);
    let records = analyze_sequence(&args, &[frame]).unwrap();
    let regions = &records[0].metrics.regions;
    assert_eq!(regions.len(), 2);
    assert!((regions[0].mean_luma - 255.0).abs() < 1e-9);
    assert_eq!(regions[0].dominant_color, [255, 255, 255]);
    assert_eq!(regions[0].dominant_ratio, 1.0);
    assert!(regions[1].mean_luma.abs() < 1e-9);
    assert_eq!(regions[1].dominant_color, [0, 0, 0]);
    let failures = gate_failures(&args, &records);
    let joined = failures.join("\n");
    assert!(joined.contains("region `right` mean_luma"), "{joined}");
    assert!(
        joined.contains("--max-region-single-color-ratio"),
        "{joined}"
    );
    let report = build_report(&args, &records, &failures);
    assert_eq!(report["frames"][0]["regions"][0]["name"], "left");
    assert_eq!(
        report["frames"][0]["regions"][0]["rect"],
        serde_json::json!([0, 0, 2, 4])
    );
    assert_eq!(report["frames"][0]["regions"][1]["mean_luma"], 0.0);
}

#[test]
fn region_outside_the_frame_is_an_error() {
    let frame = solid("small.png", 2, 2, [10, 10, 10]);
    let args = parse(&["--region", "wide=0,0,4,2"]);
    let err = analyze_sequence(&args, &[frame]).err().expect("error");
    assert!(err.contains("outside the 2x2 frame"), "{err}");
}

#[test]
fn mismatched_frame_sizes_are_rejected() {
    let frames = vec![
        solid("a.png", 2, 2, [0, 0, 0]),
        solid("b.png", 3, 2, [0, 0, 0]),
    ];
    let err = analyze_sequence(&parse(&[]), &frames).err().expect("error");
    assert!(err.contains("b.png"), "{err}");
    assert!(err.contains("2x2"), "{err}");
}
