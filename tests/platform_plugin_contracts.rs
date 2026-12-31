//! Integration coverage for the #2616–#2630 platform API and plugin
//! contracts: every contract validates inputs, exposes a Noop/fallback
//! backend that reports `Unsupported`, and round-trips through a reference or
//! host-registered implementation.

use std::sync::Arc;

use ame_ui::platform::*;

#[test]
fn pip_mode_and_options_contract() {
    let options = PipOptions::default();
    assert!(options.validate().is_ok());
    let backend = FloatingPipBackend::new();
    backend.enter_pip_with_options(&options).unwrap();
    assert_eq!(backend.state(), PipState::Active);
    backend.dispatch_action(PipAction::RestoreToWindow).unwrap();
    backend.exit_pip().unwrap();
    assert_eq!(
        linux_pip_presentation(true, false),
        PipPresentation::InAppOverlay
    );
    let native = resolve_pip_backend(PipMode::Native, None, None);
    assert!(!native.is_supported());
    assert_eq!(
        native.enter_pip(PipAspectRatio::default()),
        Err(PipError::Unsupported)
    );
}

#[test]
fn preferences_contract_roundtrip() {
    let backend = MemoryPreferencesBackend::new();
    backend
        .set("theme", PreferencesValue::String("dark".into()))
        .unwrap();
    assert_eq!(
        backend
            .get("theme")
            .unwrap()
            .as_ref()
            .and_then(PreferencesValue::as_str),
        Some("dark")
    );
    assert_eq!(
        NoopPreferencesBackend.set("k", PreferencesValue::Bool(true)),
        Err(PreferencesError::Unsupported)
    );
    assert!(validate_preferences_key("bad\nkey").is_err());
}

#[test]
fn app_settings_contract() {
    let noop = NoopAppSettingsBackend;
    assert_eq!(
        noop.open(AppSettingsTarget::Notifications),
        Err(AppSettingsError::Unsupported)
    );
    assert_eq!(
        android_settings_intent(AppSettingsTarget::AppDetails, "com.example.app")
            .unwrap()
            .0,
        "android.settings.APPLICATION_DETAILS_SETTINGS"
    );
    assert_eq!(
        ios_settings_url(AppSettingsTarget::AppDetails),
        Some("app-settings:")
    );
}

#[test]
fn gallery_save_contract() {
    let noop = NoopGallerySaveBackend;
    let request = GallerySaveRequest::from_bytes(GalleryMediaKind::Image, vec![1, 2]);
    assert_eq!(noop.save(&request), Err(GallerySaveError::Unsupported));
    assert!(request.with_album("../escape").validate().is_err());
    assert!(validate_gallery_name("ok.png").is_ok());
}

#[test]
fn audio_recorder_contract_state_machine() {
    let backend = MemoryAudioRecorderBackend::new();
    let config = AudioRecorderConfig::default();
    assert!(validate_audio_recorder_config(&config).is_ok());
    backend.start(&config).unwrap();
    backend.pause().unwrap();
    backend.resume().unwrap();
    let done = backend.stop().unwrap();
    assert_eq!(done.format, AudioRecordingFormat::Aac);
    assert_eq!(
        NoopAudioRecorderBackend.pause(),
        Err(AudioRecorderError::Unsupported)
    );
}

#[test]
fn volume_controller_contract() {
    let backend = MemoryVolumeControllerBackend::new(0.4);
    backend.set_volume(2.0).unwrap();
    assert_eq!(backend.get_volume(), Ok(1.0));
    assert!(normalize_volume(f32::NAN).is_err());
    assert_eq!(
        NoopVolumeControllerBackend.get_volume(),
        Err(VolumeError::Unsupported)
    );
}

#[test]
fn timezone_contract() {
    let info = SystemTimezoneBackend.local_timezone().unwrap();
    assert!(validate_timezone_name(&info.iana_name).is_ok());
    assert!(validate_utc_offset(info.utc_offset_seconds).is_ok());
    assert_eq!(parse_utc_offset("+0900"), Some(32400));
    assert_eq!(
        NoopTimezoneBackend.local_timezone(),
        Err(TimezoneError::Unsupported)
    );
}

#[test]
fn device_and_package_info_contract() {
    let backend = SystemDeviceInfoBackend::default();
    assert!(backend.device_info().unwrap().is_complete());
    let package = backend.package_info().unwrap();
    assert!(package.validate().is_ok());
    assert_eq!(
        NoopDeviceInfoBackend.device_info(),
        Err(DeviceInfoError::Unsupported)
    );
}

#[test]
fn sso_auth_contract_registers_host_backend() {
    struct Fake;
    impl SsoAuthBackend for Fake {
        fn sign_in(&self, request: &SsoAuthRequest) -> Result<SsoAuthResult, SsoAuthError> {
            Ok(SsoAuthResult {
                provider: request.provider.clone(),
                id_token: "token".into(),
                authorization_code: None,
                nonce: request.nonce.clone(),
            })
        }
        fn refresh(&self, nonce: &str) -> Result<SsoAuthResult, SsoAuthError> {
            Ok(SsoAuthResult {
                provider: SsoProvider::Apple,
                id_token: "token".into(),
                authorization_code: None,
                nonce: nonce.into(),
            })
        }
        fn sign_out(&self) -> Result<(), SsoAuthError> {
            Ok(())
        }
    }
    let request = SsoAuthRequest {
        provider: SsoProvider::Apple,
        nonce: "nonce-123456".into(),
        scopes: vec!["email".into()],
    };
    assert_eq!(validate_sso_request(&request), Ok(()));
    assert_eq!(
        NativeSsoAuthBackend.sign_in(&request),
        Err(SsoAuthError::Unsupported)
    );
    register_host_sso_auth_backend(Some(Arc::new(Fake)));
    assert!(
        NativeSsoAuthBackend
            .sign_in(&request)
            .unwrap()
            .has_id_token()
    );
    register_host_sso_auth_backend(None);
    assert_eq!(
        NoopSsoAuthBackend.sign_out(),
        Err(SsoAuthError::Unsupported)
    );
}

#[test]
fn webview_contract() {
    let backend = NoopWebViewBackend;
    let options = WebViewOptions::default();
    assert!(options.validate().is_ok());
    assert!(options.is_navigation_allowed("https://example.com").is_ok());
    assert_eq!(
        backend.load_url("https://example.com"),
        Err(WebViewError::Unsupported)
    );
    assert!(validate_channel_name("bridge").is_ok());
    let cookie = WebViewCookie {
        name: "sid".into(),
        value: "1".into(),
        domain: "example.com".into(),
        path: "/".into(),
        secure: true,
        http_only: true,
    };
    assert_eq!(backend.set_cookie(cookie), Err(WebViewError::Unsupported));
}

#[test]
fn map_contract() {
    let backend = NoopMapViewBackend;
    let tokyo = LatLng::new(35.68, 139.76).unwrap();
    assert!(LatLng::new(100.0, 0.0).is_err());
    let camera = CameraPosition {
        target: tokyo,
        zoom: 10.0,
        bearing: 0.0,
        tilt: 0.0,
    };
    assert_eq!(backend.set_camera(camera), Err(MapError::Unsupported));
    let polyline = MapPolyline::new("p", vec![tokyo, LatLng::new(35.7, 139.8).unwrap()]);
    assert!(polyline.validate().is_ok());
}

#[test]
fn nfc_contract() {
    let backend = NoopNfcBackend;
    assert!(!backend.is_available());
    let records = vec![
        NdefRecord::text("hi"),
        NdefRecord::uri("https://example.com"),
    ];
    assert!(validate_ndef_message(&records).is_ok());
    assert_eq!(backend.write_records(&records), Err(NfcError::Unsupported));
    assert_eq!(backend.start_session(None), Err(NfcError::Unsupported));
}

#[test]
fn health_contract() {
    let backend = NoopHealthBackend;
    let sample = HealthSample {
        data_type: HealthDataType::Steps,
        value: 100.0,
        start_ms: 0,
        end_ms: 1000,
    };
    assert!(sample.validate().is_ok());
    assert_eq!(
        backend.read_samples(&HealthDataType::Steps, 0, 1000),
        Err(HealthError::Unsupported)
    );
    assert_eq!(
        backend.write_samples(&[sample]),
        Err(HealthError::Unsupported)
    );
    assert!(validate_health_range(5, 1).is_err());
}

#[test]
fn ar_contract() {
    let backend = NoopArSessionBackend;
    assert_eq!(backend.availability(), ArAvailability::UnsupportedDevice);
    assert_eq!(backend.start(None), Err(ArError::Unsupported));
    let anchor = ArAnchor {
        id: "a".into(),
        position: [0.0; 3],
        rotation: [0.0; 3],
    };
    assert!(anchor.validate().is_ok());
    assert_eq!(backend.add_anchor(anchor), Err(ArError::Unsupported));
}

#[test]
fn wallet_pay_contract() {
    let backend = NoopWalletPayBackend;
    let request = PaymentRequest {
        provider: WalletPayProvider::ApplePay,
        merchant_id: "merchant.com.example.app".into(),
        country_code: "JP".into(),
        currency_code: "JPY".into(),
        items: vec![PaymentItem {
            label: "Item".into(),
            amount: 100,
            currency_code: "JPY".into(),
        }],
        total: 100,
    };
    assert!(request.validate().is_ok());
    assert_eq!(
        backend.authorize(&request),
        Err(WalletPayError::Unsupported)
    );
    assert!(!backend.is_available(WalletPayProvider::GooglePay));
}
