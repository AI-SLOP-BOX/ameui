use super::*;

    struct LocaleHostApp {
        config: WindowConfig,
        available: Vec<Locale>,
    }

    impl LocaleHostApp {
        fn new(preference: Option<&str>) -> Self {
            let mut config = WindowConfig::default();
            config.locale = preference.map(str::to_owned);
            Self {
                config,
                available: ["en", "ja-JP", "fr"]
                    .iter()
                    .map(|tag| Locale::parse(tag).expect("test tag parses"))
                    .collect(),
            }
        }
    }

    impl App for LocaleHostApp {
        fn window_config(&self) -> WindowConfig {
            self.config.clone()
        }

        fn available_locales(&self) -> Vec<Locale> {
            self.available.clone()
        }
    }

    #[test]
    fn app_resolved_locale_reflects_host_preference() {
        let app = LocaleHostApp::new(Some("ja_JP.UTF-8"));
        assert_eq!(app.resolved_locale(), Some(Locale::parse("ja-JP").unwrap()));

        let app = LocaleHostApp::new(Some("de-DE;q=0.2,fr-CA;q=0.9"));
        assert_eq!(app.resolved_locale(), Some(Locale::parse("fr").unwrap()));
    }

    #[test]
    fn app_without_locale_preference_keeps_neutral_behavior() {
        let app = LocaleHostApp::new(None);
        assert_eq!(app.resolved_locale(), None);
        assert_eq!(app.theme(), Theme::default());
    }

    struct CursorHostApp {
        icon: Option<winit::window::CursorIcon>,
        named: Option<&'static str>,
        lock: bool,
    }

    impl App for CursorHostApp {
        fn canvas_cursor(&self, _id: &str, _x: f64, _y: f64) -> Option<winit::window::CursorIcon> {
            self.icon
        }

        fn canvas_cursor_spec(
            &self,
            _id: &str,
            _x: f64,
            _y: f64,
        ) -> Option<crate::app::CanvasCursorSpec> {
            self.named
                .map(|name| crate::app::CanvasCursorSpec::Named(name.to_owned()))
                .or_else(|| {
                    self.canvas_cursor(_id, _x, _y)
                        .map(crate::app::CanvasCursorSpec::Icon)
                })
        }

        fn canvas_pointer_lock_requested(&self, id: &str) -> bool {
            self.lock && id == "viewport"
        }
    }

    #[test]
    fn canvas_cursor_spec_default_delegates_to_legacy_canvas_cursor() {
        struct LegacyOnly(Option<winit::window::CursorIcon>);
        impl App for LegacyOnly {
            fn canvas_cursor(
                &self,
                _id: &str,
                _x: f64,
                _y: f64,
            ) -> Option<winit::window::CursorIcon> {
                self.0
            }
        }
        let app = LegacyOnly(Some(winit::window::CursorIcon::Crosshair));
        assert_eq!(
            app.canvas_cursor_spec("viewport", 4.0, 5.0),
            Some(crate::app::CanvasCursorSpec::Icon(
                winit::window::CursorIcon::Crosshair
            ))
        );
        let app = LegacyOnly(None);
        assert_eq!(app.canvas_cursor_spec("viewport", 4.0, 5.0), None);
    }

    #[test]
    fn canvas_hosts_can_request_named_cursor_and_pointer_lock() {
        let app = CursorHostApp {
            icon: None,
            named: Some("orbit"),
            lock: true,
        };
        assert_eq!(
            app.canvas_cursor_spec("viewport", 1.0, 2.0),
            Some(crate::app::CanvasCursorSpec::Named("orbit".to_owned()))
        );
        assert!(app.canvas_pointer_lock_requested("viewport"));
        assert!(!app.canvas_pointer_lock_requested("other"));
    }

    #[test]
    fn canvas_move_coalescing_is_configurable() {
        struct NoCoalesceApp;
        impl App for NoCoalesceApp {
            fn canvas_move_coalescing_ms(&self) -> Option<f64> { None }
        }
        struct PreviewAppStub;
        impl App for PreviewAppStub {}
        assert_eq!(PreviewAppStub.canvas_move_coalescing_ms(), Some(8.0));
        assert_eq!(NoCoalesceApp.canvas_move_coalescing_ms(), None);
    }
