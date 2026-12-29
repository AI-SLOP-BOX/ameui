//! Real rendered-pixel quality gate checks.
//!
//! A tiny UI is painted through the headless GPU harness and then measured
//! from the actual RGBA readback: WCAG contrast between the panel and accent
//! regions, the accent pixel budget, and the accent geometry on the 4 px
//! spacing grid. The same rendered frame is also compared through
//! `visual_regression` and fed into `quality_gate::QualityGate` so a visual
//! regression blocks the gate decision.

use ame_ui::{
    app::{App, Viewport},
    quality_gate::{
        BenchBaseline, BenchResult, CoverageBaseline, FuzzTargetRegistry, QualityGate,
        VisualSnapshotOutcome,
    },
    testing::UiTestHarness,
    view::View,
    visual_gate::{
        PASS_FLOOR, PixelRegion, SpacingScale, TypeHierarchy, measure_accent_budget,
        measure_region_contrast, score_measured_contrast,
    },
    visual_regression::{ImageSize, SnapshotCase, Tolerance, case_digest, compare_snapshots_cpu},
};

const WIDTH: u32 = 160;
const HEIGHT: u32 = 100;
const ACCENT: [u8; 3] = [0xff, 0x9b, 0x70];

struct PanelApp;

impl App for PanelApp {
    fn view(&mut self) -> View {
        // With 56 px padding the inner accent surface stays at 48x36
        // (10.8% of the frame, inside the 12% accent budget).
        card(
            vec![card(vec![], "#ff9b70", None, None, None)],
            "#101820",
            Some(56),
            Some(WIDTH),
            Some(HEIGHT),
        )
    }

    fn full_bleed_layout(&self) -> bool {
        true
    }
}

fn card(
    children: Vec<View>,
    background: &str,
    padding: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
) -> View {
    let card = View::CardStyled {
        children,
        padding,
        spacing: None,
        hover_color: None,
        hover_border_color: None,
        hover_duration_ms: None,
        hover_easing: None,
        hover_elevation: None,
        hover_strength: None,
        hover_scale: None,
        background_color: Some(background.to_owned()),
        border_color: None,
        radius: Some(0.0),
        corner_radii: None,
        border: Some(false),
        border_width: Some(0.0),
        corner_smoothing: None,
        shadows: None,
    };
    if width.is_some() || height.is_some() {
        card.frame(width, height)
    } else {
        card
    }
}

fn render_panel() -> image::RgbaImage {
    let mut harness = UiTestHarness::new(
        PanelApp,
        Viewport {
            width: WIDTH,
            height: HEIGHT,
        },
    )
    .expect("harness");
    harness.capture_snapshot().expect("real GPU frame")
}

fn matching_bounds(
    image: &image::RgbaImage,
    target: [u8; 3],
    delta: u8,
) -> Option<(u32, u32, u32, u32)> {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0, 0);
    let mut found = false;
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel.0[3] == 0 {
            continue;
        }
        if pixel.0[..3]
            .iter()
            .zip(target)
            .all(|(channel, value)| channel.abs_diff(value) <= delta)
        {
            found = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    found.then(|| (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
}

#[test]
fn rendered_frame_contrast_and_accent_pass_the_visual_gate() {
    let frame = render_panel();
    let (left, top, width, height) =
        matching_bounds(&frame, ACCENT, 8).expect("accent card painted visible pixels");
    assert_eq!(
        (left % 4, top % 4, width % 4, height % 4),
        (0, 0, 0, 0),
        "painted accent geometry must sit on the 4 px spacing grid: {:?}",
        (left, top, width, height)
    );

    let accent_region = PixelRegion::new(left + 2, top + 2, width - 4, height - 4);
    let panel_region = PixelRegion::new(2, 2, 8, 8);
    let contrast =
        measure_region_contrast(frame.as_raw(), WIDTH, HEIGHT, accent_region, panel_region)
            .expect("both rendered regions are visible");
    assert!(
        contrast >= 4.5,
        "accent vs panel rendered contrast too low: {contrast:.2}"
    );

    let budget = measure_accent_budget(frame.as_raw(), WIDTH, HEIGHT, ACCENT, 8);
    assert!(
        budget.is_restrained(),
        "accent budget exceeded: {:.3}",
        budget.fraction()
    );

    let scale = SpacingScale::with_samples(
        4.0,
        &[
            f64::from(left),
            f64::from(top),
            f64::from(width),
            f64::from(height),
        ],
    );
    let score = score_measured_contrast(&scale, &TypeHierarchy::shipped(), &budget, contrast);
    assert!(score.is_finite());
    assert!(
        score.passes(),
        "rendered visual score below pass floor {PASS_FLOOR}: {score:?}"
    );
    assert_eq!(score.contrast, 1.0);
    assert_eq!(score.accent, 1.0);
    assert_eq!(score.spacing, 1.0);
}

#[test]
fn low_contrast_rendered_pixels_fail_the_visual_gate() {
    // 8x8 flat mid-grey frame: foreground and background are identical, so the
    // measured contrast is 1.0 and the gate must fail closed.
    let mut rgba = vec![128_u8; 8 * 8 * 4];
    for pixel in rgba.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    let contrast = measure_region_contrast(
        &rgba,
        8,
        8,
        PixelRegion::new(0, 0, 4, 4),
        PixelRegion::new(4, 4, 4, 4),
    )
    .expect("visible flat regions");
    assert_eq!(contrast, 1.0);
    let budget = measure_accent_budget(&rgba, 8, 8, [128, 128, 128], 0);
    let score = score_measured_contrast(
        &SpacingScale::default_grid(),
        &TypeHierarchy::shipped(),
        &budget,
        contrast,
    );
    assert_eq!(score.contrast, 0.0);
    assert!(!score.passes());
    assert!(score.total < PASS_FLOOR);
}

#[test]
fn quality_gate_blocks_on_rendered_snapshot_regression() {
    let frame = render_panel();
    let case = SnapshotCase::new("panel", ImageSize::new(WIDTH, HEIGHT), "light");
    let tolerance = Tolerance::new(2, 0, false);
    let baseline = frame.as_raw().clone();

    let gate = QualityGate::new(
        FuzzTargetRegistry::known_targets(),
        CoverageBaseline::new(80.0, 2.0),
        vec![BenchBaseline::new("render_frame", 1_000, 0.10).expect("valid baseline")],
    );
    let benches = vec![BenchResult::new("render_frame", 1_050).expect("valid bench")];

    let clean_diff = compare_snapshots_cpu(&baseline, frame.as_raw(), WIDTH, &tolerance);
    let clean = VisualSnapshotOutcome::new("panel", case_digest(&case), tolerance, clean_diff);
    let clean_decision = gate.evaluate_with_visuals(80.0, &benches, &[clean]);
    assert!(
        clean_decision.passed(),
        "clean frame must pass: {clean_decision:?}"
    );
    assert_eq!(clean_decision.visuals().len(), 1);
    assert!(clean_decision.visuals()[0].passed);
    let serialized = serde_json::to_value(&clean_decision).expect("decision serializes");
    assert_eq!(serialized["visuals"][0]["name"], "panel");
    assert_eq!(serialized["visuals"][0]["passed"], true);

    let mut broken = frame.clone();
    broken.put_pixel(23, 23, image::Rgba([255, 255, 255, 255]));
    let broken_diff = compare_snapshots_cpu(&baseline, broken.as_raw(), WIDTH, &tolerance);
    assert_eq!(broken_diff.changed_pixels, 1);
    let regression =
        VisualSnapshotOutcome::new("panel", case_digest(&case), tolerance, broken_diff);
    let failed_decision = gate.evaluate_with_visuals(80.0, &benches, &[regression]);
    assert!(!failed_decision.passed());
    assert!(!failed_decision.visuals()[0].passed);
    assert!(
        failed_decision
            .blockers()
            .iter()
            .any(|blocker| blocker.contains("visual snapshot `panel`")),
        "blockers: {:?}",
        failed_decision.blockers()
    );
}
