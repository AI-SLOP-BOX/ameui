//! Language-neutral image asset identity and host-provided data.

use std::{collections::HashMap, sync::Arc};

/// Stable application-owned asset identity. Revision changes invalidate old bytes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AssetKey {
    pub id: String,
    pub revision: u64,
}

pub const MAX_SAFE_ASSET_REVISION: u64 = 9_007_199_254_740_991;

impl AssetKey {
    pub fn new(id: impl Into<String>, revision: u64) -> Result<Self, AssetError> {
        let id = id.into();
        if id.is_empty() || id.chars().count() > 1024 {
            return Err(AssetError::InvalidId);
        }
        if revision > MAX_SAFE_ASSET_REVISION {
            return Err(AssetError::InvalidRevision);
        }
        Ok(Self { id, revision })
    }
}

/// Supported host asset formats. Filesystem and network lookup stay outside Ame UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetMime {
    Png,
    Jpeg,
    Webp,
    Gif,
    Svg,
}

impl AssetMime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Gif => "image/gif",
            Self::Svg => "image/svg+xml",
        }
    }

    pub fn parse(value: &str) -> Result<Self, AssetError> {
        match value {
            "image/png" => Ok(Self::Png),
            "image/jpeg" => Ok(Self::Jpeg),
            "image/webp" => Ok(Self::Webp),
            "image/gif" => Ok(Self::Gif),
            "image/svg+xml" => Ok(Self::Svg),
            _ => Err(AssetError::UnsupportedMime(value.to_owned())),
        }
    }
}

/// Immutable data returned by the application's asset provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetData {
    pub mime: AssetMime,
    pub bytes: Arc<[u8]>,
}

impl AssetData {
    pub fn new(mime: AssetMime, bytes: impl Into<Arc<[u8]>>) -> Result<Self, AssetError> {
        let bytes = bytes.into();
        if bytes.is_empty() || bytes.len() > MAX_ASSET_BYTES {
            return Err(AssetError::InvalidSize(bytes.len()));
        }
        if mime == AssetMime::Svg && std::str::from_utf8(&bytes).is_err() {
            return Err(AssetError::SvgNotUtf8);
        }
        Ok(Self { mime, bytes })
    }
}

/// Asset resolution cached by an app frontend. Missing entries trigger requests;
/// failed entries render a recoverable placeholder and can be replaced later.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AssetStore {
    entries: Arc<HashMap<AssetKey, Result<AssetData, String>>>,
}

impl AssetStore {
    pub fn insert(&mut self, key: AssetKey, data: Result<AssetData, String>) {
        Arc::make_mut(&mut self.entries).insert(key, data);
    }

    pub fn get(&self, key: &AssetKey) -> Option<&Result<AssetData, String>> {
        self.entries.get(key)
    }

    pub fn retain(&mut self, active: &std::collections::HashSet<AssetKey>) {
        Arc::make_mut(&mut self.entries).retain(|key, _| active.contains(key));
    }

    pub fn remove(&mut self, key: &AssetKey) -> Option<Result<AssetData, String>> {
        Arc::make_mut(&mut self.entries).remove(key)
    }
}

/// Resource sizes accepted by one host response. Raster decoders apply stricter
/// pixel and decoded-output limits before allocation.
pub const MAX_ASSET_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    InvalidId,
    InvalidRevision,
    InvalidSize(usize),
    UnsupportedMime(String),
    SvgNotUtf8,
}

impl std::fmt::Display for AssetError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidId => formatter.write_str("asset ID must contain 1–1024 characters"),
            Self::InvalidRevision => {
                formatter.write_str("asset revision exceeds the safe JSON integer range")
            }
            Self::InvalidSize(size) => write!(
                formatter,
                "asset data must be between 1 and {MAX_ASSET_BYTES} bytes; got {size}"
            ),
            Self::UnsupportedMime(mime) => write!(formatter, "unsupported image MIME type: {mime}"),
            Self::SvgNotUtf8 => formatter.write_str("SVG asset data must be UTF-8"),
        }
    }
}

impl std::error::Error for AssetError {}
