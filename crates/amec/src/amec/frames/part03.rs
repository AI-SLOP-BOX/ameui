use super::*;

pub(crate) const NON_RAW_EXTENSIONS: &[&str] = &[
    "json", "md", "txt", "toml", "yaml", "yml", "log", "csv", "png", "jpg", "jpeg", "gif", "webp",
];

pub(crate) fn is_hidden_entry(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}

const MAX_STDIN_FRAMES: usize = 10_000;

/// Lazily split an RGBA8 byte stream into fixed-size raw frames.
pub(crate) struct RawFrameReader<R: std::io::Read> {
    reader: R,
    width: u32,
    height: u32,
    frame_bytes: usize,
    index: usize,
    finished: bool,
}

impl<R: std::io::Read> RawFrameReader<R> {
    pub(crate) fn new(reader: R, width: u32, height: u32) -> Result<Self, String> {
        let frame_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| format!("--raw dimensions {width}x{height} overflow usize"))?;
        Ok(Self {
            reader,
            width,
            height,
            frame_bytes,
            index: 0,
            finished: false,
        })
    }

    fn next_frame_io(&mut self) -> Result<Option<Result<LoadedFrame, String>>, String> {
        if self.finished {
            return Ok(None);
        }
        if self.index >= MAX_STDIN_FRAMES {
            return Err(format!(
                "stdin raw stream exceeded the {MAX_STDIN_FRAMES}-frame limit"
            ));
        }
        let mut buffer = vec![0u8; self.frame_bytes];
        let mut filled = 0usize;
        while filled < self.frame_bytes {
            match self.reader.read(&mut buffer[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(format!("stdin: {error}")),
            }
        }
        if filled == 0 {
            self.finished = true;
            return Ok(None);
        }
        if filled < self.frame_bytes {
            self.finished = true;
            return Ok(Some(Err(format!(
                "stdin: truncated raw frame at index {}: {} bytes, expected {} for {}x{}",
                self.index, filled, self.frame_bytes, self.width, self.height
            ))));
        }
        buffer.truncate(filled);
        let frame = LoadedFrame {
            file: format!("stdin[{:04}]", self.index),
            width: self.width,
            height: self.height,
            rgba: buffer,
        };
        self.index += 1;
        Ok(Some(Ok(frame)))
    }
}

impl<R: std::io::Read> Iterator for RawFrameReader<R> {
    type Item = Result<LoadedFrame, String>;

    fn next(&mut self) -> Option<Self::Item> {
        match self.next_frame_io() {
            Ok(Some(frame)) => Some(frame),
            Ok(None) => None,
            Err(error) => {
                self.finished = true;
                Some(Err(error))
            }
        }
    }
}

pub(crate) fn frame_paths(args: &FramesArgs) -> Result<Vec<PathBuf>, String> {
    if args.target == Path::new("-") {
        if args.raw_size.is_none() {
            return Err("`-` reads raw RGBA8 frames from stdin and requires `--raw WxH`".into());
        }
        return Ok(vec![PathBuf::from("-")]);
    }
    let mut paths: Vec<PathBuf> = Vec::new();
    let metadata = fs::metadata(&args.target)
        .map_err(|error| format!("{}: {error}", args.target.display()))?;
    if metadata.is_file() {
        paths.push(args.target.clone());
    } else if metadata.is_dir() {
        let mut entries: Vec<PathBuf> = Vec::new();
        for entry in fs::read_dir(&args.target)
            .map_err(|error| format!("{}: {error}", args.target.display()))?
        {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if !entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_file()
            {
                continue;
            }
            if is_hidden_entry(&path) {
                continue;
            }
            let extension = path.extension().and_then(|ext| ext.to_str());
            if args.raw_size.is_some() {
                let is_non_raw = extension.is_some_and(|ext| {
                    NON_RAW_EXTENSIONS
                        .iter()
                        .any(|known| ext.eq_ignore_ascii_case(known))
                });
                if !is_non_raw {
                    entries.push(path);
                }
            } else if extension.is_some_and(|ext| ext.eq_ignore_ascii_case("png")) {
                entries.push(path);
            }
        }
        paths = entries;
        paths.sort();
    } else {
        return Err(format!(
            "{}: not a frame file or directory",
            args.target.display()
        ));
    }
    if paths.is_empty() {
        return Err(format!("no frame files found in {}", args.target.display()));
    }
    Ok(paths)
}

pub(crate) fn load_frame(args: &FramesArgs, path: &Path) -> Result<LoadedFrame, String> {
    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let (width, height, rgba) = if let Some((width, height)) = args.raw_size {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| format!("--raw dimensions {width}x{height} overflow usize"))?;
        let metadata =
            fs::metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
        if metadata.len() != expected as u64 {
            return Err(format!(
                "{}: raw RGBA8 buffer is {} bytes, expected {expected} for {width}x{height}",
                path.display(),
                metadata.len()
            ));
        }
        let bytes = ame_ui::atomic_file::read_file_bounded(path, expected)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if bytes.len() != expected {
            return Err(format!(
                "{}: raw RGBA8 buffer is {} bytes, expected {expected} for {width}x{height}",
                path.display(),
                bytes.len()
            ));
        }
        (width, height, bytes)
    } else {
        crate::visual::decode_rgba_sized(path)?
    };
    Ok(LoadedFrame {
        file,
        width,
        height,
        rgba,
    })
}

/// A loaded frame buffer plus its file label and dimensions.
#[derive(Clone, Debug)]
pub(crate) struct LoadedFrame {
    pub(crate) file: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) rgba: Vec<u8>,
}

/// One frame's metrics plus its relation to the previous frame.
pub(crate) struct FrameRecord {
    pub(crate) file: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) metrics: FrameMetrics,
    pub(crate) diff_prev: Option<DiffMetrics>,
    pub(crate) static_pair: bool,
    pub(crate) black: bool,
}

/// Analyze every frame and the consecutive-frame diffs, streaming frames one
/// at a time so only the previous frame's buffer stays resident.
pub(crate) fn analyze_sequence<I>(args: &FramesArgs, frames: I) -> Result<Vec<FrameRecord>, String>
where
    I: IntoIterator<Item = Result<LoadedFrame, String>>,
{
    let mut records = Vec::new();
    let mut prev: Option<LoadedFrame> = None;
    let mut first: Option<(String, u32, u32)> = None;
    for loaded in frames {
        let frame = loaded?;
        match &first {
            None => first = Some((frame.file.clone(), frame.width, frame.height)),
            Some((first_file, first_width, first_height)) => {
                if frame.width != *first_width || frame.height != *first_height {
                    return Err(format!(
                        "{}: frame is {}x{}, but {first_file} is {first_width}x{first_height}",
                        frame.file, frame.width, frame.height
                    ));
                }
            }
        }
        let metrics = analyze_frame(&frame.rgba, frame.width, frame.height, args)
            .map_err(|error| format!("{}: {error}", frame.file))?;
        let diff_prev = prev
            .as_ref()
            .map(|previous| compare_frames(&previous.rgba, &frame.rgba, frame.width, frame.height));
        let static_pair = diff_prev
            .as_ref()
            .is_some_and(|diff| diff.changed_pixels == 0);
        let black = metrics.mean_luma < args.black_frame_luma;
        records.push(FrameRecord {
            file: frame.file.clone(),
            width: frame.width,
            height: frame.height,
            metrics,
            diff_prev,
            static_pair,
            black,
        });
        prev = Some(frame);
    }
    if records.is_empty() {
        return Err("no frames to analyze".to_owned());
    }
    Ok(records)
}

pub(crate) fn max_flicker_value(records: &[FrameRecord]) -> Option<f64> {
    records
        .iter()
        .filter_map(|record| record.diff_prev.as_ref())
        .map(|diff| diff.mean_abs_diff)
        .fold(None, |acc: Option<f64>, value| {
            Some(acc.map_or(value, |existing| existing.max(value)))
        })
}

/// Collect every caller threshold violation as a human-readable line.
pub(crate) fn gate_failures(args: &FramesArgs, records: &[FrameRecord]) -> Vec<String> {
    let mut failures = Vec::new();
    for record in records {
        let metrics = &record.metrics;
        if let Some(min) = args.min_mean_luma
            && metrics.mean_luma < min
        {
            failures.push(format!(
                "{}: mean_luma {:.3} < --min-mean-luma {min}",
                record.file, metrics.mean_luma
            ));
        }
        if let Some(max) = args.max_mean_luma
            && metrics.mean_luma > max
        {
            failures.push(format!(
                "{}: mean_luma {:.3} > --max-mean-luma {max}",
                record.file, metrics.mean_luma
            ));
        }
        if let Some(min) = args.min_max_luma
            && metrics.max_luma < min
        {
            failures.push(format!(
                "{}: max_luma {:.3} < --min-max-luma {min}",
                record.file, metrics.max_luma
            ));
        }
        if let Some(max) = args.max_clipped_white_ratio
            && metrics.clipped_white_ratio > max
        {
            failures.push(format!(
                "{}: clipped_white_ratio {:.4} > --max-clipped-white-ratio {max}",
                record.file, metrics.clipped_white_ratio
            ));
        }
        if let Some(max) = args.max_clipped_black_ratio
            && metrics.clipped_black_ratio > max
        {
            failures.push(format!(
                "{}: clipped_black_ratio {:.4} > --max-clipped-black-ratio {max}",
                record.file, metrics.clipped_black_ratio
            ));
        }
        if let Some(max) = args.max_single_color_ratio
            && metrics.dominant_ratio > max
        {
            failures.push(format!(
                "{}: single_color_ratio {:.4} > --max-single-color-ratio {max}",
                record.file, metrics.dominant_ratio
            ));
        }
        if let Some(diff) = &record.diff_prev {
            if let Some(max) = args.max_flicker
                && diff.mean_abs_diff > max
            {
                failures.push(format!(
                    "{}: diff_prev {:.3} > --max-flicker {max}",
                    record.file, diff.mean_abs_diff
                ));
            }
        }
        for (spec, region) in args.regions.iter().zip(&metrics.regions) {
            if let Some(min) = args.min_region_luma
                && region.mean_luma < min
            {
                failures.push(format!(
                    "{}: region `{}` mean_luma {:.3} < --min-region-luma {min}",
                    record.file, spec.name, region.mean_luma
                ));
            }
            if let Some(max) = args.max_region_luma
                && region.mean_luma > max
            {
                failures.push(format!(
                    "{}: region `{}` mean_luma {:.3} > --max-region-luma {max}",
                    record.file, spec.name, region.mean_luma
                ));
            }
            if let Some(max) = args.max_region_single_color_ratio
                && region.dominant_ratio > max
            {
                failures.push(format!(
                    "{}: region `{}` single_color_ratio {:.4} > --max-region-single-color-ratio {max}",
                    record.file, spec.name, region.dominant_ratio
                ));
            }
            if let Some(gate) = args
                .min_region_contrasts
                .iter()
                .find(|gate| gate.name == spec.name)
                && region.contrast < gate.min_contrast
            {
                failures.push(format!(
                    "{}: region `{}` contrast {:.3} < --min-region-contrast {:.3}",
                    record.file, spec.name, region.contrast, gate.min_contrast
                ));
            }
            if let Some(gate) = args
                .max_region_color_distances
                .iter()
                .find(|gate| gate.name == spec.name)
                && let Some(distance) = region.color_distance
                && distance > gate.max_distance
            {
                failures.push(format!(
                    "{}: region `{}` color_distance {:.3} > --max-region-color-distance {:.3}",
                    record.file, spec.name, distance, gate.max_distance
                ));
            }
        }
        for (spec, actual) in args.assert_pixels.iter().zip(&metrics.pixel_values) {
            let within = (0..3).all(|lane| actual[lane].abs_diff(spec.rgb[lane]) <= spec.tolerance);
            if !within {
                failures.push(format!(
                    "{}: pixel ({},{}) = {:?}, expected {:?} ±{}",
                    record.file, spec.x, spec.y, actual, spec.rgb, spec.tolerance
                ));
            }
        }
        for gate in &args.region_centroids {
            let Some(index) = args.regions.iter().position(|spec| spec.name == gate.name) else {
                failures.push(format!(
                    "{}: --assert-region-centroid references unknown region `{}`",
                    record.file, gate.name
                ));
                continue;
            };
            match metrics.regions[index].centroid {
                None => failures.push(format!(
                    "{}: region `{}` has no bright pixels for --assert-region-centroid",
                    record.file, gate.name
                )),
                Some([cx, cy]) => {
                    let distance = (cx - gate.x).hypot(cy - gate.y);
                    if distance > gate.radius {
                        failures.push(format!(
                            "{}: region `{}` centroid ({cx:.2},{cy:.2}) is {distance:.2}px from ({:.2},{:.2}) > ±{:.2} (--assert-region-centroid)",
                            record.file, gate.name, gate.x, gate.y, gate.radius
                        ));
                    }
                }
            }
        }
    }
    let static_pairs = records.iter().filter(|record| record.static_pair).count();
    if let Some(max) = args.max_static_frames
        && static_pairs > max
    {
        failures.push(format!(
            "{static_pairs} identical consecutive frame pairs exceed --max-static-frames {max}"
        ));
    }
    if let Some(min) = args.min_motion {
        match max_flicker_value(records) {
            None => failures.push(format!(
                "--min-motion {min} requires at least two frames to measure motion"
            )),
            Some(max_diff) if max_diff < min => failures.push(format!(
                "max consecutive diff {max_diff:.3} < --min-motion {min} (sequence is static)"
            )),
            Some(_) => {}
        }
    }
    let black_frames: Vec<&str> = records
        .iter()
        .filter(|record| record.black)
        .map(|record| record.file.as_str())
        .collect();
    if let Some(max) = args.max_black_frames
        && black_frames.len() > max
    {
        failures.push(format!(
            "{} black frame(s) ({}) exceed --max-black-frames {max}",
            black_frames.len(),
            black_frames.join(", ")
        ));
    }
    failures
}

pub(crate) fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

pub(crate) fn round3(value: f64) -> f64 {
    (value * 1_000.0).round() / 1_000.0
}
