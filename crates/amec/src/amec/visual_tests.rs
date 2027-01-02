//! Unit tests for the two newly reachable CLI subcommands. Declared from the
//! `amec` binary crate root, so they exercise the exact parser/decision helpers
//! that `main` uses without needing a GUI or any fixture files on disk.

use std::path::{Path, PathBuf};

use ame_ui::visual_regression::{Tolerance, compare_snapshots_cpu};
use serde_json::json;

use crate::{snapshot, visual};

#[test]
fn visual_parser_rejects_flag_value_swallowing() {
    let err = visual::parse_visual_args(
        ["--output", "--ignore-alpha", "baseline.png", "actual.png"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    )
    .unwrap_err();
    assert!(err.contains("--output requires"), "{err}");

    let err = visual::parse_visual_args(
        ["--diff-image", "--output", "baseline.png", "actual.png"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    )
    .unwrap_err();
    assert!(err.contains("--diff-image requires"), "{err}");
}

#[test]
fn visual_parser_accepts_expected_args() {
    let args = visual::parse_visual_args(
        [
            "baseline.png",
            "actual.png",
            "--width",
            "64",
            "--per-channel",
            "2",
            "--max-changed-pixels",
            "3",
            "--ignore-alpha",
            "--case",
            "hero-banner",
            "--theme",
            "dark",
            "--format",
            "text",
            "--diff-image",
            "diff.png",
            "--output",
            "report.json",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    )
    .expect("full visual arg set parses");
    assert_eq!(args.baseline, PathBuf::from("baseline.png"));
    assert_eq!(args.actual, PathBuf::from("actual.png"));
    assert_eq!(args.width, Some(64));
    assert_eq!(args.per_channel, 2);
    assert_eq!(args.max_changed_pixels, 3);
    assert!(args.ignore_alpha);
    assert_eq!(args.case.as_deref(), Some("hero-banner"));
    assert_eq!(args.theme, "dark");
    assert_eq!(args.format, "text");
    assert_eq!(args.output, Some(PathBuf::from("report.json")));
    assert_eq!(args.diff_image, Some(PathBuf::from("diff.png")));

    let minimal =
        visual::parse_visual_args(["a.png", "b.png"].into_iter().map(str::to_owned).collect())
            .expect("two paths are enough");
    assert_eq!(minimal.width, None);
    assert_eq!(minimal.per_channel, 0);
    assert!(!minimal.ignore_alpha);
    assert_eq!(minimal.theme, "default");
    assert_eq!(minimal.format, "json");
    assert_eq!(minimal.scale, 1.0);
    assert!(!minimal.allow_missing_mask);

    let scaled = visual::parse_visual_args(
        ["a.png", "b.png", "--scale", "2.0", "--allow-missing-mask"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    )
    .expect("scale and allow-missing-mask parse");
    assert_eq!(scaled.scale, 2.0);
    assert!(scaled.allow_missing_mask);

    for bad_scale in ["0", "-1", "NaN", "inf"] {
        let err = visual::parse_visual_args(
            ["a.png", "b.png", "--scale", bad_scale]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        )
        .expect_err("invalid scale must be rejected");
        assert!(err.contains("--scale"), "{err}");
    }

    assert!(
        visual::parse_visual_args(vec!["only-one.png".to_owned()]).is_err(),
        "one path is not a valid invocation"
    );
    assert!(
        visual::parse_visual_args(vec!["--bogus".to_owned()]).is_err(),
        "unknown flags must be rejected"
    );
}

#[test]
fn snapshot_parser_accepts_expected_args() {
    let args = snapshot::parse_snapshot_args(
        [
            "--scene",
            "scene.json",
            "--baseline",
            "baseline.json",
            "--format",
            "text",
            "--output",
            "perf.json",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect(),
    )
    .expect("full snapshot arg set parses");
    assert_eq!(args.scene, PathBuf::from("scene.json"));
    assert_eq!(args.baseline, Some(PathBuf::from("baseline.json")));
    assert_eq!(args.format, "text");
    assert_eq!(args.output, Some(PathBuf::from("perf.json")));

    let minimal =
        snapshot::parse_snapshot_args(vec!["--scene".to_owned(), "scene.json".to_owned()])
            .expect("scene alone is enough");
    assert_eq!(minimal.baseline, None);
    assert_eq!(minimal.format, "json");

    assert!(
        snapshot::parse_snapshot_args(Vec::new()).is_err(),
        "--scene is required"
    );
    assert!(
        snapshot::parse_snapshot_args(vec!["scene.json".to_owned()]).is_err(),
        "positional scene path is not the documented syntax"
    );
}

#[test]
fn decision_maps_real_comparison_result_to_pass_fail() {
    // 4x2 RGBA8 buffers: one changed channel at pixel (1,0).
    let baseline = vec![10_u8; 4 * 4 * 2];
    let mut actual = baseline.clone();
    actual[4] = 200; // red of pixel (1,0): delta 190

    let exact = Tolerance::exact();
    let diff = compare_snapshots_cpu(&baseline, &actual, 4, &exact);
    assert_eq!(diff.changed_pixels, 1);
    let verdict = visual::decide(&diff, &exact);
    assert_eq!(verdict.status, "FAIL");
    assert!(!verdict.passed);
    assert!(
        verdict.reason.contains("changed pixels"),
        "{}",
        verdict.reason
    );

    // Same real pixels, but a caller-chosen 190-unit dead zone absorbs them.
    let lenient = Tolerance::new(190, 0, false);
    let quiet = compare_snapshots_cpu(&baseline, &actual, 4, &lenient);
    let passed = visual::decide(&quiet, &lenient);
    assert_eq!(passed.status, "PASS");
    assert!(passed.passed);
    assert!(passed.reason.contains("within policy"));

    // A genuine size mismatch is never a pass, regardless of the budget.
    let mismatch =
        compare_snapshots_cpu(&baseline, &baseline[..16], 4, &Tolerance::new(0, 99, false));
    assert!(mismatch.size_mismatch);
    let failed = visual::decide(&mismatch, &Tolerance::new(0, 99, false));
    assert_eq!(failed.status, "FAIL");
    assert!(failed.reason.contains("size mismatch"));
}

#[test]
fn missing_image_file_is_an_honest_error() {
    let missing = std::env::temp_dir().join(format!(
        "amec-visual-missing-{}-{}.png",
        std::process::id(),
        "decoder"
    ));
    let error = visual::decode_rgba(Path::new(&missing)).expect_err("missing file must not decode");
    assert!(
        error.contains(&missing.display().to_string()),
        "error must name the offending path: {error}"
    );

    // The whole command must also report the error rather than panicking or
    // emitting a fabricated PASS/FAIL diff.
    let error = visual::run(vec![
        missing.display().to_string(),
        missing.display().to_string(),
    ])
    .expect_err("run must fail for a missing baseline");
    assert!(error.contains(&missing.display().to_string()));
}

#[test]
fn snapshot_inputs_drive_digest_diff_and_perf_verdict() {
    let scene = json!({
        "theme": "dark",
        "width": 1280,
        "height": 720,
        "scale": 1.5,
        "items": [{
            "id": "title", "kind": "text",
            "rect": [8.0, 12.0, 200.0, 24.0], "color": 4278190080u64
        }],
    });
    let params = snapshot::scene_from_json(&scene, "scene.json").expect("scene parses");
    assert_eq!(params.theme, "dark");
    assert_eq!(params.width, 1280);
    assert_eq!(params.items.len(), 1);
    assert_eq!(params.items[0].kind.as_str(), "text");

    let digest = ame_ui::snapshot_policy::capture_digest(&params);
    let diff = ame_ui::snapshot_policy::diff_report(
        digest,
        ame_ui::snapshot_policy::capture_digest(
            &snapshot::scene_from_json(&scene, "scene.json").expect("equivalent scene parses"),
        ),
    );
    assert!(diff.equal());
    let verdict = snapshot::decide(Some(&diff), None);
    assert_eq!(verdict.status, "PASS");
    assert!(verdict.reason.contains("0 differing bits"));

    let changed = json!({
        "theme": "light", "width": 1280, "height": 720, "scale": 1.5,
        "items": [],
    });
    let changed_params = snapshot::scene_from_json(&changed, "changed.json").unwrap();
    let changed_diff = ame_ui::snapshot_policy::diff_report(
        digest,
        ame_ui::snapshot_policy::capture_digest(&changed_params),
    );
    assert_eq!(snapshot::decide(Some(&changed_diff), None).status, "FAIL");

    let perf_json = json!({
        "label": "ci-run",
        "records": [{
            "frame_ms": 8.25, "cache_hits": 9, "cache_misses": 1,
            "frame_budget_ms": 16.67,
        }],
    });
    let perf = snapshot::perf_from_json(&perf_json, "scene.json: perf").expect("perf parses");
    assert_eq!(perf.frame_count(), 1);
    assert_eq!(perf.frame_timings(), vec![8.25]);
    assert!(snapshot::decide(None, Some(&perf)).passed);

    let over_budget = json!({
        "label": "ci-run",
        "records": [{
            "frame_ms": 20.0, "cache_hits": 0, "cache_misses": 1,
            "frame_budget_ms": 16.67,
        }],
    });
    let slow = snapshot::perf_from_json(&over_budget, "scene.json: perf").unwrap();
    let failed = snapshot::decide(None, Some(&slow));
    assert_eq!(failed.status, "FAIL");
    assert!(failed.reason.contains("frame_ms"), "{}", failed.reason);
}

#[test]
fn malformed_scene_and_perf_json_report_errors_without_panicking() {
    let missing_field = json!({ "theme": "dark", "width": 10 });
    let error = snapshot::scene_from_json(&missing_field, "bad.json")
        .expect_err("incomplete scene must be rejected");
    assert!(error.contains("`height`"));
    assert!(
        snapshot::scene_from_json(&json!([1, 2, 3]), "bad.json").is_err(),
        "non-object scene must be rejected"
    );
    let bad_perf = json!({ "records": [{ "frame_ms": 1.0 }] });
    let error = snapshot::perf_from_json(&bad_perf, "bad.json: perf")
        .expect_err("incomplete perf record must be rejected");
    assert!(error.contains("cache_hits"));
}

#[test]
fn visual_mask_excludes_rect_diagnoses_invalid_masks_and_preserves_unmasked() {
    let dir = std::env::temp_dir().join(format!("amec-visual-mask-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let base_path = dir.join("base.png");
    let actual_path = dir.join("actual.png");
    let report_path = dir.join("report.json");
    let html_path = dir.join("report.html");

    let base = image::RgbaImage::from_pixel(16, 16, image::Rgba([10, 20, 30, 255]));
    let mut actual = base.clone();
    // Change pixels inside [2, 2, 4, 4] only.
    for y in 2..6 {
        for x in 2..6 {
            actual.put_pixel(x, y, image::Rgba([250, 250, 250, 255]));
        }
    }
    base.save(&base_path).unwrap();
    actual.save(&actual_path).unwrap();

    // Unmasked fails.
    assert!(
        crate::visual::run(vec![
            base_path.display().to_string(),
            actual_path.display().to_string(),
            "--format".into(),
            "text".into(),
        ])
        .is_err()
    );

    // Masked [2,2,4,4] passes, plus overlapping + empty + out-of-bounds diagnostics.
    let res = crate::visual::run(vec![
        base_path.display().to_string(),
        actual_path.display().to_string(),
        "--mask".into(),
        "rect:2,2,4,4".into(),
        "--mask".into(),
        "rect:4,4,2,2".into(),
        "--mask".into(),
        "rect:0,0,0,4".into(),
        "--mask".into(),
        "rect:40,40,4,4".into(),
        "--allow-missing-mask".into(),
        "--output".into(),
        report_path.display().to_string(),
        "--report-html".into(),
        html_path.display().to_string(),
        "--format".into(),
        "text".into(),
    ]);
    assert!(
        res.is_ok(),
        "expected masked visual comparison to pass: {res:?}"
    );
    assert!(
        html_path.is_file(),
        "masked visual comparison must write --report-html"
    );
    let html = std::fs::read_to_string(&html_path).unwrap();
    assert!(html.contains("<html"), "unexpected report HTML: {html}");
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(report["diff"]["changed_pixels"], 0);
    assert_eq!(report["diff"]["total_pixels"], 256);
    assert_eq!(report["masks"]["masked_pixels"], 16);
    assert_eq!(report["masks"]["compared_pixels"], 240);
    let diags = report["masks"]["diagnostics"].as_array().unwrap();
    assert!(
        diags
            .iter()
            .any(|d| d.as_str().unwrap().starts_with("overlapping:"))
    );
    assert!(
        diags
            .iter()
            .any(|d| d.as_str().unwrap().starts_with("empty:"))
    );
    assert!(
        diags
            .iter()
            .any(|d| d.as_str().unwrap().starts_with("out_of_bounds:"))
    );

    // Also verify selector mask via --ame.
    let ame_path = dir.join("clock.ame");
    std::fs::write(
        &ame_path,
        r#"
app VisualMaskProbe {
  window { title: "Visual mask probe" size: 16, 16 min_size: 16, 16 }
  view {
    Text("00:00:01:12")
  }
}
"#,
    )
    .unwrap();
    let sel_res = crate::visual::run(vec![
        base_path.display().to_string(),
        actual_path.display().to_string(),
        "--ame".into(),
        ame_path.display().to_string(),
        "--mask".into(),
        "00:00:01:12".into(),
        "--allow-missing-mask".into(),
        "--format".into(),
        "text".into(),
    ]);
    // Smoke check that selector resolution ran without error (even if text bounds didn't cover 2..6).
    assert!(sel_res.is_ok() || sel_res.unwrap_err().contains("changed pixels"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn visual_reports_changed_ratio_and_writes_diff_overlay_png() {
    let dir = std::env::temp_dir().join(format!("amec-visual-diff-overlay-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let base_path = dir.join("base.png");
    let actual_path = dir.join("actual.png");
    let report_path = dir.join("report.json");
    let overlay_path = dir.join("diff.png");

    let base = image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 40, 60, 255]));
    let mut actual = base.clone();
    actual.put_pixel(1, 2, image::Rgba([220, 40, 60, 255]));
    actual.put_pixel(3, 0, image::Rgba([20, 240, 60, 255]));
    base.save(&base_path).unwrap();
    actual.save(&actual_path).unwrap();

    let res = crate::visual::run(vec![
        base_path.display().to_string(),
        actual_path.display().to_string(),
        "--diff-image".into(),
        overlay_path.display().to_string(),
        "--output".into(),
        report_path.display().to_string(),
        "--format".into(),
        "text".into(),
    ]);
    assert!(
        res.is_err(),
        "changed pixels must fail under default exact policy"
    );

    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(report["diff"]["total_pixels"], 16);
    assert_eq!(report["diff"]["changed_pixels"], 2);
    let ratio = report["diff"]["changed_ratio"].as_f64().unwrap();
    assert!(
        (ratio - 0.125).abs() < 1e-9,
        "unexpected changed_ratio: {ratio}"
    );
    assert_eq!(report["diff"]["bbox"], json!([1, 0, 3, 3]));

    let overlay = image::open(&overlay_path).unwrap().to_rgba8();
    assert_eq!(overlay.dimensions(), (4, 4));
    assert_eq!(overlay.get_pixel(1, 2), &image::Rgba([255, 48, 48, 255]));
    assert_eq!(overlay.get_pixel(3, 0), &image::Rgba([255, 48, 48, 255]));
    assert_eq!(overlay.get_pixel(0, 0), &image::Rgba([10, 20, 30, 255]));

    let _ = std::fs::remove_dir_all(&dir);
}

fn png_ihdr_signature(width: u32, height: u32) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &byte in bytes {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut chunk = b"IHDR".to_vec();
    chunk.extend_from_slice(&ihdr);
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    png.extend_from_slice(&(ihdr.len() as u32).to_be_bytes());
    png.extend_from_slice(&chunk);
    png.extend_from_slice(&crc32(&chunk).to_be_bytes());
    png
}

#[test]
fn visual_decode_rejects_oversized_png_dimensions() {
    let dir = std::env::temp_dir().join(format!("amec_visual_limit_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("huge.png");
    std::fs::write(&path, png_ihdr_signature(20_000, 20_000)).unwrap();
    let error = visual::decode_rgba(&path)
        .err()
        .expect("oversized dimensions must be rejected before allocation");
    assert!(
        error.contains("limit") || error.contains("dimension") || error.contains("large"),
        "{error}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn visual_masked_comparison_fails_when_every_pixel_is_masked() {
    let dir = std::env::temp_dir().join(format!("amec-visual-all-masked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let base_path = dir.join("base.png");
    let actual_path = dir.join("actual.png");
    let report_path = dir.join("report.json");
    let base = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
    base.save(&base_path).unwrap();
    base.save(&actual_path).unwrap();

    let res = crate::visual::run(vec![
        base_path.display().to_string(),
        actual_path.display().to_string(),
        "--mask".into(),
        "rect:0,0,4,4".into(),
        "--output".into(),
        report_path.display().to_string(),
        "--format".into(),
        "text".into(),
    ]);
    let err = res.expect_err("fully masked comparison must not pass");
    assert!(err.contains("no pixels compared"), "{err}");
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(report["passed"], false);
    assert_eq!(report["status"], "FAIL");
    assert_eq!(report["diff"]["compared_pixels"], 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn visual_missing_selector_mask_fails_unless_allowed() {
    let dir = std::env::temp_dir().join(format!("amec-visual-missing-mask-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let base_path = dir.join("base.png");
    let actual_path = dir.join("actual.png");
    let ame_path = dir.join("app.ame");
    let base = image::RgbaImage::from_pixel(16, 16, image::Rgba([10, 20, 30, 255]));
    base.save(&base_path).unwrap();
    base.save(&actual_path).unwrap();
    std::fs::write(
        &ame_path,
        r#"
app MaskProbe {
  window { title: "Mask probe" size: 16, 16 min_size: 16, 16 }
  view {
    Text("Present")
  }
}
"#,
    )
    .unwrap();

    let res = crate::visual::run(vec![
        base_path.display().to_string(),
        actual_path.display().to_string(),
        "--ame".into(),
        ame_path.display().to_string(),
        "--mask".into(),
        "not present anywhere".into(),
        "--format".into(),
        "text".into(),
    ]);
    let err = res.expect_err("missing selector mask must fail closed");
    assert!(err.contains("mask resolution failed"), "{err}");
    assert!(err.contains("missing_target"), "{err}");

    let res = crate::visual::run(vec![
        base_path.display().to_string(),
        actual_path.display().to_string(),
        "--ame".into(),
        ame_path.display().to_string(),
        "--mask".into(),
        "not present anywhere".into(),
        "--allow-missing-mask".into(),
        "--format".into(),
        "text".into(),
    ]);
    assert!(
        res.is_ok(),
        "explicit --allow-missing-mask must opt out: {res:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn visual_case_size_and_digest_stay_pinned_to_baseline_on_height_mismatch() {
    let dir =
        std::env::temp_dir().join(format!("amec-visual-case-size-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let base_path = dir.join("base.png");
    let actual_path = dir.join("actual.png");
    let report_path = dir.join("report.json");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 40, 60, 255]))
        .save(&base_path)
        .unwrap();
    image::RgbaImage::from_pixel(4, 8, image::Rgba([20, 40, 60, 255]))
        .save(&actual_path)
        .unwrap();

    let res = crate::visual::run(vec![
        base_path.display().to_string(),
        actual_path.display().to_string(),
        "--case".into(),
        "hero".into(),
        "--theme".into(),
        "dark".into(),
        "--output".into(),
        report_path.display().to_string(),
    ]);
    assert!(res.is_err(), "height mismatch must fail");

    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    assert_eq!(report["case"]["size"], json!([4, 4]));
    let expected_digest = ame_ui::visual_regression::case_digest(
        &ame_ui::visual_regression::SnapshotCase::new(
            "hero".to_owned(),
            ame_ui::visual_regression::ImageSize::new(4, 4),
            "dark".to_owned(),
        ),
    )
    .to_hex();
    assert_eq!(report["case"]["digest"], json!(expected_digest));

    let _ = std::fs::remove_dir_all(&dir);
}
