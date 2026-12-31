//! Real offscreen-rendered PNG snapshot verification.
//!
//! The pure [`crate::visual_regression`] policy decides whether two RGBA frames
//! match within a tolerance, and [`crate::snapshot_policy`] folds a rendered
//! scene description into a stable 128-bit identity. This module is the glue
//! that applies both to a frame produced by the headless GPU harness and a PNG
//! baseline on disk: it writes/reads the PNG, compares decoded bytes through
//! `compare_snapshots_cpu`, and pins the case/scene digests in a sidecar JSON
//! next to the baseline. No pixels are synthesized here — every comparison is
//! against the actual rendered frame.

use std::fs;
use std::path::{Path, PathBuf};

use super::save_snapshot_png;
use crate::snapshot_policy::{SceneParams, SnapshotDigest, capture_digest};
use crate::visual_regression::{
    CaseDigest, SnapshotCase, Tolerance, VisualDiff, case_digest, compare_snapshots_cpu,
};

/// Environment variable that opts into rewriting the PNG baseline and its
/// identity sidecar after an intentional rendering change.
pub const UPDATE_VISUAL_BASELINES_ENV: &str = "UPDATE_VISUAL_BASELINES";

/// Sidecar path paired with a PNG baseline: `foo.png` -> `foo.json`.
pub fn snapshot_sidecar_path(baseline_path: &Path) -> PathBuf {
    baseline_path.with_extension("json")
}

/// Outcome of verifying one offscreen-rendered snapshot against its baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderedSnapshotVerification {
    pub baseline_path: PathBuf,
    pub tolerance: Tolerance,
    pub case_digest: CaseDigest,
    pub scene_digest: SnapshotDigest,
    pub diff: VisualDiff,
    /// True when the run rewrote the baseline instead of comparing it.
    pub updated: bool,
}

impl RenderedSnapshotVerification {
    /// The rendered frame is within the snapshot tolerance policy.
    pub fn passed(&self) -> bool {
        self.updated || self.diff.within(&self.tolerance)
    }
}

fn write_sidecar(
    path: &Path,
    case: &SnapshotCase,
    case_digest: CaseDigest,
    scene_digest: SnapshotDigest,
    rendered: &image::RgbaImage,
    tolerance: &Tolerance,
) -> Result<(), String> {
    let sidecar = serde_json::json!({
        "format": "ameui.rendered_snapshot.v1",
        "name": case.name,
        "theme": case.theme,
        "width": rendered.width(),
        "height": rendered.height(),
        "case_digest": case_digest.to_hex(),
        "scene_digest": scene_digest.to_hex(),
        "tolerance": {
            "per_channel": tolerance.per_channel,
            "max_changed_pixels": tolerance.max_changed_pixels,
            "ignore_alpha": tolerance.ignore_alpha,
        },
    });
    let json = serde_json::to_string_pretty(&sidecar).map_err(|error| error.to_string())?;
    fs::write(path, format!("{json}\n")).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_sidecar(
    path: &Path,
    case_digest: CaseDigest,
    scene_digest: SnapshotDigest,
) -> Result<(), String> {
    let text = fs::read_to_string(path).map_err(|error| {
        format!(
            "{}: missing snapshot identity sidecar ({error}); \
             regenerate with {UPDATE_VISUAL_BASELINES_ENV}=1",
            path.display()
        )
    })?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("{}: invalid snapshot sidecar: {error}", path.display()))?;
    let recorded_case = value
        .get("case_digest")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    let recorded_scene = value
        .get("scene_digest")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    if recorded_case != case_digest.to_hex() {
        return Err(format!(
            "{}: snapshot case digest changed (recorded {recorded_case}, rendered {}); \
             regenerate with {UPDATE_VISUAL_BASELINES_ENV}=1",
            path.display(),
            case_digest.to_hex()
        ));
    }
    if recorded_scene != scene_digest.to_hex() {
        return Err(format!(
            "{}: snapshot scene digest changed (recorded {recorded_scene}, rendered {}); \
             regenerate with {UPDATE_VISUAL_BASELINES_ENV}=1",
            path.display(),
            scene_digest.to_hex()
        ));
    }
    Ok(())
}

/// Verify one actual rendered frame against a PNG baseline using the
/// `visual_regression` tolerance policy and `snapshot_policy` identity.
///
/// * `case` is the baseline key (`name`, pixel size, theme).
/// * `scene` describes the rendered scene and feeds `capture_digest`.
/// * `rendered` must be the real offscreen frame, not a synthetic copy.
///
/// On a normal run the baseline PNG is decoded and compared byte-for-byte in
/// RGBA8 with `compare_snapshots_cpu`, and the sidecar digest is required to
/// match the current case/scene. With `update` true the PNG and sidecar are
/// rewritten instead, and a clean diff is returned.
pub fn verify_rendered_snapshot_png(
    case: &SnapshotCase,
    scene: &SceneParams,
    rendered: &image::RgbaImage,
    baseline_path: impl AsRef<Path>,
    tolerance: &Tolerance,
    update: bool,
) -> Result<RenderedSnapshotVerification, String> {
    let baseline_path = baseline_path.as_ref().to_path_buf();
    if rendered.width() != case.size.width || rendered.height() != case.size.height {
        return Err(format!(
            "{}: rendered frame is {}x{} but the snapshot case is {}x{}",
            case.name,
            rendered.width(),
            rendered.height(),
            case.size.width,
            case.size.height
        ));
    }
    let case_digest = case_digest(case);
    let scene_digest = capture_digest(scene);
    let sidecar_path = snapshot_sidecar_path(&baseline_path);

    if update {
        save_snapshot_png(rendered, &baseline_path)?;
        write_sidecar(
            &sidecar_path,
            case,
            case_digest,
            scene_digest,
            rendered,
            tolerance,
        )?;
        let diff = compare_snapshots_cpu(
            rendered.as_raw(),
            rendered.as_raw(),
            rendered.width(),
            tolerance,
        );
        return Ok(RenderedSnapshotVerification {
            baseline_path,
            tolerance: *tolerance,
            case_digest,
            scene_digest,
            diff,
            updated: true,
        });
    }

    read_sidecar(&sidecar_path, case_digest, scene_digest)?;
    let baseline = image::open(&baseline_path)
        .map_err(|error| {
            format!(
                "{}: {error}; regenerate with {UPDATE_VISUAL_BASELINES_ENV}=1",
                baseline_path.display()
            )
        })?
        .to_rgba8();
    if baseline.dimensions() != rendered.dimensions() {
        return Err(format!(
            "{}: baseline is {}x{} but rendered frame is {}x{}; regenerate with {UPDATE_VISUAL_BASELINES_ENV}=1",
            baseline_path.display(),
            baseline.width(),
            baseline.height(),
            rendered.width(),
            rendered.height()
        ));
    }
    let diff = compare_snapshots_cpu(
        baseline.as_raw(),
        rendered.as_raw(),
        rendered.width(),
        tolerance,
    );
    Ok(RenderedSnapshotVerification {
        baseline_path,
        tolerance: *tolerance,
        case_digest,
        scene_digest,
        diff,
        updated: false,
    })
}

/// True when the environment requests baseline regeneration.
pub fn visual_baselines_update_requested() -> bool {
    update_baselines_requested_from(std::env::var_os(UPDATE_VISUAL_BASELINES_ENV).as_deref())
}

fn update_baselines_requested_from(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(|raw| raw.to_str())
        .map(|raw| raw.trim())
        .is_some_and(|raw| {
            raw.eq_ignore_ascii_case("1") || raw.eq_ignore_ascii_case("true") || raw.eq_ignore_ascii_case("yes")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot_policy::SceneParams;
    use crate::visual_regression::{ImageSize, SnapshotCase, Tolerance};
    use std::ffi::OsStr;

    #[test]
    fn update_flag_parses_truthy_values_only() {
        for truthy in ["1", "true", "TRUE", "yes", " Yes "] {
            assert!(
                update_baselines_requested_from(Some(OsStr::new(truthy))),
                "{truthy} should enable baseline updates"
            );
        }
        for falsy in ["", "0", "false", "no", "off"] {
            assert!(
                !update_baselines_requested_from(Some(OsStr::new(falsy))),
                "{falsy:?} must not enable baseline updates"
            );
        }
        assert!(!update_baselines_requested_from(None));
    }

    #[test]
    fn mismatched_baseline_dimensions_are_rejected() {
        let dir = std::env::temp_dir().join(format!("ameui_snap_dim_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let baseline_path = dir.join("case.png");
        let case = SnapshotCase::new(
            "dim",
            ImageSize {
                width: 8,
                height: 8,
            },
            "light",
        );
        let scene = SceneParams::new("light", 8, 8, 1.0);
        let rendered = image::RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 30, 255]));
        verify_rendered_snapshot_png(
            &case,
            &scene,
            &rendered,
            &baseline_path,
            &Tolerance::exact(),
            true,
        )
        .expect("writes baseline");

        let smaller = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        save_snapshot_png(&smaller, &baseline_path).unwrap();
        let err = verify_rendered_snapshot_png(
            &case,
            &scene,
            &rendered,
            &baseline_path,
            &Tolerance::exact(),
            false,
        )
        .expect_err("dimension mismatch must fail");
        assert!(err.contains("4x4"), "{err}");
        assert!(err.contains("8x8"), "{err}");
        assert!(err.contains(UPDATE_VISUAL_BASELINES_ENV), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}
