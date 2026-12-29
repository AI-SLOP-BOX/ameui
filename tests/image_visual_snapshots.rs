//! Headless GPU visual-regression snapshots for `Image` and `AssetImage`.
//!
//! Each case renders a deterministic 8x2 raster with four colored stripes into
//! a 40x40 frame, captures the real offscreen frame, compares it against the
//! committed PNG baseline under `tests/visual/images/`, and additionally pins
//! fit-specific pixel geometry (letterboxing, center crop, stretch, rounded
//! corners and tint multiplication) so a broken fit cannot pass just because a
//! baseline was regenerated.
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
    testing::{UiTestHarness, compare_snapshots, save_snapshot_png},
    theme::Theme,
    view::{ImageFit, View},
};
use base64::Engine as _;
use image::RgbaImage;

const WIDTH: u32 = 40;
const HEIGHT: u32 = 40;
const BASELINE_DIR: &str = "tests/visual/images";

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

fn render_image_case(view: View) -> RgbaImage {
    let make_view = move || view_for_render(&view);
    let mut harness = UiTestHarness::new(
        ImageApp {
            make_view: Box::new(make_view),
            assets: AssetStore::default(),
        },
        Viewport {
            width: WIDTH,
            height: HEIGHT,
        },
    )
    .expect("harness");
    harness.set_transparent_background(true);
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
    let make_view = move || asset_view(fit);
    let mut harness = UiTestHarness::new(
        ImageApp {
            make_view: Box::new(make_view),
            assets: assets.clone(),
        },
        Viewport {
            width: WIDTH,
            height: HEIGHT,
        },
    )
    .expect("harness");
    harness.set_transparent_background(true);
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

fn assert_case(name: &str, actual: &RgbaImage) {
    let baseline_path = PathBuf::from(BASELINE_DIR).join(format!("{name}.png"));
    if std::env::var_os("UPDATE_VISUAL_BASELINES").is_some() {
        save_snapshot_png(actual, &baseline_path).expect("baseline save");
        return;
    }
    let baseline = image::open(&baseline_path)
        .unwrap_or_else(|error| panic!("{}: {error}", baseline_path.display()))
        .to_rgba8();
    let diff = compare_snapshots(&baseline, actual, 2).expect("same dimensions");
    assert!(
        diff.matches(0.002),
        "{name}: visual regression vs {} (changed_pixels={}, ratio={:.5}, bounds={:?}); \
         update with UPDATE_VISUAL_BASELINES=1 cargo test --test image_visual_snapshots",
        baseline_path.display(),
        diff.changed_pixels,
        diff.changed_ratio,
        diff.bounds
    );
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
fn baseline_directory_is_inside_tests_visual() {
    assert_eq!(
        Path::new(BASELINE_DIR).components().next(),
        Some(std::path::Component::Normal("tests".as_ref()))
    );
}
