use super::*;

#[cfg(test)]
mod pip_mode_tests {
    use super::*;

    #[test]
    fn options_validation_and_defaults() {
        let options = PipOptions::default();
        assert!(options.validate().is_ok());
        assert_eq!(options.actions.len(), 3);
        let mut bad = options.clone();
        bad.min_size = Some(PipSize {
            width: 0,
            height: 0,
        });
        assert!(bad.validate().is_err());
        let mut bad_ratio = options;
        bad_ratio.aspect_ratio = PipAspectRatio {
            width: 0,
            height: 9,
        };
        assert_eq!(bad_ratio.validate(), Err(PipError::InvalidAspectRatio));
    }

    #[test]
    fn floating_backend_lifecycle_and_events() {
        let backend = FloatingPipBackend::new();
        assert!(backend.is_supported());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = seen.clone();
        backend.set_event_listener(Some(std::sync::Arc::new(move |event| {
            sink.lock().unwrap().push(event);
        })));
        backend.enter_pip(PipAspectRatio::default()).unwrap();
        assert_eq!(backend.state(), PipState::Active);
        assert!(backend.enter_pip(PipAspectRatio::default()).is_err());
        backend.dispatch_action(PipAction::PlayPause).unwrap();
        backend.dispatch_action(PipAction::Close).unwrap();
        assert!(
            backend
                .dispatch_action(PipAction::Custom("x".into()))
                .is_err()
        );
        backend.exit_pip().unwrap();
        assert_eq!(backend.state(), PipState::Inactive);
        let seen = seen.lock().unwrap();
        assert_eq!(
            *seen,
            vec![
                PipEvent::StateChanged(PipState::Active),
                PipEvent::PlayPause,
                PipEvent::CloseRequested,
                PipEvent::StateChanged(PipState::Inactive),
            ]
        );
    }

    #[test]
    fn floating_backend_listeners_can_reenter_without_deadlock() {
        let backend = std::sync::Arc::new(FloatingPipBackend::new());
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&events);
        let handle = std::sync::Arc::clone(&backend);
        let exited = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        backend.set_event_listener(Some(std::sync::Arc::new(move |event| {
            sink.lock().unwrap().push(event.clone());
            if event == PipEvent::StateChanged(PipState::Active)
                && !exited.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                assert_eq!(handle.state(), PipState::Active);
                handle.exit_pip().unwrap();
            } else if event == PipEvent::CloseRequested {
                assert_eq!(handle.state(), PipState::Active);
            }
        })));
        backend.enter_pip(PipAspectRatio::default()).unwrap();
        assert_eq!(backend.state(), PipState::Inactive);
        backend.enter_pip(PipAspectRatio::default()).unwrap();
        backend.dispatch_action(PipAction::Close).unwrap();
        assert_eq!(
            *events.lock().unwrap(),
            vec![
                PipEvent::StateChanged(PipState::Active),
                PipEvent::StateChanged(PipState::Inactive),
                PipEvent::StateChanged(PipState::Active),
                PipEvent::CloseRequested,
            ]
        );
    }

    #[test]
    fn linux_presentation_fallback_policy() {
        assert_eq!(
            linux_pip_presentation(false, false),
            PipPresentation::NativeWindow
        );
        assert_eq!(
            linux_pip_presentation(true, false),
            PipPresentation::InAppOverlay
        );
        assert_eq!(
            linux_pip_presentation(true, true),
            PipPresentation::NativeWindow
        );
    }

    #[test]
    fn floating_window_snaps_drags_and_resizes() {
        let mut state = FloatingPipWindowState::new(
            1000.0,
            800.0,
            PipAspectRatio {
                width: 16,
                height: 9,
            },
            320.0,
            PipCorner::BottomRight,
        );
        assert_eq!((state.x, state.y), (664.0, 604.0));
        state.drag_by(-100.0, -100.0, 1000.0, 800.0);
        assert_eq!((state.x, state.y), (564.0, 504.0));
        state.resize(640.0, 1000.0, 800.0);
        assert!((state.height - 360.0).abs() < 0.01);
        state.set_hover(true);
        assert!(state.controls_hit_test(10.0));
        assert!(!state.controls_hit_test(80.0));
        state.snap_to_corner(1000.0, 800.0, PipCorner::TopLeft);
        assert_eq!((state.x, state.y), (16.0, 16.0));
    }

    #[test]
    fn resolve_backend_modes() {
        let native = resolve_pip_backend(PipMode::Native, None, None);
        assert!(!native.is_supported());
        let custom = std::sync::Arc::new(FloatingPipBackend::new());
        let chosen = resolve_pip_backend(PipMode::Custom, Some(custom.clone()), None);
        assert!(chosen.is_supported());
        let auto = resolve_pip_backend(PipMode::Auto, None, None);
        assert_eq!(auto.is_supported(), cfg!(target_os = "linux"));
    }
}

/// C-ABI bridge used by the Swift PiP controller to report delegate callbacks.
#[unsafe(no_mangle)]
pub extern "C" fn ame_pip_report_state(raw: i32) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        report_pip_state(pip_state_from_u8(raw.clamp(0, 3) as u8));
    }));
}

/// C-ABI bridge used by the Swift PiP controller to push lifecycle state.
#[unsafe(no_mangle)]
pub extern "C" fn ame_pip_state_is_active() -> bool {
    pip_state().is_active()
}

#[cfg(test)]
mod native_state_tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn enter_pip_rejects_invalid_aspect_ratio_before_platform() {
        let native = NativePictureInPictureBackend;
        assert_eq!(
            native.enter_pip(PipAspectRatio {
                width: 0,
                height: 9
            }),
            Err(PipError::InvalidAspectRatio)
        );
    }

    #[test]
    fn state_listener_fires_once_per_transition_and_auto_enter_toggles() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        report_pip_state(PipState::Inactive);
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&events);
        set_pip_state_listener(Some(Arc::new(move |state| {
            sink.lock().unwrap().push(state);
        })));
        report_pip_state(PipState::Starting);
        report_pip_state(PipState::Starting);
        report_pip_state(PipState::Active);
        assert_eq!(
            *events.lock().unwrap(),
            vec![PipState::Starting, PipState::Active]
        );
        assert!(native_state_active_for_test());
        report_pip_state(PipState::Inactive);
        set_pip_state_listener(None);
        set_auto_enter_enabled(true);
        assert!(auto_enter_enabled());
        set_auto_enter_enabled(false);
        assert!(!auto_enter_enabled());
    }

    fn native_state_active_for_test() -> bool {
        pip_state().is_active()
    }

    #[test]
    fn android_aspect_ratio_is_clamped_and_reduced() {
        assert_eq!(clamp_android_aspect_ratio(16, 9), Some((16, 9)));
        assert_eq!(clamp_android_aspect_ratio(0, 9), None);
        assert_eq!(clamp_android_aspect_ratio(1080, 1920), Some((9, 16)));
        assert_eq!(clamp_android_aspect_ratio(100, 1000), Some((100, 239)));
        assert_eq!(clamp_android_aspect_ratio(1000, 100), Some((239, 100)));
    }

    #[test]
    fn host_backend_can_re_register_during_callbacks_without_deadlock() {
        struct Reentrant;
        impl PictureInPictureBackend for Reentrant {
            fn is_supported(&self) -> bool {
                register_host_picture_in_picture_backend(None);
                true
            }
            fn enter_pip(&self, _aspect_ratio: PipAspectRatio) -> Result<(), PipError> {
                register_host_picture_in_picture_backend(None);
                Ok(())
            }
            fn exit_pip(&self) -> Result<(), PipError> {
                register_host_picture_in_picture_backend(None);
                Ok(())
            }
            fn state(&self) -> PipState {
                register_host_picture_in_picture_backend(None);
                PipState::Active
            }
            fn enter_pip_with_options(&self, _options: &PipOptions) -> Result<(), PipError> {
                register_host_picture_in_picture_backend(None);
                Ok(())
            }
            fn set_event_listener(&self, _listener: Option<PipEventListener>) {
                register_host_picture_in_picture_backend(None);
            }
            fn dispatch_action(&self, _action: PipAction) -> Result<(), PipError> {
                register_host_picture_in_picture_backend(None);
                Ok(())
            }
        }
        let native = NativePictureInPictureBackend;
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        assert!(native.is_supported());
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native
            .enter_pip(PipAspectRatio {
                width: 16,
                height: 9,
            })
            .unwrap();
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native.exit_pip().unwrap();
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        assert_eq!(native.state(), PipState::Active);
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native
            .enter_pip_with_options(&PipOptions::default())
            .unwrap();
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native.set_event_listener(None);
        register_host_picture_in_picture_backend(Some(Arc::new(Reentrant)));
        native.dispatch_action(PipAction::PlayPause).unwrap();
        register_host_picture_in_picture_backend(None);
    }
}
