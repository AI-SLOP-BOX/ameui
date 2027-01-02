//! Saving images and videos to the OS photo library / gallery (#2619).
//!
//! On mobile the host bridge maps to `PHPhotoLibrary` (iOS) or `MediaStore`
//! (Android). On desktop, [`DesktopGallerySaveBackend`] writes into the
//! standard pictures/videos directory with collision-free names. The
//! platform default when no host bridge is registered is
//! [`NoopGallerySaveBackend`], which reports [`GallerySaveError::Unsupported`].

use std::path::{Path, PathBuf};

/// Maximum payload size accepted for a gallery save (128 MiB).
pub const MAX_GALLERY_MEDIA_BYTES: usize = 128 * 1024 * 1024;

/// Media kind being saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GalleryMediaKind {
    Image,
    Video,
}

impl GalleryMediaKind {
    /// File extension used when the caller does not supply a filename.
    #[must_use]
    pub const fn default_extension(self) -> &'static str {
        match self {
            Self::Image => "png",
            Self::Video => "mp4",
        }
    }
}

/// Source bytes for a gallery save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GalleryMediaSource {
    Bytes(Vec<u8>),
    FilePath(PathBuf),
}

/// A request to save media into the gallery / photo library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GallerySaveRequest {
    pub kind: GalleryMediaKind,
    pub source: GalleryMediaSource,
    /// Optional album name (must be a plain name without path separators).
    pub album: Option<String>,
    /// Optional desired file name without extension or with one.
    pub filename: Option<String>,
}

impl GallerySaveRequest {
    /// Builds a save request from in-memory bytes.
    #[must_use]
    pub fn from_bytes(kind: GalleryMediaKind, bytes: Vec<u8>) -> Self {
        Self {
            kind,
            source: GalleryMediaSource::Bytes(bytes),
            album: None,
            filename: None,
        }
    }

    /// Builds a save request from an existing file.
    #[must_use]
    pub fn from_path(kind: GalleryMediaKind, path: impl Into<PathBuf>) -> Self {
        Self {
            kind,
            source: GalleryMediaSource::FilePath(path.into()),
            album: None,
            filename: None,
        }
    }

    /// Sets the album name.
    #[must_use]
    pub fn with_album(mut self, album: impl Into<String>) -> Self {
        self.album = Some(album.into());
        self
    }

    /// Sets the desired file name.
    #[must_use]
    pub fn with_filename(mut self, filename: impl Into<String>) -> Self {
        self.filename = Some(filename.into());
        self
    }

    /// Validates the request before it reaches a platform backend.
    pub fn validate(&self) -> Result<(), GallerySaveError> {
        if let Some(album) = &self.album {
            validate_gallery_name(album)?;
        }
        if let Some(filename) = &self.filename {
            validate_gallery_name(filename)?;
        }
        match &self.source {
            GalleryMediaSource::Bytes(bytes) => {
                if bytes.is_empty() {
                    return Err(GallerySaveError::InvalidRequest(
                        "media payload must not be empty".to_string(),
                    ));
                }
                if bytes.len() > MAX_GALLERY_MEDIA_BYTES {
                    return Err(GallerySaveError::InvalidRequest(
                        "media payload exceeds size limit".to_string(),
                    ));
                }
            }
            GalleryMediaSource::FilePath(path) => {
                if path.as_os_str().is_empty() {
                    return Err(GallerySaveError::InvalidRequest(
                        "file path must not be empty".to_string(),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Rejects empty names, path separators, traversal segments, and control chars.
pub fn validate_gallery_name(name: &str) -> Result<(), GallerySaveError> {
    if name.trim().is_empty() || name.len() > 128 {
        return Err(GallerySaveError::InvalidRequest(
            "name must be 1..=128 characters".to_string(),
        ));
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") || name.contains('\0') {
        return Err(GallerySaveError::InvalidRequest(
            "name must not contain path separators or traversal".to_string(),
        ));
    }
    if name.trim() == "." {
        return Err(GallerySaveError::InvalidRequest(
            "name must not be a directory reference".to_string(),
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(GallerySaveError::InvalidRequest(
            "name must not contain control characters".to_string(),
        ));
    }
    Ok(())
}

/// Result of a successful gallery save.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedGalleryMedia {
    /// Platform asset identifier or absolute path on disk.
    pub location: String,
    pub kind: GalleryMediaKind,
}

/// Errors returned by gallery save backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GallerySaveError {
    Unsupported,
    PermissionDenied,
    InvalidRequest(String),
    Io(String),
    Backend(String),
}

impl std::fmt::Display for GallerySaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("gallery save is unsupported on this host"),
            Self::PermissionDenied => f.write_str("photo library permission was denied"),
            Self::InvalidRequest(reason) => write!(f, "invalid gallery save request: {reason}"),
            Self::Io(reason) => write!(f, "gallery save I/O error: {reason}"),
            Self::Backend(reason) => write!(f, "gallery backend error: {reason}"),
        }
    }
}

impl std::error::Error for GallerySaveError {}

/// Backend contract for saving media to the gallery.
pub trait GallerySaveBackend: Send + Sync {
    /// Saves the media described by `request`.
    fn save(&self, request: &GallerySaveRequest) -> Result<SavedGalleryMedia, GallerySaveError>;
    /// Requests the platform photo-write permission if not already granted.
    fn request_permission(&self) -> Result<bool, GallerySaveError>;
}

/// Default backend used when no platform adapter is registered.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopGallerySaveBackend;

impl GallerySaveBackend for NoopGallerySaveBackend {
    fn save(&self, request: &GallerySaveRequest) -> Result<SavedGalleryMedia, GallerySaveError> {
        request.validate()?;
        Err(GallerySaveError::Unsupported)
    }

    fn request_permission(&self) -> Result<bool, GallerySaveError> {
        Err(GallerySaveError::Unsupported)
    }
}

/// Desktop fallback that writes into the standard pictures/videos directory
/// (configurable for tests) and avoids overwriting existing files by adding a
/// numeric suffix.
#[derive(Clone, Debug)]
pub struct DesktopGallerySaveBackend {
    pictures_dir: PathBuf,
    videos_dir: PathBuf,
}

impl DesktopGallerySaveBackend {
    #[must_use]
    pub fn new(pictures_dir: impl Into<PathBuf>, videos_dir: impl Into<PathBuf>) -> Self {
        Self {
            pictures_dir: pictures_dir.into(),
            videos_dir: videos_dir.into(),
        }
    }

    fn target_dir(&self, kind: GalleryMediaKind, album: Option<&str>) -> PathBuf {
        let base = match kind {
            GalleryMediaKind::Image => &self.pictures_dir,
            GalleryMediaKind::Video => &self.videos_dir,
        };
        match album {
            Some(album) => base.join(album),
            None => base.clone(),
        }
    }
}

/// Picks a non-existing path in `dir` for `filename`, appending `-1`, `-2`, …
/// before the extension when it already exists.
pub fn unique_gallery_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let ext = path.extension().and_then(|s| s.to_str());
    for index in 1..=u32::MAX {
        let name = match ext {
            Some(ext) => format!("{stem}-{index}.{ext}"),
            None => format!("{stem}-{index}"),
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(filename)
}

/// Atomically reserves a new file in `dir` for `filename`, appending `-1`,
/// `-2`, … before the extension on `AlreadyExists`.
fn create_unique_gallery_file(
    dir: &Path,
    filename: &str,
) -> std::io::Result<(PathBuf, std::fs::File)> {
    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let ext = path.extension().and_then(|s| s.to_str());
    for index in 0..=u32::MAX {
        let name = if index == 0 {
            filename.to_string()
        } else {
            match ext {
                Some(ext) => format!("{stem}-{index}.{ext}"),
                None => format!("{stem}-{index}"),
            }
        };
        let candidate = dir.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no available gallery filename",
    ))
}

impl GallerySaveBackend for DesktopGallerySaveBackend {
    fn save(&self, request: &GallerySaveRequest) -> Result<SavedGalleryMedia, GallerySaveError> {
        use std::io::Write as _;

        request.validate()?;
        let dir = self.target_dir(request.kind, request.album.as_deref());
        std::fs::create_dir_all(&dir)
            .map_err(|err| GallerySaveError::Io(err.kind().to_string()))?;
        let filename = match &request.filename {
            Some(name) if Path::new(name).extension().is_some() => name.clone(),
            Some(name) => format!("{name}.{}", request.kind.default_extension()),
            None => format!("ameui-media.{}", request.kind.default_extension()),
        };
        let (destination, mut file) = create_unique_gallery_file(&dir, &filename)
            .map_err(|err| GallerySaveError::Io(err.kind().to_string()))?;
        let write_result = match &request.source {
            GalleryMediaSource::Bytes(bytes) => file.write_all(bytes).map_err(|err| err.kind()),
            GalleryMediaSource::FilePath(source) => {
                let mut source_file = match std::fs::File::open(source) {
                    Ok(source_file) => source_file,
                    Err(err) => {
                        let _ = std::fs::remove_file(&destination);
                        return Err(GallerySaveError::Io(err.kind().to_string()));
                    }
                };
                std::io::copy(&mut source_file, &mut file)
                    .map(|_| ())
                    .map_err(|err| err.kind())
            }
        };
        if let Err(kind) = write_result {
            let _ = std::fs::remove_file(&destination);
            return Err(GallerySaveError::Io(kind.to_string()));
        }
        Ok(SavedGalleryMedia {
            location: destination.to_string_lossy().into_owned(),
            kind: request.kind,
        })
    }

    fn request_permission(&self) -> Result<bool, GallerySaveError> {
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ameui-gallery-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validates_requests_and_names() {
        assert!(
            GallerySaveRequest::from_bytes(GalleryMediaKind::Image, vec![1])
                .validate()
                .is_ok()
        );
        assert!(
            GallerySaveRequest::from_bytes(GalleryMediaKind::Image, vec![])
                .validate()
                .is_err()
        );
        assert!(validate_gallery_name("holiday").is_ok());
        assert!(validate_gallery_name("../evil").is_err());
        assert!(validate_gallery_name("a/b").is_err());
        assert!(validate_gallery_name("a\\b").is_err());
        assert!(validate_gallery_name("a\nb").is_err());
        assert!(validate_gallery_name("  ").is_err());
        assert!(validate_gallery_name(".").is_err());
        assert!(validate_gallery_name(" . ").is_err());
        assert!(
            GallerySaveRequest::from_bytes(GalleryMediaKind::Image, vec![1])
                .with_album("../x")
                .validate()
                .is_err()
        );
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopGallerySaveBackend;
        let request = GallerySaveRequest::from_bytes(GalleryMediaKind::Video, vec![1, 2, 3]);
        assert_eq!(backend.save(&request), Err(GallerySaveError::Unsupported));
        assert_eq!(
            backend.request_permission(),
            Err(GallerySaveError::Unsupported)
        );
        assert!(
            backend
                .save(&GallerySaveRequest::from_bytes(
                    GalleryMediaKind::Video,
                    vec![]
                ))
                .is_err()
        );
    }

    #[test]
    fn desktop_backend_saves_with_collision_avoidance() {
        let root = temp_dir("desktop");
        let pictures = root.join("Pictures");
        let videos = root.join("Videos");
        let backend = DesktopGallerySaveBackend::new(&pictures, &videos);
        assert_eq!(backend.request_permission(), Ok(true));

        let request = GallerySaveRequest::from_bytes(GalleryMediaKind::Image, vec![1, 2, 3])
            .with_album("Trips")
            .with_filename("photo");
        let first = backend.save(&request).unwrap();
        let second = backend.save(&request).unwrap();
        assert!(first.location.ends_with("Trips/photo.png"));
        assert!(second.location.ends_with("Trips/photo-1.png"));
        assert_eq!(std::fs::read(&first.location).unwrap(), vec![1, 2, 3]);

        let source = root.join("clip.mp4");
        std::fs::write(&source, b"video").unwrap();
        let saved = backend
            .save(&GallerySaveRequest::from_path(
                GalleryMediaKind::Video,
                &source,
            ))
            .unwrap();
        assert!(saved.location.ends_with("ameui-media.mp4"));
        assert_eq!(std::fs::read(&saved.location).unwrap(), b"video");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn concurrent_saves_allocate_distinct_files() {
        let root = temp_dir("concurrent");
        let backend = DesktopGallerySaveBackend::new(root.join("Pictures"), root.join("Videos"));
        let request = GallerySaveRequest::from_bytes(GalleryMediaKind::Image, vec![9, 8, 7])
            .with_filename("shot");
        let locations: Vec<String> = std::thread::scope(|scope| {
            (0..8)
                .map(|_| scope.spawn(|| backend.save(&request).unwrap().location))
                .collect::<Vec<_>>()
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect()
        });
        let mut unique = locations.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), locations.len());
        for location in &locations {
            assert_eq!(std::fs::read(location).unwrap(), vec![9, 8, 7]);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
