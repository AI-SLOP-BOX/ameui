//! Headless GPU visual-regression snapshots for `Image` and `AssetImage`.
//!
//! Each case renders a deterministic 8x2 raster with four colored stripes into
//! a 40x40 frame, captures the real offscreen frame, compares it against the
//! committed PNG baseline under `tests/visual/images/` through the pure
//! `visual_regression` tolerance policy, and pins the rendered scene identity
//! (`snapshot_policy::capture_digest` + `visual_regression::case_digest`) in a
//! sidecar JSON next to the PNG. The cases additionally pin fit-specific pixel
//! geometry (letterboxing, center crop, stretch, rounded corners and tint
//! multiplication) so a broken fit cannot pass just because a baseline was
//! regenerated.
//!
//! Regenerate the baselines after an intentional rendering change:
//!
//! ```sh
//! UPDATE_VISUAL_BASELINES=1 cargo test --test image_visual_snapshots
//! ```

use std::{
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
    thread::sleep,
    time::Duration,
};

use ame_ui::{
    app::{App, Viewport},
    asset::{AssetData, AssetKey, AssetMime, AssetStore},
    snapshot_policy::{SceneItem, SceneItemKind, SceneParams, capture_digest},
    testing::{
        RenderedSnapshotVerification, UPDATE_VISUAL_BASELINES_ENV, UiTestHarness,
        verify_rendered_snapshot_png, visual_baselines_update_requested,
    },
    theme::Theme,
    view::{ImageFit, View},
    visual_regression::{ImageSize, SnapshotCase, Tolerance, case_digest, compare_snapshots_cpu},
};
use base64::Engine as _;
use image::RgbaImage;

const WIDTH: u32 = 40;
const HEIGHT: u32 = 40;
const BASELINE_DIR: &str = "tests/visual/images";
const TOLERANCE: Tolerance = Tolerance::new(2, 3, false);

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 200, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const YELLOW: [u8; 4] = [255, 220, 0, 255];

fn fixture_png() -> Vec<u8> {
    let stripes = [RED, RED, GREEN, GREEN, BLUE, BLUE, YELLOW, YELLOW];
    let image = RgbaImage::from_fn(8, 2, |x, _| image::Rgba(stripes[x as usize]));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("fixture PNG encodes");
    bytes.into_inner()
}

fn fixture_data_uri() -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(fixture_png())
    )
}

struct ImageApp {
    make_view: Box<dyn FnMut() -> View>,
    assets: AssetStore,
}

impl App for ImageApp {
    fn view(&mut self) -> View {
        (self.make_view)()
    }

    fn theme(&self) -> Theme {
        Theme::light()
    }

    fn full_bleed_layout(&self) -> bool {
        true
    }

    fn asset_store(&self) -> AssetStore {
        self.assets.clone()
    }
}

fn image_case(fit: ImageFit, radius: Option<f32>, tint: Option<&str>) -> View {
    let source = fixture_data_uri();
    let tint = tint.map(str::to_owned);
    View::Image {
        source,
        width: WIDTH,
        height: HEIGHT,
        fit,
        corner_radius: radius,
        tint,
    }
}

fn asset_view(fit: ImageFit) -> View {
    View::AssetImage {
        asset_id: "visual.stripes".to_owned(),
        revision: 1,
        width: WIDTH,
        height: HEIGHT,
        fit,
    }
}

fn image_harness(view: View, assets: AssetStore) -> UiTestHarness<ImageApp> {
    let make_view = move || view_for_render(&view);
    let mut harness = UiTestHarness::new(
        ImageApp {
            make_view: Box::new(make_view),
            assets,
        },
        Viewport {
            width: WIDTH,
            height: HEIGHT,
        },
    )
    .expect("harness");
    harness.set_transparent_background(true);
    harness
}

fn render_image_case(view: View) -> RgbaImage {
    let mut harness = image_harness(view, AssetStore::default());
    harness.capture_snapshot().expect("GPU snapshot")
}

fn view_for_render(view: &View) -> View {
    match view {
        View::Image {
            source,
            width,
            height,
            fit,
            corner_radius,
            tint,
        } => View::Image {
            source: source.clone(),
            width: *width,
            height: *height,
            fit: *fit,
            corner_radius: *corner_radius,
            tint: tint.clone(),
        },
        View::AssetImage {
            asset_id,
            revision,
            width,
            height,
            fit,
        } => View::AssetImage {
            asset_id: asset_id.clone(),
            revision: *revision,
            width: *width,
            height: *height,
            fit: *fit,
        },
        _ => unreachable!(),
    }
}

fn render_asset_case(fit: ImageFit) -> RgbaImage {
    let mut assets = AssetStore::default();
    let key = AssetKey::new("visual.stripes", 1).expect("asset key");
    assets.insert(
        key,
        Ok(AssetData::new(AssetMime::Png, Arc::<[u8]>::from(fixture_png())).expect("asset data")),
    );
    let mut harness = image_harness(asset_view(fit), assets.clone());
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        harness.invalidate_for_benchmark_frame();
        let snapshot = harness
            .capture_snapshot_with_assets(&assets)
            .expect("asset snapshot");
        // The async worker paints a placeholder first; once the real stripes
        // appear the frame is final.
        if has_stripe_palette(&snapshot) || std::time::Instant::now() >= deadline {
            return snapshot;
        }
        sleep(Duration::from_millis(10));
    }
}

fn has_stripe_palette(image: &RgbaImage) -> bool {
    image.pixels().any(|pixel| {
        let [r, g, b, a] = pixel.0;
        a > 200 && ((r > 180 && g < 90 && b < 90) || (b > 180 && r < 90 && g < 90))
    })
}

fn alpha_bounds(image: &RgbaImage) -> (u32, u32, u32, u32) {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, pixel) in image.enumerate_pixels() {
        if pixel.0[3] > 32 {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    assert!(
        min_x <= max_x && min_y <= max_y,
        "snapshot has no image pixels"
    );
    (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
}

fn sample(image: &RgbaImage, bounds: (u32, u32, u32, u32), fx: f32, fy: f32) -> [u8; 4] {
    let (left, top, width, height) = bounds;
    let x = left + ((width as f32 * fx) as u32).min(width - 1);
    let y = top + ((height as f32 * fy) as u32).min(height - 1);
    image.get_pixel(x, y).0
}

fn close(actual: [u8; 4], expected: [u8; 4], tolerance: u8) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(a, e)| a.abs_diff(e) <= tolerance)
}

/// Build the `snapshot_policy` scene description from the *actual* rendered
/// frame geometry and sampled color, so its 128-bit digest follows what was
/// painted rather than only the input view declaration.
fn rendered_scene_params(image: &RgbaImage) -> SceneParams {
    let bounds = alpha_bounds(image);
    let center = sample(image, bounds, 0.5, 0.5);
    let color = u32::from_be_bytes(center);
    SceneParams::new("light", image.width(), image.height(), 1.0).with_item(SceneItem::new(
        "image",
        SceneItemKind::Image,
        [
            bounds.0 as f32,
            bounds.1 as f32,
            bounds.2 as f32,
            bounds.3 as f32,
        ],
        color,
    ))
}

fn assert_case(name: &str, actual: &RgbaImage) -> RenderedSnapshotVerification {
    let baseline_path = PathBuf::from(BASELINE_DIR).join(format!("{name}.png"));
    let case = SnapshotCase::new(
        name,
        ImageSize::new(actual.width(), actual.height()),
        "light",
    );
    let scene = rendered_scene_params(actual);
    let verification = verify_rendered_snapshot_png(
        &case,
        &scene,
        actual,
        &baseline_path,
        &TOLERANCE,
        visual_baselines_update_requested(),
    )
    .unwrap_or_else(|error| panic!("{name}: {error}"));
    if !verification.updated {
        assert!(
            verification.passed(),
            "{name}: visual regression vs {} ({}); update with {}=1 cargo test --test image_visual_snapshots",
            baseline_path.display(),
            verification.diff.summary(),
            UPDATE_VISUAL_BASELINES_ENV
        );
        assert_eq!(verification.case_digest, case_digest(&case));
        assert_eq!(verification.scene_digest, capture_digest(&scene));
    }
    verification
}

const IMAGE_CASES: [(&str, ImageFit, Option<f32>, Option<&str>); 5] = [
    ("image-contain", ImageFit::Contain, None, None),
    ("image-cover", ImageFit::Cover, None, None),
    ("image-fill", ImageFit::Fill, None, None),
    ("image-radius", ImageFit::Fill, Some(12.0), None),
    ("image-tint", ImageFit::Fill, None, Some("#ff8000")),
];

#[test]
fn image_fit_radius_and_tint_match_baselines() {
    for (name, fit, radius, tint) in IMAGE_CASES {
        let snapshot = render_image_case(image_case(fit, radius, tint));
        match name {
            "image-contain" => {
                let bounds = alpha_bounds(&snapshot);
                assert!(
                    bounds.2 == WIDTH && bounds.3 < HEIGHT,
                    "contain must letterbox vertically: {bounds:?}"
                );
                assert!(
                    close(sample(&snapshot, bounds, 0.05, 0.5), RED, 12)
                        && close(sample(&snapshot, bounds, 0.95, 0.5), YELLOW, 12),
                    "contain must show every stripe"
                );
            }
            "image-cover" => {
                let bounds = alpha_bounds(&snapshot);
                assert_eq!((bounds.2, bounds.3), (WIDTH, HEIGHT));
                let left = sample(&snapshot, bounds, 0.1, 0.5);
                let right = sample(&snapshot, bounds, 0.9, 0.5);
                assert!(
                    left[1] > left[0] && left[1] > left[2],
                    "cover center crop's left half is green: {left:?}"
                );
                assert!(
                    right[2] > right[0] && right[2] > right[1],
                    "cover center crop's right half is blue: {right:?}"
                );
            }
            "image-fill" => {
                let bounds = alpha_bounds(&snapshot);
                assert_eq!((bounds.2, bounds.3), (WIDTH, HEIGHT));
                for (fx, expected) in [(0.05, RED), (0.30, GREEN), (0.55, BLUE), (0.80, YELLOW)] {
                    assert!(
                        close(sample(&snapshot, bounds, fx, 0.5), expected, 16),
                        "fill stripe at {fx} should be {expected:?}, got {:?}",
                        sample(&snapshot, bounds, fx, 0.5)
                    );
                }
            }
            "image-radius" => {
                let bounds = alpha_bounds(&snapshot);
                assert_eq!((bounds.2, bounds.3), (WIDTH, HEIGHT));
                assert_eq!(
                    sample(&snapshot, bounds, 0.0, 0.0)[3],
                    0,
                    "rounded corner must stay transparent"
                );
                assert!(sample(&snapshot, bounds, 0.5, 0.5)[3] > 200);
            }
            "image-tint" => {
                let bounds = alpha_bounds(&snapshot);
                assert_eq!((bounds.2, bounds.3), (WIDTH, HEIGHT));
                let left = sample(&snapshot, bounds, 0.05, 0.5);
                assert!(
                    left[0] > 200 && left[1] < 40 && left[2] < 40,
                    "tint multiplies red stripe: {left:?}"
                );
                let green_tinted = sample(&snapshot, bounds, 0.30, 0.5);
                assert!(
                    green_tinted[1] > 80 && green_tinted[1] < 160,
                    "tint halves the green stripe: {green_tinted:?}"
                );
            }
            _ => unreachable!(),
        }
        assert_case(name, &snapshot);
    }
}

#[test]
fn asset_image_fits_match_baselines() {
    for (name, fit) in [
        ("asset-contain", ImageFit::Contain),
        ("asset-cover", ImageFit::Cover),
        ("asset-fill", ImageFit::Fill),
    ] {
        let snapshot = render_asset_case(fit);
        let bounds = alpha_bounds(&snapshot);
        match fit {
            ImageFit::Contain => assert!(
                bounds.2 == WIDTH && bounds.3 < HEIGHT,
                "asset contain must letterbox vertically: {bounds:?}"
            ),
            _ => assert_eq!(
                (bounds.2, bounds.3),
                (WIDTH, HEIGHT),
                "asset {name} must fill the frame"
            ),
        }
        assert_case(name, &snapshot);
    }
}

#[test]
fn rendered_scene_digest_tracks_actual_geometry_and_color() {
    let contain = render_image_case(image_case(ImageFit::Contain, None, None));
    let fill = render_image_case(image_case(ImageFit::Fill, None, None));
    let contain_params = rendered_scene_params(&contain);
    let fill_params = rendered_scene_params(&fill);
    assert_ne!(
        capture_digest(&contain_params),
        capture_digest(&fill_params),
        "letterboxed and full-frame renders must not share a scene digest"
    );

    let tinted = render_image_case(image_case(ImageFit::Fill, None, Some("#ff8000")));
    let tinted_params = rendered_scene_params(&tinted);
    assert_ne!(
        fill_params.items[0].color, tinted_params.items[0].color,
        "sampled render color must change under tint"
    );
    assert_ne!(
        capture_digest(&fill_params),
        capture_digest(&tinted_params),
        "tinted render must not share the untinted scene digest"
    );
}

#[test]
fn rendered_frame_diff_uses_visual_regression_policy() {
    let baseline = render_image_case(image_case(ImageFit::Fill, None, None));
    let mut corrupted = baseline.clone();
    corrupted.put_pixel(20, 20, image::Rgba([0, 0, 0, 255]));

    let diff = compare_snapshots_cpu(
        baseline.as_raw(),
        corrupted.as_raw(),
        baseline.width(),
        &Tolerance::new(2, 0, false),
    );
    assert_eq!(diff.changed_pixels, 1);
    assert!(!diff.within(&Tolerance::new(2, 0, false)));
    assert!(diff.summary().contains("1 changed pixels"));

    // Identical rendered bytes pass the exact same policy cleanly.
    let clean = compare_snapshots_cpu(
        baseline.as_raw(),
        baseline.as_raw(),
        baseline.width(),
        &Tolerance::new(2, 0, false),
    );
    assert!(clean.is_clean());
    assert!(clean.within(&Tolerance::new(2, 0, false)));
}

#[test]
fn capture_snapshot_png_writes_real_offscreen_frame() {
    let mut harness = image_harness(
        image_case(ImageFit::Fill, None, None),
        AssetStore::default(),
    );
    let path =
        std::env::temp_dir().join(format!("ameui-image-snapshot-{}.png", std::process::id()));
    let captured = harness.capture_snapshot_png(&path).expect("PNG capture");
    assert_eq!((captured.width(), captured.height()), (WIDTH, HEIGHT));
    let decoded = image::open(&path).expect("written PNG opens").to_rgba8();
    assert_eq!(decoded.as_raw(), captured.as_raw());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn baseline_directory_is_inside_tests_visual() {
    assert_eq!(
        Path::new(BASELINE_DIR).components().next(),
        Some(std::path::Component::Normal("tests".as_ref()))
    );
}
