//! Opt-in, network-agnostic auto-update and version-check contract.
//!
//! Defines manifest metadata, check outcomes, and signed-artifact verification
//! hooks for desktop apps without pulling in a networking stack.

use std::cmp::Ordering;

const MAX_MANIFEST_JSON_BYTES: usize = 16 * 1024;
const MAX_VERSION_LEN: usize = 64;
const MAX_NOTES_LEN: usize = 8 * 1024;
const MAX_URL_LEN: usize = 2048;
const MAX_SIGNATURE_LEN: usize = 512;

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

struct ParsedVersion<'a> {
    core: Vec<u64>,
    prerelease: Vec<&'a str>,
}

fn is_valid_version_identifier(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn parse_version(version: &str) -> Option<ParsedVersion<'_>> {
    let version = version.trim();
    let version = version.strip_prefix(['v', 'V']).unwrap_or(version);
    if version.is_empty()
        || version.len() > MAX_VERSION_LEN
        || version.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let without_build = match version.split_once('+') {
        Some((core, build)) => {
            if !build.split('.').all(is_valid_version_identifier) {
                return None;
            }
            core
        }
        None => version,
    };
    let (core, prerelease) = match without_build.split_once('-') {
        Some((core, prerelease)) => (core, Some(prerelease)),
        None => (without_build, None),
    };
    let core = core
        .split('.')
        .map(|part| {
            if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            part.parse::<u64>().ok()
        })
        .collect::<Option<Vec<_>>>()?;
    if core.is_empty() {
        return None;
    }
    let prerelease = match prerelease {
        Some(prerelease) => {
            let identifiers = prerelease.split('.').collect::<Vec<_>>();
            if !identifiers.iter().all(|id| is_valid_version_identifier(id)) {
                return None;
            }
            identifiers
        }
        None => Vec::new(),
    };
    Some(ParsedVersion { core, prerelease })
}

fn compare_numeric_identifiers(a: &str, b: &str) -> Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn compare_parsed_versions(a: &ParsedVersion<'_>, b: &ParsedVersion<'_>) -> Ordering {
    let core_len = a.core.len().max(b.core.len());
    for index in 0..core_len {
        let left = a.core.get(index).copied().unwrap_or(0);
        let right = b.core.get(index).copied().unwrap_or(0);
        match left.cmp(&right) {
            Ordering::Equal => {}
            other => return other,
        }
    }
    match (a.prerelease.is_empty(), b.prerelease.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            for (left, right) in a.prerelease.iter().zip(b.prerelease.iter()) {
                let left_numeric = left.chars().all(|c| c.is_ascii_digit());
                let right_numeric = right.chars().all(|c| c.is_ascii_digit());
                let ordering = match (left_numeric, right_numeric) {
                    (true, true) => compare_numeric_identifiers(left, right),
                    (true, false) => Ordering::Less,
                    (false, true) => Ordering::Greater,
                    (false, false) => left.cmp(right),
                };
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
            a.prerelease.len().cmp(&b.prerelease.len())
        }
    }
}

/// Compares semantic versions (e.g. `1.2.3` vs `1.10.0`), honoring
/// prerelease precedence and ignoring build metadata.
#[must_use]
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(current), Some(candidate)) = (parse_version(current), parse_version(candidate))
    else {
        return false;
    };
    compare_parsed_versions(&candidate, &current) == Ordering::Greater
}

fn validate_url_port(port: &str) -> Result<(), String> {
    if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
        return Err("manifest url has an invalid port".to_string());
    }
    let value = port
        .parse::<u16>()
        .map_err(|_| "manifest url has an invalid port".to_string())?;
    if value == 0 {
        return Err("manifest url has an invalid port".to_string());
    }
    Ok(())
}

fn validate_update_url(url: &str) -> Result<(), String> {
    if url.is_empty() || url.len() > MAX_URL_LEN {
        return Err(format!("manifest url must be 1..={MAX_URL_LEN} bytes"));
    }
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("manifest url must not contain whitespace or control characters".to_string());
    }
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| "manifest url must use https://".to_string())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() {
        return Err("manifest url must include a host".to_string());
    }
    if authority.contains('@') || authority.contains('\\') || authority.contains('%') {
        return Err("manifest url authority is not valid".to_string());
    }
    if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, suffix) = bracketed
            .split_once(']')
            .ok_or_else(|| "manifest url has an invalid IPv6 host".to_string())?;
        if host.is_empty()
            || !host
                .chars()
                .all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.')
        {
            return Err("manifest url has an invalid IPv6 host".to_string());
        }
        if !suffix.is_empty() {
            let port = suffix
                .strip_prefix(':')
                .ok_or_else(|| "manifest url has an invalid port".to_string())?;
            validate_url_port(port)?;
        }
        return Ok(());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || host.starts_with('-')
        || host.ends_with('-')
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err("manifest url has an invalid host".to_string());
    }
    if let Some(port) = port {
        validate_url_port(port)?;
    }
    Ok(())
}

impl UpdateManifest {
    /// Parses a manifest from the JSON document served by an update endpoint.
    pub fn from_json(raw: &str) -> Result<Self, String> {
        if raw.len() > MAX_MANIFEST_JSON_BYTES {
            return Err(format!(
                "manifest json exceeds {MAX_MANIFEST_JSON_BYTES} bytes"
            ));
        }
        let value: serde_json::Value =
            serde_json::from_str(raw).map_err(|error| format!("invalid manifest json: {error}"))?;
        let object = value
            .as_object()
            .ok_or_else(|| "manifest json must be an object".to_string())?;
        let field = |name: &str| -> Result<String, String> {
            object
                .get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("manifest is missing string field `{name}`"))
        };
        let version = field("version")?;
        let version = version.trim();
        if version.is_empty() || version.len() > MAX_VERSION_LEN {
            return Err(format!(
                "manifest version must be 1..={MAX_VERSION_LEN} bytes"
            ));
        }
        if parse_version(version).is_none() {
            return Err("manifest version is not a valid semantic version".to_string());
        }
        let url = field("url")?;
        validate_update_url(&url)?;
        let notes = match object.get("notes") {
            None | Some(serde_json::Value::Null) => String::new(),
            Some(serde_json::Value::String(notes)) => {
                if notes.len() > MAX_NOTES_LEN {
                    return Err(format!("manifest notes exceed {MAX_NOTES_LEN} bytes"));
                }
                if notes
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                {
                    return Err("manifest notes contain invalid control characters".to_string());
                }
                notes.clone()
            }
            Some(_) => return Err("manifest notes must be a string".to_string()),
        };
        let signature = match object.get("signature") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(signature)) => {
                let signature = signature.trim();
                if signature.is_empty() {
                    return Err("manifest signature must not be empty".to_string());
                }
                if signature.len() > MAX_SIGNATURE_LEN {
                    return Err(format!(
                        "manifest signature exceeds {MAX_SIGNATURE_LEN} bytes"
                    ));
                }
                if signature
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace())
                {
                    return Err("manifest signature contains invalid characters".to_string());
                }
                Some(signature.to_owned())
            }
            Some(_) => return Err("manifest signature must be a string".to_string()),
        };
        Ok(Self {
            version: version.to_owned(),
            notes,
            url,
            signature,
        })
    }
}

/// Download progress reported by an update installer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct UpdateDownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

impl UpdateDownloadProgress {
    /// Returns the completion fraction in `0.0..=1.0` when the total is known.
    #[must_use]
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total_bytes?;
        if total == 0 {
            return Some(1.0);
        }
        Some((self.downloaded_bytes as f32 / total as f32).clamp(0.0, 1.0))
    }
}

/// Result of installing a verified update artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateInstallOutcome {
    /// Installation completed and the app must restart to finish.
    RestartRequired,
    /// Installation completed without requiring an immediate restart.
    Installed,
}

/// Lifecycle state of an auto-update attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking,
    UpToDate,
    Available(UpdateManifest),
    Downloading(UpdateDownloadProgress),
    ReadyToInstall(UpdateManifest),
    Installing,
    RestartRequired,
    Installed,
    Failed(String),
}

impl UpdateStatus {
    /// Returns `true` when the status is a terminal failure.
    #[must_use]
    pub fn is_failed(&self) -> bool {
        matches!(self, Self::Failed(_))
    }

    /// Returns `true` while work is in flight.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading(_) | Self::Installing
        )
    }
}

/// Host contract for downloading and installing verified update artifacts.
pub trait UpdateInstaller {
    /// Downloads `manifest` to a local artifact, invoking `on_progress` as bytes arrive.
    fn download(
        &self,
        manifest: &UpdateManifest,
        on_progress: &mut dyn FnMut(UpdateDownloadProgress),
    ) -> Result<Vec<u8>, String>;

    /// Installs a downloaded artifact, returning whether a restart is required.
    fn install(
        &self,
        manifest: &UpdateManifest,
        artifact: &[u8],
    ) -> Result<UpdateInstallOutcome, String>;
}

/// Host contract for fetching manifests and verifying signed update artifacts.
pub trait AutoUpdateBackend {
    /// Checks for updates relative to `current_version`.
    fn check_for_updates(&self, current_version: &str) -> UpdateCheckResult;

    /// Verifies a downloaded artifact's cryptographic signature.
    fn verify_signature(&self, manifest: &UpdateManifest, artifact_bytes: &[u8]) -> bool;
}

/// Drives check → download → verify → install → restart with explicit state.
#[derive(Clone, Debug, Default)]
pub struct UpdateController {
    status: UpdateStatus,
    verified_artifact: Option<Vec<u8>>,
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self::Idle
    }
}

impl UpdateController {
    /// Creates a controller in the `Idle` state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            status: UpdateStatus::Idle,
            verified_artifact: None,
        }
    }

    /// Returns the current update status.
    #[must_use]
    pub fn status(&self) -> &UpdateStatus {
        &self.status
    }

    /// Checks for updates and records the outcome.
    pub fn check(
        &mut self,
        backend: &dyn AutoUpdateBackend,
        current_version: &str,
    ) -> &UpdateStatus {
        self.verified_artifact = None;
        self.status = UpdateStatus::Checking;
        match backend.check_for_updates(current_version) {
            UpdateCheckResult::UpToDate => self.status = UpdateStatus::UpToDate,
            UpdateCheckResult::Available {
                version,
                notes,
                url,
            } => {
                self.status = UpdateStatus::Available(UpdateManifest {
                    version,
                    notes,
                    url,
                    signature: None,
                });
            }
            UpdateCheckResult::Failed(error) => self.status = UpdateStatus::Failed(error),
        }
        &self.status
    }

    /// Updates the available manifest (for example after loading a signed
    /// manifest from the host), enabling signature verification on download.
    pub fn set_available_manifest(&mut self, manifest: UpdateManifest) -> Result<(), String> {
        if !self.status_matches_available() {
            return Err("no update is available to annotate".to_string());
        }
        self.verified_artifact = None;
        self.status = UpdateStatus::Available(manifest);
        Ok(())
    }

    fn status_matches_available(&self) -> bool {
        matches!(self.status, UpdateStatus::Available(_))
    }

    /// Downloads, verifies, and stages the available update.
    pub fn download(
        &mut self,
        backend: &dyn AutoUpdateBackend,
        installer: &dyn UpdateInstaller,
    ) -> &UpdateStatus {
        self.verified_artifact = None;
        let manifest = match &self.status {
            UpdateStatus::Available(manifest) => manifest.clone(),
            _ => {
                self.status = UpdateStatus::Failed(
                    "download requested without an available update".to_string(),
                );
                return &self.status;
            }
        };
        self.status = UpdateStatus::Downloading(UpdateDownloadProgress::default());
        let mut last_progress = UpdateDownloadProgress::default();
        let result = installer.download(&manifest, &mut |progress| {
            last_progress = progress;
        });
        self.status = UpdateStatus::Downloading(last_progress);
        let artifact = match result {
            Ok(artifact) => artifact,
            Err(error) => {
                self.status = UpdateStatus::Failed(error);
                return &self.status;
            }
        };
        if !backend.verify_signature(&manifest, &artifact) {
            self.status =
                UpdateStatus::Failed("update artifact signature verification failed".to_string());
            return &self.status;
        }
        self.verified_artifact = Some(artifact);
        self.status = UpdateStatus::ReadyToInstall(manifest);
        &self.status
    }

    /// Installs the staged update and reports whether a restart is required.
    pub fn install(&mut self, installer: &dyn UpdateInstaller, artifact: &[u8]) -> &UpdateStatus {
        let manifest = match &self.status {
            UpdateStatus::ReadyToInstall(manifest) => manifest.clone(),
            _ => {
                self.verified_artifact = None;
                self.status = UpdateStatus::Failed(
                    "install requested before the update was verified".to_string(),
                );
                return &self.status;
            }
        };
        let Some(verified_artifact) = self.verified_artifact.take() else {
            self.status = UpdateStatus::Failed(
                "install requested before the update was verified".to_string(),
            );
            return &self.status;
        };
        if verified_artifact.as_slice() != artifact {
            self.status =
                UpdateStatus::Failed("update artifact changed after verification".to_string());
            return &self.status;
        }
        self.status = UpdateStatus::Installing;
        self.status = match installer.install(&manifest, artifact) {
            Ok(UpdateInstallOutcome::RestartRequired) => UpdateStatus::RestartRequired,
            Ok(UpdateInstallOutcome::Installed) => UpdateStatus::Installed,
            Err(error) => UpdateStatus::Failed(error),
        };
        &self.status
    }

    /// Resets the controller back to `Idle`.
    pub fn reset(&mut self) {
        self.verified_artifact = None;
        self.status = UpdateStatus::Idle;
    }
}

/// Explicit host-wired backend backed by a manifest and verifier closure.
pub struct HostAutoUpdateBackend<F> {
    manifest: UpdateManifest,
    verify: F,
}

impl<F> HostAutoUpdateBackend<F>
where
    F: Fn(&UpdateManifest, &[u8]) -> bool,
{
    /// Creates a host-wired backend.
    pub fn new(manifest: UpdateManifest, verify: F) -> Self {
        Self { manifest, verify }
    }
}

impl<F> AutoUpdateBackend for HostAutoUpdateBackend<F>
where
    F: Fn(&UpdateManifest, &[u8]) -> bool,
{
    fn check_for_updates(&self, current_version: &str) -> UpdateCheckResult {
        evaluate_update_manifest(current_version, &self.manifest)
    }

    fn verify_signature(&self, manifest: &UpdateManifest, artifact_bytes: &[u8]) -> bool {
        (self.verify)(manifest, artifact_bytes)
    }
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

    struct FakeUpdater {
        artifact: Result<Vec<u8>, String>,
        install_result: Result<UpdateInstallOutcome, String>,
        steps: Vec<UpdateDownloadProgress>,
    }

    impl UpdateInstaller for FakeUpdater {
        fn download(
            &self,
            _manifest: &UpdateManifest,
            on_progress: &mut dyn FnMut(UpdateDownloadProgress),
        ) -> Result<Vec<u8>, String> {
            for step in &self.steps {
                on_progress(*step);
            }
            self.artifact.clone()
        }

        fn install(
            &self,
            _manifest: &UpdateManifest,
            _artifact: &[u8],
        ) -> Result<UpdateInstallOutcome, String> {
            self.install_result.clone()
        }
    }

    fn manifest() -> UpdateManifest {
        UpdateManifest {
            version: "2.1.0".to_owned(),
            notes: "Fixes".to_owned(),
            url: "https://example.com/app-2.1.0".to_owned(),
            signature: Some("ed25519:abc".to_owned()),
        }
    }

    #[test]
    fn parses_manifest_json_and_clamps_download_progress() {
        let parsed = UpdateManifest::from_json(
            r#"{"version":"3.0.0","notes":"Big","url":"https://example.com/a","signature":"sig"}"#,
        )
        .unwrap();
        assert_eq!(parsed.version, "3.0.0");
        assert!(parsed.is_signed());
        assert!(UpdateManifest::from_json("{}").is_err());
        assert!(UpdateManifest::from_json("not json").is_err());

        let progress = UpdateDownloadProgress {
            downloaded_bytes: 50,
            total_bytes: Some(100),
        };
        assert_eq!(progress.fraction(), Some(0.5));
        assert_eq!(
            UpdateDownloadProgress {
                downloaded_bytes: 200,
                total_bytes: Some(100)
            }
            .fraction(),
            Some(1.0)
        );
        assert_eq!(
            UpdateDownloadProgress {
                downloaded_bytes: 10,
                total_bytes: None
            }
            .fraction(),
            None
        );
    }

    #[test]
    fn drives_check_download_install_with_fake_updater() {
        let backend =
            HostAutoUpdateBackend::new(manifest(), |_, bytes| bytes == b"artifact".as_slice());
        let installer = FakeUpdater {
            artifact: Ok(b"artifact".to_vec()),
            install_result: Ok(UpdateInstallOutcome::RestartRequired),
            steps: vec![
                UpdateDownloadProgress {
                    downloaded_bytes: 4,
                    total_bytes: Some(8),
                },
                UpdateDownloadProgress {
                    downloaded_bytes: 8,
                    total_bytes: Some(8),
                },
            ],
        };
        let mut controller = UpdateController::new();
        assert_eq!(controller.status(), &UpdateStatus::Idle);
        assert_eq!(
            controller.check(&backend, "2.0.0"),
            &UpdateStatus::Available(UpdateManifest {
                signature: None,
                ..manifest()
            })
        );
        controller.set_available_manifest(manifest()).unwrap();
        assert_eq!(
            controller.download(&backend, &installer),
            &UpdateStatus::ReadyToInstall(manifest())
        );
        assert_eq!(
            controller.install(&installer, b"artifact"),
            &UpdateStatus::RestartRequired
        );
        controller.reset();
        assert_eq!(controller.status(), &UpdateStatus::Idle);

        assert_eq!(controller.check(&backend, "2.1.0"), &UpdateStatus::UpToDate);
    }

    #[test]
    fn surfaces_signature_download_and_install_failures() {
        let backend = HostAutoUpdateBackend::new(manifest(), |_, _| false);
        let installer = FakeUpdater {
            artifact: Ok(b"tampered".to_vec()),
            install_result: Ok(UpdateInstallOutcome::Installed),
            steps: vec![],
        };
        let mut controller = UpdateController::new();
        controller.check(&backend, "1.0.0");
        controller.set_available_manifest(manifest()).unwrap();
        let status = controller.download(&backend, &installer);
        assert!(status.is_failed());
        assert_eq!(
            controller.install(&installer, b"tampered"),
            &UpdateStatus::Failed("install requested before the update was verified".to_string())
        );

        let failing = FakeUpdater {
            artifact: Err("network down".to_string()),
            install_result: Err("disk full".to_string()),
            steps: vec![],
        };
        let mut controller = UpdateController::new();
        controller.check(&backend, "1.0.0");
        controller.set_available_manifest(manifest()).unwrap();
        assert_eq!(
            controller.download(&backend, &failing),
            &UpdateStatus::Failed("network down".to_string())
        );
        let good = HostAutoUpdateBackend::new(manifest(), |_, _| true);
        let mut controller = UpdateController::new();
        controller.check(&good, "1.0.0");
        controller.set_available_manifest(manifest()).unwrap();
        controller.download(
            &good,
            &FakeUpdater {
                artifact: Ok(b"ok".to_vec()),
                install_result: Err("disk full".to_string()),
                steps: vec![],
            },
        );
        assert_eq!(
            controller.install(&failing, b"ok"),
            &UpdateStatus::Failed("disk full".to_string())
        );
    }
    #[test]
    fn compares_semver_prerelease_and_build_metadata() {
        assert!(is_newer_version("1.0.0-beta.2", "1.0.0-beta.11"));
        assert!(is_newer_version("1.0.0-alpha", "1.0.0-alpha.1"));
        assert!(is_newer_version("1.0.0-alpha.1", "1.0.0-beta"));
        assert!(is_newer_version("1.0.0-rc.1", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0-rc.1"));
        assert!(!is_newer_version("1.0.0+build.1", "1.0.0+build.2"));
        assert!(!is_newer_version("1.0.0+1", "1.0.0"));
        assert!(is_newer_version("1.0.0+1", "1.0.1+0"));
        assert!(is_newer_version("1.0.0-alpha.2", "1.0.0-alpha.10"));
        assert!(!is_newer_version("v2.0.0", "2.0.0-rc.1"));
        assert!(is_newer_version("2.0.0-rc.1", "2.0.0"));
        assert!(is_newer_version("1.0.0-1", "1.0.0-alpha"));
        assert!(!is_newer_version("1.0.0-alpha", "1.0.0-1"));
        assert!(!is_newer_version("not-a-version", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.0+bad_?"));
    }

    #[test]
    fn validates_manifest_urls_sizes_and_signature_types() {
        assert!(
            UpdateManifest::from_json(r#"{"version":"3.0.0","url":"https://example.com/a"}"#)
                .is_ok()
        );
        assert!(
            UpdateManifest::from_json(
                r#"{"version":"3.0.0","url":"https://example.com:8443/a?b=c"}"#
            )
            .is_ok()
        );
        assert!(
            UpdateManifest::from_json(r#"{"version":"3.0.0","url":"https://[2001:db8::1]/a"}"#)
                .is_ok()
        );

        for url in [
            "http://example.com/a",
            "https://",
            "https:///path",
            "https://user@example.com/a",
            "https://example.com:0/a",
            "https://example.com:99999/a",
            "https://example.com/a b",
            "https://example.com\\a",
            "https://example.com:/a",
            "https://.example.com/a",
            "https://example..com/a",
        ] {
            let raw = format!(r#"{{"version":"3.0.0","url":"{url}"}}"#);
            assert!(UpdateManifest::from_json(&raw).is_err(), "accepted {url:?}");
        }

        assert!(UpdateManifest::from_json("[]").is_err());
        assert!(
            UpdateManifest::from_json(
                r#"{"version":"not-a-version","url":"https://example.com/a"}"#
            )
            .is_err()
        );

        for signature in [
            r#"123"#,
            r#"["sig"]"#,
            r#"{"sig":"x"}"#,
            r#""""#,
            r#""a b""#,
        ] {
            let raw = format!(
                r#"{{"version":"3.0.0","url":"https://example.com/a","signature":{signature}}}"#
            );
            assert!(
                UpdateManifest::from_json(&raw).is_err(),
                "accepted signature {signature}"
            );
        }
        let null_signature = UpdateManifest::from_json(
            r#"{"version":"3.0.0","url":"https://example.com/a","signature":null}"#,
        )
        .unwrap();
        assert!(!null_signature.is_signed());

        let long_notes = format!(
            r#"{{"version":"3.0.0","url":"https://example.com/a","notes":"{}"}}"#,
            "n".repeat(MAX_NOTES_LEN + 1)
        );
        assert!(UpdateManifest::from_json(&long_notes).is_err());

        let oversized_json = format!(
            r#"{{"version":"3.0.0","url":"https://example.com/a","notes":"{}"}}"#,
            "n".repeat(MAX_MANIFEST_JSON_BYTES)
        );
        assert!(UpdateManifest::from_json(&oversized_json).is_err());

        let long_url = format!(
            r#"{{"version":"3.0.0","url":"https://example.com/{}"}}"#,
            "a".repeat(MAX_URL_LEN)
        );
        assert!(UpdateManifest::from_json(&long_url).is_err());

        let long_signature = format!(
            r#"{{"version":"3.0.0","url":"https://example.com/a","signature":"{}"}}"#,
            "a".repeat(MAX_SIGNATURE_LEN + 1)
        );
        assert!(UpdateManifest::from_json(&long_signature).is_err());
    }

    #[test]
    fn refuses_to_install_bytes_that_differ_from_verified_download() {
        let backend = HostAutoUpdateBackend::new(manifest(), |_, bytes| bytes == b"payload");
        let installer = FakeUpdater {
            artifact: Ok(b"payload".to_vec()),
            install_result: Ok(UpdateInstallOutcome::Installed),
            steps: vec![],
        };
        let mut controller = UpdateController::new();
        controller.check(&backend, "1.0.0");
        controller.set_available_manifest(manifest()).unwrap();
        assert!(matches!(
            controller.download(&backend, &installer),
            UpdateStatus::ReadyToInstall(_)
        ));
        assert_eq!(
            controller.install(&installer, b"tampered"),
            &UpdateStatus::Failed("update artifact changed after verification".to_string())
        );
        assert!(controller.install(&installer, b"payload").is_failed());
    }
}
