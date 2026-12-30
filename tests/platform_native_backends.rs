//! End-to-end validation of the platform lifecycle and window backends.

use std::cell::Cell;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ame_ui::platform::*;

struct FakeUpdater {
    bytes: Vec<u8>,
    outcome: UpdateInstallOutcome,
    progress: Vec<UpdateDownloadProgress>,
}

impl UpdateInstaller for FakeUpdater {
    fn download(
        &self,
        _manifest: &UpdateManifest,
        on_progress: &mut dyn FnMut(UpdateDownloadProgress),
    ) -> Result<Vec<u8>, String> {
        for step in &self.progress {
            on_progress(*step);
        }
        Ok(self.bytes.clone())
    }

    fn install(
        &self,
        _manifest: &UpdateManifest,
        _artifact: &[u8],
    ) -> Result<UpdateInstallOutcome, String> {
        Ok(self.outcome)
    }
}

struct Verifier(bool);
impl AutoUpdateBackend for Verifier {
    fn check_for_updates(&self, current_version: &str) -> UpdateCheckResult {
        evaluate_update_manifest(
            current_version,
            &UpdateManifest {
                version: "2.0.0".to_owned(),
                notes: String::new(),
                url: "https://example.com/app".to_owned(),
                signature: Some("sig".to_owned()),
            },
        )
    }
    fn verify_signature(&self, _manifest: &UpdateManifest, _artifact: &[u8]) -> bool {
        self.0
    }
}

#[test]
fn idle_and_capture_state_validate_fallbacks() {
    assert_eq!(idle_duration_from_secs_f64(f64::NAN), None);
    assert_eq!(idle_duration_from_secs_f64(-1.0), None);
    assert_eq!(
        idle_duration_from_secs_f64(2.0),
        Some(Duration::from_secs(2))
    );
    if let Some(duration) = system_idle_duration() {
        assert!(duration <= Duration::from_secs(31_536_000));
    }

    report_screen_capture_state(ScreenCaptureState::Active);
    assert!(NativeScreenCaptureBackend.is_screen_captured());
    report_screen_capture_state(ScreenCaptureState::Inactive);
    assert!(!NativeScreenCaptureBackend.is_screen_captured());
    report_screen_capture_state(ScreenCaptureState::Unknown);
    let mut notifier = ScreenCaptureNotifier::new(ScreenCaptureState::Inactive);
    let seen = Arc::new(Mutex::new(0usize));
    let sink = Arc::clone(&seen);
    notifier.subscribe(move |event| {
        if event.is_captured() {
            *sink.lock().unwrap() += 1;
        }
    });
    assert!(notifier.update(ScreenCaptureState::Active).is_some());
    assert_eq!(*seen.lock().unwrap(), 1);
}

#[test]
fn lifecycle_state_roundtrips_through_file_backend() {
    let path = std::env::temp_dir().join(format!(
        "ameui-integration-state-{}.bin",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let backend = FileStateRestorationBackend::new(&path);
    save_restoration_state_with(b"{\"tab\":3}", &backend).unwrap();
    assert_eq!(
        load_restoration_state_checked_with(&backend).unwrap(),
        Some(b"{\"tab\":3}".to_vec())
    );
    let oversized = vec![0u8; MAX_STATE_RESTORATION_BYTES + 1];
    assert!(save_restoration_state_with(&oversized, &backend).is_err());
    let _ = std::fs::remove_file(&path);
}

#[test]
fn live_activity_lifecycle_and_disabled_state() {
    struct Bridge {
        next: Mutex<u32>,
        calls: Mutex<Vec<String>>,
    }
    impl LiveActivityBridge for Bridge {
        fn start(
            &self,
            payload: &LiveActivityPayload,
        ) -> Result<LiveActivityId, LiveActivityError> {
            assert!(payload.validate().is_ok());
            let n = {
                let mut next = self.next.lock().unwrap();
                *next += 1;
                *next
            };
            self.calls.lock().unwrap().push(format!("start:{n}"));
            Ok(LiveActivityId(format!("id-{n}")))
        }
        fn update(&self, id: &LiveActivityId, _state: &str) -> Result<(), LiveActivityError> {
            self.calls.lock().unwrap().push(format!("update:{}", id.0));
            Ok(())
        }
        fn end(
            &self,
            id: &LiveActivityId,
            _final_state: Option<&str>,
        ) -> Result<(), LiveActivityError> {
            self.calls.lock().unwrap().push(format!("end:{}", id.0));
            Ok(())
        }
    }
    let bridge = Bridge {
        next: Mutex::new(0),
        calls: Mutex::new(Vec::new()),
    };
    let payload = LiveActivityPayload {
        activity_type: "Timer".to_owned(),
        state_json: "{\"remaining\":10}".to_owned(),
    };
    let encoded = payload.encode().unwrap();
    assert!(encoded.contains("\"activity_type\":\"Timer\""));
    let mut manager = LiveActivityManager::new();
    let id = manager.start(&bridge, &payload, 0, Some(1_000)).unwrap();
    assert_eq!(id.0, "id-1");
    assert_eq!(
        manager.update(&bridge, "{\"remaining\":5}", 2_000),
        Err(LiveActivityError::Expired)
    );
    assert_eq!(manager.start(&bridge, &payload, 0, None).unwrap().0, "id-2");
    manager.end(&bridge, None).unwrap();
    assert_eq!(
        *bridge.calls.lock().unwrap(),
        vec!["start:1", "end:id-1", "start:2", "end:id-2"]
    );

    register_live_activity_bridge(None);
    assert!(
        NativeLiveActivityBridge
            .start(&payload)
            .unwrap_err()
            .is_unsupported()
    );
}

#[test]
fn multi_monitor_dpi_tracks_mixed_scales_and_invalidates_caches() {
    let mut tracker = MonitorScaleTracker::new();
    assert_eq!(tracker.layout_generation(), 0);
    tracker.update_monitors(&[
        MonitorScaleSnapshot::new("builtin", 2.0, 1512, 982),
        MonitorScaleSnapshot::new("external", 1.0, 2560, 1440),
    ]);
    assert_eq!(tracker.text_raster_generation(), 1);
    assert_eq!(
        physical_size_for_fractional_scale(800, 600, tracker.scale_factor("builtin").unwrap()),
        (1600, 1200)
    );
    let events = tracker.enter_monitor(MonitorScaleSnapshot::new("builtin", 1.5, 1512, 982));
    assert!(events.iter().any(|event| matches!(
        event,
        MonitorScaleEvent::ScaleChanged { current, .. } if (*current - 1.5).abs() < 1e-9
    )));
    assert_eq!(tracker.layout_generation(), 2);
    assert_eq!(tracker.text_raster_generation(), 2);
}

#[test]
fn auto_update_drives_check_download_install() {
    let verifier = Verifier(true);
    let installer = FakeUpdater {
        bytes: b"payload".to_vec(),
        outcome: UpdateInstallOutcome::RestartRequired,
        progress: vec![
            UpdateDownloadProgress {
                downloaded_bytes: 3,
                total_bytes: Some(7),
            },
            UpdateDownloadProgress {
                downloaded_bytes: 7,
                total_bytes: Some(7),
            },
        ],
    };
    let mut controller = UpdateController::new();
    assert!(matches!(
        controller.check(&verifier, "1.0.0"),
        UpdateStatus::Available(_)
    ));
    controller
        .set_available_manifest(UpdateManifest {
            version: "2.0.0".to_owned(),
            notes: String::new(),
            url: "https://example.com/app".to_owned(),
            signature: Some("sig".to_owned()),
        })
        .unwrap();
    assert!(matches!(
        controller.download(&verifier, &installer),
        UpdateStatus::ReadyToInstall(_)
    ));
    assert_eq!(
        controller.install(&installer, b"payload"),
        &UpdateStatus::RestartRequired
    );

    let rejecting = Verifier(false);
    let mut controller = UpdateController::new();
    controller.check(&rejecting, "1.0.0");
    controller
        .set_available_manifest(UpdateManifest {
            version: "2.0.0".to_owned(),
            notes: String::new(),
            url: "https://example.com/app".to_owned(),
            signature: None,
        })
        .unwrap();
    assert!(controller.download(&rejecting, &installer).is_failed());
}

#[test]
fn window_effects_report_unsupported_and_clean_up() {
    struct Opacity(Cell<f32>, Cell<usize>);
    impl WindowOpacityBackend for Opacity {
        fn set_window_opacity(&self, alpha: f32) -> Result<(), WindowOpacityError> {
            self.0.set(alpha);
            self.1.set(self.1.get() + 1);
            Ok(())
        }
    }
    struct Hittest(Cell<bool>);
    impl CursorHittestBackend for Hittest {
        fn set_ignore_cursor_events(&self, ignore: bool) -> Result<(), CursorHittestError> {
            self.0.set(ignore);
            Ok(())
        }
    }
    struct Attention(Cell<UserAttentionLevel>);
    impl UserAttentionBackend for Attention {
        fn request_user_attention(
            &self,
            level: UserAttentionLevel,
        ) -> Result<(), UserAttentionError> {
            self.0.set(level);
            Ok(())
        }
    }

    let opacity = Opacity(Cell::new(1.0), Cell::new(0));
    let mut tracker = WindowOpacityTracker::default();
    tracker.apply(&opacity, 0.4).unwrap();
    assert_eq!(opacity.0.get(), 0.4);
    tracker.clear_on_close(&opacity).unwrap();
    assert_eq!(opacity.0.get(), 1.0);
    assert_eq!(tracker.last_opacity(), None);

    let hittest = Hittest(Cell::new(false));
    let mut tracker = CursorHittestTracker::default();
    tracker.apply(&hittest, true).unwrap();
    assert!(hittest.0.get());
    tracker.clear_on_close(&hittest).unwrap();
    assert!(!hittest.0.get());

    let attention = Attention(Cell::new(UserAttentionLevel::None));
    let mut tracker = UserAttentionTracker::new();
    tracker
        .request(&attention, UserAttentionLevel::Critical)
        .unwrap();
    assert_eq!(attention.0.get(), UserAttentionLevel::Critical);
    tracker.clear_on_close(&attention).unwrap();
    assert_eq!(attention.0.get(), UserAttentionLevel::None);

    assert_eq!(
        set_window_opacity(&NoopWindowOpacityBackend, 0.5).unwrap_err(),
        WindowOpacityError::Unsupported
    );
    assert_eq!(
        set_ignore_cursor_events(&NoopCursorHittestBackend, true).unwrap_err(),
        CursorHittestError::Unsupported
    );
    assert_eq!(
        request_user_attention(&NoopUserAttentionBackend, UserAttentionLevel::Informational),
        Err(UserAttentionError::Unsupported)
    );
}

#[test]
fn haptics_gamepad_audio_and_media_controls_validate_events() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    register_host_haptic_handler(move |style| sink.lock().unwrap().push(style));
    trigger_haptic_with(HapticStyle::Success, &NativeHapticBackend);
    #[cfg(target_os = "macos")]
    assert_eq!(*seen.lock().unwrap(), vec![HapticStyle::Success]);

    let mut queue = GamepadNavQueue::new().with_repeat_interval_ms(50);
    queue.handle_button_press(GamepadButton::South);
    assert_eq!(
        queue.handle_stick(0.0, -0.9, 0),
        Some(GamepadNavCommand::FocusUp)
    );
    assert_eq!(queue.handle_stick(0.0, -0.9, 10), None);
    assert_eq!(
        queue.handle_stick(0.0, -0.9, 60),
        Some(GamepadNavCommand::FocusUp)
    );
    assert_eq!(queue.poll_command(), Some(GamepadNavCommand::Activate));
    assert_eq!(queue.poll_command(), Some(GamepadNavCommand::FocusUp));
    assert_eq!(queue.poll_command(), Some(GamepadNavCommand::FocusUp));

    let mut interruption = AudioInterruptionTracker::new();
    assert_eq!(interruption.handle(AudioInterruption::Began), Some(false));
    assert_eq!(interruption.handle(AudioInterruption::Ended), Some(true));

    report_audio_output_route(AudioOutputRoute::WiredHeadphones);
    let mut routes = AudioRouteTracker::new(AudioOutputRoute::Speaker);
    assert_eq!(
        routes.poll_native().unwrap().current,
        AudioOutputRoute::WiredHeadphones
    );
    report_audio_output_route(AudioOutputRoute::Speaker);
    assert!(routes.poll_native().unwrap().became_noisy());

    let backend = native_media_controls_backend();
    let mut controller = MediaControlsController::new();
    controller.set_playback_state(MediaPlaybackState::Playing, Some(0), &backend);
    backend.push_command(MediaCommand::Pause);
    backend.push_command(MediaCommand::SeekToMs(1_000));
    assert_eq!(
        controller.drain_commands(&backend),
        vec![MediaControlEffect::Pause, MediaControlEffect::SeekTo(1_000)]
    );
    assert_eq!(controller.playback_state(), MediaPlaybackState::Paused);
    assert_eq!(controller.position_ms(), Some(1_000));
}

#[test]
fn system_bars_and_orientation_use_host_handlers_with_fallbacks() {
    #[cfg(not(target_os = "ios"))]
    {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        register_host_system_bars_handler(move |style| {
            sink.lock().unwrap().push(style);
            Ok(())
        });
        assert!(set_system_bars(SystemBarStyle::DarkContent).is_ok());
        assert!(set_system_bars(SystemBarStyle::Hidden).is_ok());
        *seen.lock().unwrap() = Vec::new();

        let light_source = r#"
app LightBars {
  theme { mode: light; }
  window { title: "Light" size: 320, 200 min_size: 160, 100 }
  view { Text("Light") }
}
"#;
        let dark_source = r#"
app DarkBars {
  theme { mode: dark; }
  window { title: "Dark" size: 320, 200 min_size: 160, 100 }
  view { Text("Dark") }
}
"#;
        let mut light = ame_ui::lang::compile("light_bars.ame", light_source).expect("light");
        light.sync_environment_tokens();
        light.sync_environment_tokens();
        assert_eq!(*seen.lock().unwrap(), vec![SystemBarStyle::DarkContent]);
        let mut dark = ame_ui::lang::compile("dark_bars.ame", dark_source).expect("dark");
        dark.sync_environment_tokens();
        assert_eq!(
            *seen.lock().unwrap(),
            vec![SystemBarStyle::DarkContent, SystemBarStyle::LightContent]
        );

        register_host_orientation_handler(|orientation| {
            if orientation == ScreenOrientation::Portrait {
                Ok(())
            } else {
                Err("unsupported".to_string())
            }
        });
        assert!(set_preferred_orientation(ScreenOrientation::Portrait).is_ok());
        assert!(set_preferred_orientation(ScreenOrientation::Landscape).is_err());
    }
}

#[test]
fn mobile_host_hooks_forward_and_fall_back_to_unsupported() {
    // Initial state: no host adapter registered, all hooks report Unsupported.
    let biometric = NativeBiometricBackend;
    assert_eq!(biometric.capability(), BiometricCapability::Unavailable);
    assert_eq!(
        authenticate_biometric_with("Unlock", &biometric),
        BiometricOutcome::Unavailable
    );

    let scanner = NativeBarcodeScannerBackend;
    assert!(
        scanner
            .start_scan(&[BarcodeFormat::QrCode])
            .unwrap_err()
            .is_unsupported()
    );
    assert!(scanner.stop_scan().unwrap_err().is_unsupported());
    assert_eq!(scanner.poll_result(), None);

    let widget = NativeHomeWidgetBridge;
    assert!(widget.set_value("k", "v").unwrap_err().is_unsupported());
    assert!(widget.get_value("k").unwrap_err().is_unsupported());
    assert!(widget.remove_value("k").unwrap_err().is_unsupported());
    assert!(widget.reload(None).unwrap_err().is_unsupported());

    let camera = NativeCameraBackend;
    assert_eq!(
        camera.start_preview(CameraFacing::Front),
        Err(CameraError::Unsupported)
    );
    assert_eq!(camera.capture_photo(), Err(CameraError::Unsupported));
    assert_eq!(camera.stop(), CameraState::Stopped);

    let player = NativeVideoPlayerBackend;
    assert_eq!(
        player.load("file:///demo.mp4"),
        Err(VideoError::Unsupported)
    );
    assert_eq!(player.set_playing(true), Err(VideoError::Unsupported));
    assert_eq!(player.seek_ms(500), Err(VideoError::Unsupported));

    // Register host adapters and verify forwarding.
    struct FakeBiometric;
    impl BiometricBackend for FakeBiometric {
        fn capability(&self) -> BiometricCapability {
            BiometricCapability::Available
        }
        fn authenticate(&self, reason: &str) -> BiometricOutcome {
            if reason == "Unlock" {
                BiometricOutcome::Success
            } else {
                BiometricOutcome::Failed
            }
        }
    }
    register_host_biometric_backend(Some(Arc::new(FakeBiometric)));
    assert!(biometric.capability().is_available());
    assert_eq!(
        authenticate_biometric_with("Unlock", &biometric),
        BiometricOutcome::Success
    );

    #[derive(Default)]
    struct FakeScanner {
        formats: Mutex<Vec<BarcodeFormat>>,
        result: Mutex<Option<BarcodeResult>>,
    }
    impl BarcodeScannerBackend for FakeScanner {
        fn start_scan(&self, formats: &[BarcodeFormat]) -> Result<(), BarcodeScannerError> {
            *self.formats.lock().unwrap() = formats.to_vec();
            Ok(())
        }
        fn stop_scan(&self) -> Result<(), BarcodeScannerError> {
            Ok(())
        }
        fn poll_result(&self) -> Option<BarcodeResult> {
            self.result.lock().unwrap().clone()
        }
    }
    let fake_scanner = Arc::new(FakeScanner::default());
    *fake_scanner.result.lock().unwrap() = Some(BarcodeResult {
        format: BarcodeFormat::QrCode,
        value: "ameui://ok".to_owned(),
    });
    register_host_barcode_scanner_backend(Some(fake_scanner.clone()));
    scanner
        .start_scan(&[BarcodeFormat::Ean13, BarcodeFormat::QrCode])
        .unwrap();
    assert_eq!(
        *fake_scanner.formats.lock().unwrap(),
        vec![BarcodeFormat::Ean13, BarcodeFormat::QrCode]
    );
    assert_eq!(
        scanner.poll_result(),
        Some(BarcodeResult {
            format: BarcodeFormat::QrCode,
            value: "ameui://ok".to_owned(),
        })
    );
    assert!(scanner.stop_scan().is_ok());

    #[derive(Default)]
    struct FakeWidget {
        store: Mutex<std::collections::BTreeMap<String, String>>,
        reloads: Mutex<Vec<Option<String>>>,
    }
    impl HomeWidgetBridge for FakeWidget {
        fn set_value(&self, key: &str, value: &str) -> Result<(), HomeWidgetError> {
            self.store
                .lock()
                .unwrap()
                .insert(key.to_owned(), value.to_owned());
            Ok(())
        }
        fn get_value(&self, key: &str) -> Result<Option<String>, HomeWidgetError> {
            Ok(self.store.lock().unwrap().get(key).cloned())
        }
        fn remove_value(&self, key: &str) -> Result<(), HomeWidgetError> {
            self.store.lock().unwrap().remove(key);
            Ok(())
        }
        fn reload(&self, widget_kind: Option<&str>) -> Result<(), HomeWidgetError> {
            self.reloads
                .lock()
                .unwrap()
                .push(widget_kind.map(str::to_owned));
            Ok(())
        }
    }
    let fake_widget = Arc::new(FakeWidget::default());
    register_host_home_widget_bridge(Some(fake_widget.clone()));
    set_and_reload(&widget, "headline", "Sunny", Some("WeatherWidget")).unwrap();
    assert_eq!(
        widget.get_value("headline").unwrap(),
        Some("Sunny".to_owned())
    );
    assert_eq!(
        fake_widget.reloads.lock().unwrap().as_slice(),
        &[Some("WeatherWidget".to_owned())]
    );
    widget.remove_value("headline").unwrap();
    assert_eq!(widget.get_value("headline").unwrap(), None);

    #[derive(Default)]
    struct FakeCamera {
        started: Mutex<Vec<CameraFacing>>,
    }
    impl CameraBackend for FakeCamera {
        fn start_preview(&self, facing: CameraFacing) -> Result<CameraState, CameraError> {
            self.started.lock().unwrap().push(facing);
            Ok(CameraState::Previewing)
        }
        fn capture_photo(&self) -> Result<Vec<u8>, CameraError> {
            Ok(vec![1, 2, 3])
        }
        fn stop(&self) -> CameraState {
            CameraState::Stopped
        }
    }
    let fake_camera = Arc::new(FakeCamera::default());
    register_host_camera_backend(Some(fake_camera.clone()));
    assert_eq!(
        camera.start_preview(CameraFacing::Front),
        Ok(CameraState::Previewing)
    );
    assert_eq!(
        *fake_camera.started.lock().unwrap(),
        vec![CameraFacing::Front]
    );
    assert_eq!(camera.capture_photo(), Ok(vec![1, 2, 3]));
    assert_eq!(camera.stop(), CameraState::Stopped);

    struct FakePlayer;
    impl VideoPlayerBackend for FakePlayer {
        fn load(&self, uri: &str) -> Result<PlaybackState, VideoError> {
            if uri.starts_with("file://") {
                Ok(PlaybackState::Playing)
            } else {
                Err(VideoError::InvalidSource)
            }
        }
        fn set_playing(&self, playing: bool) -> Result<PlaybackState, VideoError> {
            Ok(if playing {
                PlaybackState::Playing
            } else {
                PlaybackState::Paused
            })
        }
        fn seek_ms(&self, position_ms: u64) -> Result<u64, VideoError> {
            Ok(position_ms)
        }
    }
    register_host_video_player_backend(Some(Arc::new(FakePlayer)));
    assert_eq!(player.load("file:///demo.mp4"), Ok(PlaybackState::Playing));
    assert_eq!(player.load("bad"), Err(VideoError::InvalidSource));
    assert_eq!(player.set_playing(false), Ok(PlaybackState::Paused));
    assert_eq!(player.seek_ms(750), Ok(750));

    // Clearing the host adapter restores explicit Unsupported fallbacks.
    register_host_biometric_backend(None);
    register_host_barcode_scanner_backend(None);
    register_host_home_widget_bridge(None);
    register_host_camera_backend(None);
    register_host_video_player_backend(None);
    assert_eq!(biometric.capability(), BiometricCapability::Unavailable);
    assert!(
        scanner
            .start_scan(&[BarcodeFormat::QrCode])
            .unwrap_err()
            .is_unsupported()
    );
    assert!(widget.get_value("headline").unwrap_err().is_unsupported());
    assert_eq!(camera.capture_photo(), Err(CameraError::Unsupported));
    assert_eq!(
        player.load("file:///demo.mp4"),
        Err(VideoError::Unsupported)
    );
}

#[test]
fn remaining_tier3_host_hooks_forward_and_fall_back() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    // Unregistered fallbacks.
    let permissions = NativePermissionBackend;
    assert_eq!(
        check_permission_with(Permission::Camera, &permissions),
        PermissionStatus::NotDetermined
    );
    assert_eq!(
        request_permission_with(Permission::Camera, &permissions),
        PermissionStatus::Denied
    );

    let tasks = NativeBackgroundTaskBackend;
    assert!(begin_background_task_with("sync", &tasks).is_err());

    let splash = NativeSplashScreenBackend;
    hold_splash_screen_with(&splash);
    hide_splash_screen_with(&splash);

    let talkback = NativeTalkBackBridge;
    assert!(!talkback.announce("Saved"));
    assert_eq!(talkback.update_nodes(&[]), 0);
    assert!(!talkback.perform_action(1, TalkBackAction::Click));

    let scene = NativeSceneLifecycleBackend;
    assert_eq!(scene.current_phase(), ScenePhase::DidBecomeActive);
    assert_eq!(current_scene_phase(), ScenePhase::DidBecomeActive);

    let webauthn = NativeWebAuthnBackend;
    let challenge = PasskeyChallenge {
        rp_id: "example.com".to_owned(),
        challenge: vec![1, 2, 3, 4],
    };
    assert_eq!(
        webauthn.register(&challenge),
        Err(PasskeyError::Unsupported)
    );
    assert_eq!(
        webauthn.authenticate(&challenge),
        Err(PasskeyError::Unsupported)
    );

    let pip = NativePictureInPictureBackend;
    assert!(!pip.is_supported());
    assert_eq!(pip.state(), PipState::Inactive);
    assert_eq!(
        pip.enter_pip(PipAspectRatio::default()),
        Err(PipError::Unsupported)
    );
    assert_eq!(pip.exit_pip(), Err(PipError::Unsupported));

    let capture = NativeDisplayCaptureBackend;
    assert_eq!(capture_display(&capture, 0), Err(CaptureError::Unsupported));

    let gamepad = NativeGamepadNavBackend;
    assert_eq!(gamepad.poll_command(), None);

    // Register host adapters and verify forwarding.
    struct FakePermissions;
    impl PermissionBackend for FakePermissions {
        fn check(&self, permission: Permission) -> PermissionStatus {
            if permission == Permission::Camera {
                PermissionStatus::Granted
            } else {
                PermissionStatus::NotDetermined
            }
        }
        fn request(&self, _permission: Permission) -> PermissionStatus {
            PermissionStatus::Granted
        }
    }
    register_host_permission_backend(Some(Arc::new(FakePermissions)));
    assert_eq!(
        ensure_permission_with(Permission::Camera, &permissions),
        PermissionStatus::Granted
    );
    assert_eq!(
        ensure_permission_with(Permission::Location, &permissions),
        PermissionStatus::Granted
    );

    #[derive(Default)]
    struct FakeTasks {
        ended: Mutex<Vec<u64>>,
    }
    impl BackgroundTaskBackend for FakeTasks {
        fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
            Ok(BackgroundTaskHandle {
                id: 7,
                name: name.to_owned(),
            })
        }
        fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String> {
            self.ended.lock().unwrap().push(handle.id);
            Ok(())
        }
    }
    let fake_tasks = Arc::new(FakeTasks::default());
    register_host_background_task_backend(Some(fake_tasks.clone()));
    let handle = begin_background_task_with("sync", &tasks).unwrap();
    assert_eq!(handle.id, 7);
    assert_eq!(handle.name, "sync");
    end_background_task_with(&handle, &tasks).unwrap();
    assert_eq!(*fake_tasks.ended.lock().unwrap(), vec![7]);

    #[derive(Default)]
    struct FakeSplash {
        held: AtomicBool,
        calls: AtomicUsize,
    }
    impl SplashScreenBackend for FakeSplash {
        fn hold(&self) {
            self.held.store(true, Ordering::SeqCst);
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
        fn hide(&self) {
            self.held.store(false, Ordering::SeqCst);
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
    }
    let fake_splash = Arc::new(FakeSplash::default());
    register_host_splash_screen_backend(Some(fake_splash.clone()));
    hold_splash_screen();
    assert!(fake_splash.held.load(Ordering::SeqCst));
    hide_splash_screen();
    assert!(!fake_splash.held.load(Ordering::SeqCst));
    assert_eq!(fake_splash.calls.load(Ordering::SeqCst), 2);

    struct FakeTalkBack;
    impl TalkBackBridge for FakeTalkBack {
        fn announce(&self, text: &str) -> bool {
            text == "Saved"
        }
        fn update_nodes(&self, nodes: &[TalkBackNode]) -> usize {
            nodes.len()
        }
        fn perform_action(&self, node_id: u64, action: TalkBackAction) -> bool {
            node_id == 1 && action == TalkBackAction::Click
        }
    }
    register_host_talkback_bridge(Some(Arc::new(FakeTalkBack)));
    let nodes = vec![TalkBackNode {
        id: 1,
        label: "Submit".to_owned(),
        role: "button".to_owned(),
        focusable: true,
    }];
    assert!(talkback.announce("Saved"));
    assert_eq!(talkback.update_nodes(&nodes), 1);
    assert!(talkback.perform_action(1, TalkBackAction::Click));
    assert!(!talkback.perform_action(1, TalkBackAction::Focus));

    struct FakeScene;
    impl SceneLifecycleBackend for FakeScene {
        fn current_phase(&self) -> ScenePhase {
            ScenePhase::DidEnterBackground
        }
    }
    register_host_scene_lifecycle_backend(Some(Arc::new(FakeScene)));
    assert_eq!(scene.current_phase(), ScenePhase::DidEnterBackground);
    assert_eq!(current_scene_phase(), ScenePhase::DidEnterBackground);
    assert!(current_scene_phase().should_suspend_rendering());

    struct FakeWebAuthn;
    impl WebAuthnBackend for FakeWebAuthn {
        fn register(&self, _request: &PasskeyChallenge) -> Result<PasskeyResponse, PasskeyError> {
            Ok(PasskeyResponse {
                credential_id: vec![9],
                payload: b"attestation".to_vec(),
            })
        }
        fn authenticate(
            &self,
            _request: &PasskeyChallenge,
        ) -> Result<PasskeyResponse, PasskeyError> {
            Err(PasskeyError::Cancelled)
        }
    }
    register_host_webauthn_backend(Some(Arc::new(FakeWebAuthn)));
    assert_eq!(
        webauthn.register(&challenge).unwrap().credential_id,
        vec![9]
    );
    assert_eq!(
        webauthn.authenticate(&challenge),
        Err(PasskeyError::Cancelled)
    );

    struct FakePip;
    impl PictureInPictureBackend for FakePip {
        fn is_supported(&self) -> bool {
            true
        }
        fn enter_pip(&self, _aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
            Ok(())
        }
        fn exit_pip(&self) -> Result<(), PipError> {
            Ok(())
        }
        fn state(&self) -> PipState {
            PipState::Active
        }
    }
    register_host_picture_in_picture_backend(Some(Arc::new(FakePip)));
    assert!(pip.is_supported());
    assert_eq!(pip.state(), PipState::Active);
    let ratio = PipAspectRatio::default();
    assert!(enter_pip_validated(&pip, ratio).is_ok());
    assert_eq!(
        enter_pip_validated(
            &pip,
            PipAspectRatio {
                width: 0,
                height: 9,
            },
        ),
        Err(PipError::InvalidAspectRatio)
    );
    assert!(pip.exit_pip().is_ok());

    struct FakeCapture;
    impl DisplayCaptureBackend for FakeCapture {
        fn capture_display(&self, display_id: u32) -> Result<CapturedImage, CaptureError> {
            if display_id == 0 {
                Ok(CapturedImage {
                    width: 1,
                    height: 1,
                    rgba: vec![7, 8, 9, 255],
                })
            } else {
                Err(CaptureError::PermissionDenied)
            }
        }
    }
    register_host_display_capture_backend(Some(Arc::new(FakeCapture)));
    let image = capture_display(&capture, 0).unwrap();
    assert!(image.is_valid());
    assert_eq!(image.rgba, vec![7, 8, 9, 255]);
    assert_eq!(
        capture_display(&capture, 1),
        Err(CaptureError::PermissionDenied)
    );

    #[derive(Default)]
    struct FakeGamepad {
        polls: AtomicUsize,
    }
    impl GamepadNavBackend for FakeGamepad {
        fn poll_command(&self) -> Option<GamepadNavCommand> {
            if self.polls.fetch_add(1, Ordering::SeqCst) == 0 {
                Some(GamepadNavCommand::Activate)
            } else {
                None
            }
        }
    }
    let fake_gamepad = Arc::new(FakeGamepad::default());
    register_host_gamepad_nav_backend(Some(fake_gamepad.clone()));
    assert_eq!(gamepad.poll_command(), Some(GamepadNavCommand::Activate));
    assert_eq!(gamepad.poll_command(), None);
    assert_eq!(fake_gamepad.polls.load(Ordering::SeqCst), 2);

    // Clearing the host adapters restores the explicit fallbacks.
    register_host_permission_backend(None);
    register_host_background_task_backend(None);
    register_host_splash_screen_backend(None);
    register_host_talkback_bridge(None);
    register_host_scene_lifecycle_backend(None);
    register_host_webauthn_backend(None);
    register_host_picture_in_picture_backend(None);
    register_host_display_capture_backend(None);
    register_host_gamepad_nav_backend(None);

    assert_eq!(
        check_permission_with(Permission::Camera, &permissions),
        PermissionStatus::NotDetermined
    );
    assert!(begin_background_task_with("sync", &tasks).is_err());
    assert!(!talkback.announce("Saved"));
    assert_eq!(current_scene_phase(), ScenePhase::DidBecomeActive);
    assert_eq!(
        webauthn.register(&challenge),
        Err(PasskeyError::Unsupported)
    );
    assert!(!pip.is_supported());
    assert_eq!(capture_display(&capture, 0), Err(CaptureError::Unsupported));
    assert_eq!(gamepad.poll_command(), None);
}
