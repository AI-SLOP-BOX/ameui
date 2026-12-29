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

impl UpdateManifest {
    /// Parses a manifest from the JSON document served by an update endpoint.
    pub fn from_json(raw: &str) -> Result<Self, String> {
        let value: serde_json::Value =
            serde_json::from_str(raw).map_err(|error| format!("invalid manifest json: {error}"))?;
        let field = |name: &str| -> Result<String, String> {
            value
                .get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("manifest is missing string field `{name}`"))
        };
        let version = field("version")?;
        let url = field("url")?;
        if version.trim().is_empty() || url.trim().is_empty() {
            return Err("manifest version and url must not be empty".to_string());
        }
        Ok(Self {
            version,
            notes: value
                .get("notes")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            url,
            signature: value
                .get("signature")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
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
        matches!(self, Self::Checking | Self::Downloading(_) | Self::Installing)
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
    fn install(&self, manifest: &UpdateManifest, artifact: &[u8])
    -> Result<UpdateInstallOutcome, String>;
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
        self.status = UpdateStatus::ReadyToInstall(manifest);
        &self.status
    }

    /// Installs the staged update and reports whether a restart is required.
    pub fn install(
        &mut self,
        installer: &dyn UpdateInstaller,
        artifact: &[u8],
    ) -> &UpdateStatus {
        let manifest = match &self.status {
            UpdateStatus::ReadyToInstall(manifest) => manifest.clone(),
            _ => {
                self.status = UpdateStatus::Failed(
                    "install requested before the update was verified".to_string(),
                );
                return &self.status;
            }
        };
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
        assert_eq!(controller.check(&backend, "2.0.0"), &UpdateStatus::Available(UpdateManifest {
            signature: None,
            ..manifest()
        }));
        controller
            .set_available_manifest(manifest())
            .unwrap();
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

        assert_eq!(
            controller.check(&backend, "2.1.0"),
            &UpdateStatus::UpToDate
        );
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
        assert_eq!(controller.install(&installer, b"tampered"), &UpdateStatus::Failed(
            "install requested before the update was verified".to_string()
        ));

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
        controller.download(&good, &FakeUpdater {
            artifact: Ok(b"ok".to_vec()),
            install_result: Err("disk full".to_string()),
            steps: vec![],
        });
        assert_eq!(
            controller.install(&failing, b"ok"),
            &UpdateStatus::Failed("disk full".to_string())
        );
    }
}
