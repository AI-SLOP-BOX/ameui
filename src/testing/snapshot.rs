use super::*;
use std::path::Path;

/// Compare two rendered UI snapshots. A channel threshold suppresses harmless
/// antialiasing noise; `max_changed_ratio` is applied by [`SnapshotDiff::matches`].
pub fn compare_snapshots(
    expected: &image::RgbaImage,
    actual: &image::RgbaImage,
    channel_threshold: u8,
) -> Result<SnapshotDiff, String> {
    if expected.dimensions() != actual.dimensions() {
        return Err(format!(
            "snapshot sizes differ: {:?} vs {:?}",
            expected.dimensions(),
            actual.dimensions()
        ));
    }
    let (width, height) = expected.dimensions();
    if width == 0 || height == 0 {
        return Err(format!(
            "snapshot dimensions must be positive: {width}x{height}"
        ));
    }
    let mut changed_pixels = 0u64;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0, 0);
    let mut heat = image::RgbaImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let a = expected.get_pixel(x, y).0;
            let b = actual.get_pixel(x, y).0;
            let delta = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
            if delta > channel_threshold {
                changed_pixels += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
            heat.put_pixel(
                x,
                y,
                image::Rgba([
                    delta,
                    delta.saturating_mul(2),
                    0,
                    if delta == 0 { 0 } else { 255 },
                ]),
            );
        }
    }
    let total_pixels = u64::from(width) * u64::from(height);
    Ok(SnapshotDiff {
        changed_pixels,
        total_pixels,
        changed_ratio: changed_pixels as f64 / total_pixels.max(1) as f64,
        bounds: (changed_pixels > 0).then(|| [min_x, min_y, max_x - min_x + 1, max_y - min_y + 1]),
        image: heat,
    })
}

/// Save a rendered UI frame as a PNG, creating its parent directory if needed.
/// This is shared by captured screenshots and approved visual-regression
/// baselines so all AmeUI tooling uses the same PNG output path. The encoded
/// file is written atomically so a crash or write failure cannot truncate an
/// existing baseline.
pub fn save_snapshot_png(
    snapshot: &image::RgbaImage,
    path: impl AsRef<Path>,
) -> Result<(), String> {
    use image::ImageEncoder as _;
    let path = path.as_ref();
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(
            snapshot.as_raw(),
            snapshot.width(),
            snapshot.height(),
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| format!("{}: {error}", path.display()))?;
    crate::atomic_file::atomic_write(path, &bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    let meta = std::fs::metadata(path).map_err(|error| {
        format!(
            "{}: snapshot file missing after save: {error}",
            path.display()
        )
    })?;
    if meta.len() == 0 {
        return Err(format!(
            "{}: snapshot file is empty after save",
            path.display()
        ));
    }
    Ok(())
}

impl SnapshotDiff {
    /// Whether the image is within the allowed changed-pixel fraction.
    pub fn matches(&self, max_changed_ratio: f64) -> bool {
        self.changed_ratio <= max_changed_ratio.clamp(0.0, 1.0)
    }
}

fn gpu_trace_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var("AME_TRACE_GPU")
            .map(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes" | "on"))
            .unwrap_or(false)
    })
}

fn trace_snap(msg: &str) {
    if !gpu_trace_enabled() {
        return;
    }
    use std::io::Write;
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "[ame:snap] {msg}");
    let _ = stderr.flush();
}

fn snapshot_row_layout(width: u32) -> Result<(u32, u32), UiTestError> {
    use vello::wgpu;
    let row_bytes = width
        .checked_mul(4)
        .ok_or_else(|| UiTestError::Render("GPU readback row size overflowed u32".into()))?;
    let padded = row_bytes
        .checked_next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        .ok_or_else(|| UiTestError::Render("GPU readback padded row size overflowed u32".into()))?;
    Ok((row_bytes, padded))
}

pub(crate) fn read_snapshot_texture(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<image::RgbaImage, UiTestError> {
    use vello::wgpu;
    let (row_bytes, padded) = snapshot_row_layout(width)?;
    trace_snap("before create_buffer");
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Ame UI snapshot readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Ame UI snapshot copy"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    trace_snap("before submit");
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    trace_snap("before map_async");
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    trace_snap("after map_async, before device.poll");
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| UiTestError::Render(error.to_string()))?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(30))
        .map_err(|error| UiTestError::Render(format!("GPU readback timed out: {error}")))?
        .map_err(|error| UiTestError::Render(error.to_string()))?;
    let mapped = slice
        .get_mapped_range()
        .map_err(|error| UiTestError::Render(error.to_string()))?;
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| UiTestError::Render("GPU readback dimensions overflowed usize".into()))?;
    let mut pixels = Vec::with_capacity(pixel_bytes);
    for y in 0..height as usize {
        let start = y
            .checked_mul(padded as usize)
            .ok_or_else(|| UiTestError::Render("GPU readback row offset overflowed".into()))?;
        let end = start
            .checked_add(row_bytes as usize)
            .ok_or_else(|| UiTestError::Render("GPU readback row end overflowed".into()))?;
        let row = mapped.get(start..end).ok_or_else(|| {
            UiTestError::Render("GPU readback buffer shorter than expected".into())
        })?;
        pixels.extend_from_slice(row);
    }
    drop(mapped);
    trace_snap("after get_mapped_range, unmapping");
    buffer.unmap();
    image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| UiTestError::Render("GPU readback returned an invalid image size".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_snapshots_rejects_empty_images() {
        let empty = image::RgbaImage::new(0, 0);
        let err =
            compare_snapshots(&empty, &empty, 0).expect_err("empty snapshots cannot be compared");
        assert!(err.contains("must be positive"), "{err}");
        let zero_width = image::RgbaImage::new(0, 4);
        assert!(compare_snapshots(&zero_width, &zero_width, 0).is_err());
        let zero_height = image::RgbaImage::new(4, 0);
        assert!(compare_snapshots(&zero_height, &zero_height, 0).is_err());
    }

    #[test]
    fn snapshot_row_layout_rejects_overflowing_widths() {
        assert_eq!(snapshot_row_layout(1).unwrap(), (4, 256));
        assert!(snapshot_row_layout(u32::MAX).is_err());
        assert!(snapshot_row_layout(u32::MAX / 2).is_err());
    }

    #[test]
    fn save_snapshot_png_replaces_existing_file_without_leaving_temps() {
        let dir =
            std::env::temp_dir().join(format!("ameui_snapshot_atomic_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("frame.png");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"previous baseline").unwrap();
        let snapshot = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        save_snapshot_png(&snapshot, &path).expect("snapshot saves");
        let decoded = image::open(&path).expect("saved PNG decodes");
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
        let entries: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert_eq!(entries.len(), 1, "leftover temp files: {entries:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
