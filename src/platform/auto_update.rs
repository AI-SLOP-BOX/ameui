//! Opt-in, network-agnostic auto-update and version-check contract.
//!
//! Defines manifest metadata, check outcomes, and signed-artifact verification
//! hooks for desktop apps without pulling in a networking stack.

/// Metadata describing an available application release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub signature: Option<String>,
}

impl UpdateManifest {
    /// Returns `true` when the manifest carries a non-empty signature string.
    #[must_use]
    pub fn is_signed(&self) -> bool {
        self.signature
            .as_deref()
            .is_some_and(|sig| !sig.trim().is_empty())
    }
}

/// Outcome of checking for application updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheckResult {
    /// Current version is already up to date.
    UpToDate,
    /// A newer version is available.
    Available {
        version: String,
        notes: String,
        url: String,
    },
    /// Checking for updates failed.
    Failed(String),
}

impl UpdateCheckResult {
    /// Returns `true` when a newer version is available.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        matches!(self, Self::Available { .. })
    }

    /// Returns the available version string when an update is ready.
    #[must_use]
    pub fn available_version(&self) -> Option<&str> {
        match self {
            Self::Available { version, .. } => Some(version.as_str()),
            _ => None,
        }
    }
}

/// Evaluates an `UpdateManifest` against `current_version`.
#[must_use]
pub fn evaluate_update_manifest(
    current_version: &str,
    manifest: &UpdateManifest,
) -> UpdateCheckResult {
    if is_newer_version(current_version, &manifest.version) {
        UpdateCheckResult::Available {
            version: manifest.version.clone(),
            notes: manifest.notes.clone(),
            url: manifest.url.clone(),
        }
    } else {
        UpdateCheckResult::UpToDate
    }
}

/// Compares dotted numeric versions (e.g. `1.2.3` vs `1.10.0`).
#[must_use]
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let parse = |v: &str| -> Option<Vec<u64>> {
        let core = v.trim().trim_start_matches(['v', 'V']);
        let parts: Vec<u64> = core
            .split('.')
            .map(|part| part.parse::<u64>().ok())
            .collect::<Option<_>>()?;
        (!parts.is_empty()).then_some(parts)
    };
    let (Some(mut cur), Some(mut cand)) = (parse(current), parse(candidate)) else {
        return false;
    };
    let len = cur.len().max(cand.len());
    cur.resize(len, 0);
    cand.resize(len, 0);
    cand > cur
}

/// Host contract for fetching manifests and verifying signed update artifacts.
pub trait AutoUpdateBackend {
    /// Checks for updates relative to `current_version`.
    fn check_for_updates(&self, current_version: &str) -> UpdateCheckResult;

    /// Verifies a downloaded artifact's cryptographic signature.
    fn verify_signature(&self, manifest: &UpdateManifest, artifact_bytes: &[u8]) -> bool;
}

/// Default no-op updater that always reports `UpToDate` and rejects unsigned artifacts.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopAutoUpdateBackend;

impl AutoUpdateBackend for NoopAutoUpdateBackend {
    fn check_for_updates(&self, _current_version: &str) -> UpdateCheckResult {
        UpdateCheckResult::UpToDate
    }

    fn verify_signature(&self, _manifest: &UpdateManifest, _artifact_bytes: &[u8]) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_and_evaluates_manifest() {
        assert!(is_newer_version("1.2.3", "1.10.0"));
        assert!(!is_newer_version("1.10.0", "1.2.3"));
        assert!(!is_newer_version("v1.2.0", "1.2.0"));
        assert!(!is_newer_version("V1.2.0", "1.2.0"));

        let manifest = UpdateManifest {
            version: "2.0.0".to_owned(),
            notes: "Major release".to_owned(),
            url: "https://example.com/app-2.0.0".to_owned(),
            signature: None,
        };
        assert!(!manifest.is_signed());
        let signed = UpdateManifest {
            signature: Some("ed25519:deadbeef".to_owned()),
            ..manifest.clone()
        };
        assert!(signed.is_signed());

        let available = evaluate_update_manifest("1.9.9", &manifest);
        assert!(available.is_available());
        assert_eq!(available.available_version(), Some("2.0.0"));
        assert_eq!(
            available,
            UpdateCheckResult::Available {
                version: "2.0.0".to_owned(),
                notes: "Major release".to_owned(),
                url: "https://example.com/app-2.0.0".to_owned(),
            }
        );

        let current = evaluate_update_manifest("2.0.0", &manifest);
        assert!(!current.is_available());
        assert_eq!(current.available_version(), None);
        assert_eq!(current, UpdateCheckResult::UpToDate);
    }
}
