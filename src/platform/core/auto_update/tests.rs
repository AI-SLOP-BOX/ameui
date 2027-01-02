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
