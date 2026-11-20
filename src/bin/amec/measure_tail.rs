use super::*;

pub(crate) fn measurement_output_path(
    path: &std::path::Path,
    viewport: ame_ui::app::Viewport,
    scale: f32,
    sample_ms: Option<u64>,
) -> PathBuf {
    PathBuf::from(
        path.to_string_lossy()
            .replace("{width}", &viewport.width.to_string())
            .replace("{height}", &viewport.height.to_string())
            .replace("{scale}", &scale.to_string())
            .replace("{time}", &sample_ms.unwrap_or_default().to_string()),
    )
}

pub(crate) fn expand_width_sweep(spec: &str) -> Result<Vec<u32>, String> {
    let parts: Vec<_> = spec.split(':').collect();
    let [minimum, maximum, step] = parts.as_slice() else {
        return Err("width sweep must be MIN:MAX:STEP".into());
    };
    let minimum = minimum
        .parse::<u32>()
        .map_err(|_| "invalid width sweep minimum")?;
    let maximum = maximum
        .parse::<u32>()
        .map_err(|_| "invalid width sweep maximum")?;
    let step = step
        .parse::<u32>()
        .map_err(|_| "invalid width sweep step")?;
    if minimum == 0 || maximum > 32768 || minimum > maximum || step == 0 {
        return Err("width sweep must satisfy 1 <= MIN <= MAX <= 32768 and STEP > 0".into());
    }

    let span = u64::from(maximum - minimum);
    let step = u64::from(step);
    let sample_count = span.div_ceil(step) + 1;
    if sample_count > 256 {
        return Err("width sweep may contain at most 256 viewport samples".into());
    }

    let mut widths = Vec::with_capacity(sample_count as usize);
    let mut current = u64::from(minimum);
    let maximum = u64::from(maximum);
    while current < maximum {
        widths.push(current as u32);
        current = (current + step).min(maximum);
    }
    widths.push(maximum as u32);
    Ok(widths)
}

pub(crate) fn viewport_within_minimum_size(
    viewport: ame_ui::app::Viewport,
    minimum: [f64; 2],
) -> bool {
    viewport.width as f64 >= minimum[0] && viewport.height as f64 >= minimum[1]
}

pub(super) use assertions::*;

#[allow(unused_imports)]
pub(super) use summary::summarize_measurement_output;
/// REQ-390: load every supported image in `dir` (png/jpg/jpeg/webp/gif/svg)
/// and register it under its file stem with revision 1 so `.ame` apps with
/// `AssetImage` widgets render real images in offscreen snapshots.
pub(crate) fn register_assets_dir(
    runtime: &mut ame_ui::lang::AmeRuntime,
    dir: &std::path::Path,
) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|error| {
        format!(
            "--assets `{}`: could not read directory: {error}",
            dir.display()
        )
    })?;
    let mut registered = 0usize;
    for entry in entries {
        let entry = entry.map_err(|error| format!("--assets read_dir entry: {error}"))?;
        let path = entry.path();
        let Some(stem) = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
        else {
            continue;
        };
        let Some(extension) = path
            .extension()
            .map(|extension| extension.to_string_lossy().into_owned())
        else {
            continue;
        };
        let mime = match extension.to_ascii_lowercase().as_str() {
            "png" => ame_ui::asset::AssetMime::Png,
            "jpg" | "jpeg" => ame_ui::asset::AssetMime::Jpeg,
            "webp" => ame_ui::asset::AssetMime::Webp,
            "gif" => ame_ui::asset::AssetMime::Gif,
            "svg" => ame_ui::asset::AssetMime::Svg,
            _ => continue,
        };
        let bytes = std::fs::read(&path).map_err(|error| {
            format!(
                "--assets `{}`: could not read file: {error}",
                path.display()
            )
        })?;
        if bytes.is_empty() {
            continue;
        }
        runtime
            .register_asset(
                stem,
                1,
                ame_ui::asset::AssetData::new(mime, bytes)
                    .map_err(|error| format!("--assets `{}`: {error}", path.display()))?,
            )
            .map_err(|error| error.to_string())?;
        registered += 1;
    }
    if registered == 0 {
        return Err(format!(
            "--assets `{}`: no supported images (png/jpg/jpeg/webp/svg) found",
            dir.display()
        ));
    }
    Ok(())
}
