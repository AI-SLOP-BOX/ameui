//! Shared bounded I/O, image decoding, and private temp-dir helpers for `amec`.
//!
//! Production code in `src/bin/amec/` must route file reads, image decodes,
//! and temporary directory creation through these helpers so that every call
//! site shares the same size limits and private-permission guarantees.

use std::path::{Path, PathBuf};

/// Maximum size of `.ame` source and text documents consumed by the CLI.
pub(crate) const MAX_TEXT_BYTES: usize = 8 * 1024 * 1024;
/// Largest accepted decoded image dimension on either axis.
pub(crate) const MAX_IMAGE_DIMENSION: u32 = 8192;
/// Largest accepted decoded image pixel count.
pub(crate) const MAX_IMAGE_PIXELS: u64 = 16 * 1024 * 1024;

/// Removes its directory when dropped.
pub(crate) struct TempDirGuard(Option<PathBuf>);

impl TempDirGuard {
    pub(crate) fn path(&self) -> Option<&Path> {
        self.0.as_deref()
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Some(dir) = self.0.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Reads a regular file up to `limit` bytes, rejecting symlinks and
/// directories before allocating.
pub(crate) fn read_bytes_bounded(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    ame_ui::atomic_file::read_file_bounded(path, limit)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Reads a UTF-8 text file up to `limit` bytes.
pub(crate) fn read_text_bounded(path: &Path, limit: usize) -> Result<String, String> {
    let bytes = read_bytes_bounded(path, limit)?;
    String::from_utf8(bytes).map_err(|error| format!("{}: {error}", path.display()))
}

/// Opens and decodes an image with dimension and allocation limits applied.
pub(crate) fn open_image_bounded(path: &Path) -> Result<image::DynamicImage, String> {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(MAX_IMAGE_PIXELS.saturating_mul(8));
    let mut reader = image::ImageReader::open(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .with_guessed_format()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    reader.limits(limits);
    reader
        .decode()
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Decodes an image into a tightly packed RGBA8 buffer with bounded limits.
pub(crate) fn decode_rgba_bounded(path: &Path) -> Result<image::RgbaImage, String> {
    Ok(open_image_bounded(path)?.to_rgba8())
}

/// Creates a private uniquely-named temporary directory under the system temp
/// directory and returns a guard that cleans it up on drop.
pub(crate) fn create_private_temp_dir(prefix: &str) -> Result<TempDirGuard, String> {
    ame_ui::atomic_file::create_private_temp_dir(&std::env::temp_dir(), prefix)
        .map(|dir| TempDirGuard(Some(dir)))
        .map_err(|error| format!("failed to create temporary directory: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_text_bounded_rejects_files_over_limit() {
        let guard = create_private_temp_dir("amec-io-guard-test-").unwrap();
        let path = guard.path().unwrap().join("oversize.txt");
        std::fs::write(&path, "0123456789").unwrap();
        assert_eq!(read_text_bounded(&path, 10).unwrap(), "0123456789");
        assert!(read_text_bounded(&path, 9).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn create_private_temp_dir_is_owner_only_and_cleaned_up() {
        use std::os::unix::fs::PermissionsExt;
        let dir = create_private_temp_dir("amec-io-guard-perm-").unwrap();
        let path = dir.path().unwrap().to_path_buf();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        drop(dir);
        assert!(!path.exists());
    }
}
