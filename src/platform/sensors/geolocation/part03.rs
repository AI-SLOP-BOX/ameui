#[cfg(test)]
mod tests {
    use super::super::*;
    use std::sync::Mutex;

    static HOST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn noop_geolocation_backend_returns_unsupported() {
        let backend = NoopGeolocationBackend;
        let err = backend
            .current_position(LocationAccuracy::Balanced)
            .unwrap_err();
        assert!(err.is_unsupported());
        assert!(!err.is_permission_denied());
        assert!(GeolocationError::PermissionDenied.is_permission_denied());
        assert_eq!(
            backend.start_watching(LocationAccuracy::High),
            Err(GeolocationError::Unsupported)
        );
        assert_eq!(backend.stop_watching(), Err(GeolocationError::Unsupported));
    }

    #[test]
    fn android_accuracy_requires_has_accuracy_flag() {
        assert_eq!(android_accuracy_m(true, 12.5), Some(12.5));
        assert_eq!(android_accuracy_m(false, 0.0), None);
        assert_eq!(android_accuracy_m(true, f32::NAN), None);
        assert_eq!(android_accuracy_m(true, f32::INFINITY), None);
        assert_eq!(android_accuracy_m(true, -1.0), None);
    }

    #[test]
    fn validates_positions_and_computes_distance() {
        let tokyo = GeoPosition {
            latitude_deg: 35.6762,
            longitude_deg: 139.6503,
            accuracy_m: Some(10.0),
        };
        let osaka = GeoPosition {
            latitude_deg: 34.6937,
            longitude_deg: 135.5023,
            accuracy_m: None,
        };
        assert!(tokyo.is_valid());
        assert!(osaka.is_valid());
        let dist_km = tokyo.distance_meters_to(&osaka).unwrap() / 1000.0;
        assert!((390.0..=410.0).contains(&dist_km));

        let invalid = GeoPosition {
            latitude_deg: 91.0,
            longitude_deg: 0.0,
            accuracy_m: None,
        };
        assert!(!invalid.is_valid());
        assert_eq!(tokyo.distance_meters_to(&invalid), None);
    }

    const TOKYO: GeoPosition = GeoPosition {
        latitude_deg: 35.6762,
        longitude_deg: 139.6503,
        accuracy_m: Some(10.0),
    };

    struct MockLocation {
        permission: Mutex<PermissionStatus>,
        requested_permissions: Mutex<usize>,
        position: Mutex<Result<GeoPosition, GeolocationError>>,
        watch_started: Mutex<Vec<LocationAccuracy>>,
        watch_stopped: Mutex<usize>,
        updates: Mutex<Vec<GeoPosition>>,
    }

    impl MockLocation {
        fn new(permission: PermissionStatus) -> Self {
            Self {
                permission: Mutex::new(permission),
                requested_permissions: Mutex::new(0),
                position: Mutex::new(Ok(TOKYO)),
                watch_started: Mutex::new(Vec::new()),
                watch_stopped: Mutex::new(0),
                updates: Mutex::new(Vec::new()),
            }
        }
    }

    impl GeolocationBackend for MockLocation {
        fn current_position(
            &self,
            _accuracy: LocationAccuracy,
        ) -> Result<GeoPosition, GeolocationError> {
            self.position.lock().unwrap().clone()
        }
        fn start_watching(&self, accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
            self.watch_started.lock().unwrap().push(accuracy);
            Ok(())
        }
        fn stop_watching(&self) -> Result<(), GeolocationError> {
            *self.watch_stopped.lock().unwrap() += 1;
            Ok(())
        }
        fn permission_status(&self) -> PermissionStatus {
            *self.permission.lock().unwrap()
        }
        fn request_permission(&self) -> PermissionStatus {
            *self.requested_permissions.lock().unwrap() += 1;
            let mut permission = self.permission.lock().unwrap();
            if *permission == PermissionStatus::NotDetermined {
                *permission = PermissionStatus::Granted;
            }
            *permission
        }
        fn poll_position(&self) -> Option<GeoPosition> {
            let mut updates = self.updates.lock().unwrap();
            if updates.is_empty() {
                None
            } else {
                Some(updates.remove(0))
            }
        }
    }

    #[test]
    fn denied_permission_blocks_one_shot_and_watching() {
        let backend = MockLocation::new(PermissionStatus::Denied);
        let mut session = GeolocationSession::new(LocationSamplePolicy::default());
        assert_eq!(
            session.request_position(LocationAccuracy::High, 0, &backend),
            Err(GeolocationError::PermissionDenied)
        );
        assert_eq!(
            session.start_watching(LocationAccuracy::Low, &backend),
            Err(GeolocationError::PermissionDenied)
        );
        assert!(!session.is_watching());
        assert!(backend.watch_started.lock().unwrap().is_empty());
    }

    #[test]
    fn not_determined_prompts_once_and_nondeterministic_errors_propagate() {
        let backend = MockLocation::new(PermissionStatus::NotDetermined);
        let mut session = GeolocationSession::new(LocationSamplePolicy::default());
        assert_eq!(
            session
                .request_position(LocationAccuracy::Balanced, 0, &backend)
                .unwrap(),
            TOKYO
        );
        assert_eq!(*backend.requested_permissions.lock().unwrap(), 1);

        *backend.position.lock().unwrap() = Err(GeolocationError::Unavailable);
        assert_eq!(
            session.request_position(LocationAccuracy::Low, 10, &backend),
            Err(GeolocationError::Unavailable)
        );
    }

    #[test]
    fn timeout_and_stale_location_behavior() {
        let policy = LocationSamplePolicy::new(100, 500);
        let mut session = GeolocationSession::new(policy);
        session.begin_one_shot(1000);
        assert!(!session.is_timed_out(1100));
        assert!(session.is_timed_out(1101));
        session.finish_one_shot();
        assert!(!session.is_timed_out(5000));

        session
            .record_fix(LocationFix {
                position: TOKYO,
                timestamp_ms: 2000,
            })
            .unwrap();
        assert_eq!(session.fresh_position(2500), Some(TOKYO));
        assert_eq!(session.fresh_position(2501), None);
        assert_eq!(session.cached_position(), Some(TOKYO));
        assert!(policy.is_stale(0, 501));
        assert!(!policy.is_stale(0, 500));

        let invalid = GeoPosition {
            latitude_deg: f64::NAN,
            longitude_deg: 0.0,
            accuracy_m: None,
        };
        assert!(
            session
                .record_fix(LocationFix {
                    position: invalid,
                    timestamp_ms: 2000,
                })
                .is_err()
        );
        assert_eq!(session.cached_position(), Some(TOKYO));
    }

    #[test]
    fn continuous_updates_poll_and_drop_invalid_fixes() {
        let backend = MockLocation::new(PermissionStatus::Granted);
        let mut session = GeolocationSession::new(LocationSamplePolicy::default());
        assert_eq!(
            session.start_watching(LocationAccuracy::High, &backend),
            Ok(())
        );
        assert!(session.is_watching());
        assert_eq!(
            backend.watch_started.lock().unwrap().as_slice(),
            &[LocationAccuracy::High]
        );

        let osaka = GeoPosition {
            latitude_deg: 34.6937,
            longitude_deg: 135.5023,
            accuracy_m: Some(5.0),
        };
        backend.updates.lock().unwrap().push(TOKYO);
        backend.updates.lock().unwrap().push(GeoPosition {
            latitude_deg: 999.0,
            longitude_deg: 0.0,
            accuracy_m: None,
        });
        backend.updates.lock().unwrap().push(osaka);

        assert_eq!(session.poll_update(100, &backend), Some(TOKYO));
        assert_eq!(session.poll_update(200, &backend), None);
        assert_eq!(session.poll_update(300, &backend), Some(osaka));
        assert_eq!(session.fresh_position(350), Some(osaka));
        assert_eq!(session.stop_watching(&backend), Ok(()));
        assert!(!session.is_watching());
        assert_eq!(*backend.watch_stopped.lock().unwrap(), 1);
        assert_eq!(session.poll_update(400, &backend), None);
    }

    #[test]
    fn host_bridge_routes_permission_and_accuracy() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_geolocation_host_backend();

        let mock = Arc::new(MockLocation::new(PermissionStatus::Granted));
        set_geolocation_host_backend(Arc::clone(&mock) as HostGeolocationBackend);

        assert_eq!(
            request_native_position(LocationAccuracy::High).unwrap(),
            TOKYO
        );
        start_native_location_watch(LocationAccuracy::Low).unwrap();
        assert_eq!(
            mock.watch_started.lock().unwrap().as_slice(),
            &[LocationAccuracy::Low]
        );
        stop_native_location_watch().unwrap();
        assert_eq!(LocationAccuracy::High.as_str(), "high");

        *mock.permission.lock().unwrap() = PermissionStatus::Denied;
        assert_eq!(
            request_native_position(LocationAccuracy::Balanced),
            Err(GeolocationError::PermissionDenied)
        );

        clear_geolocation_host_backend();
        let err = request_native_position(LocationAccuracy::High);
        assert!(err.is_err());
    }
}

#[cfg(test)]
mod timeout_regression_tests {
    use super::super::*;
    use std::sync::Mutex;

    struct SlowBackend {
        delay: std::time::Duration,
        calls: Mutex<usize>,
    }

    impl GeolocationBackend for SlowBackend {
        fn current_position(
            &self,
            _accuracy: LocationAccuracy,
        ) -> Result<GeoPosition, GeolocationError> {
            *self.calls.lock().unwrap() += 1;
            std::thread::sleep(self.delay);
            Ok(GeoPosition {
                latitude_deg: 35.0,
                longitude_deg: 139.0,
                accuracy_m: Some(5.0),
            })
        }

        fn start_watching(&self, _accuracy: LocationAccuracy) -> Result<(), GeolocationError> {
            Ok(())
        }

        fn stop_watching(&self) -> Result<(), GeolocationError> {
            Ok(())
        }

        fn permission_status(&self) -> PermissionStatus {
            PermissionStatus::Granted
        }
    }

    #[test]
    fn request_position_enforces_timeout_when_backend_exceeds_budget() {
        let backend = SlowBackend {
            delay: std::time::Duration::from_millis(15),
            calls: Mutex::new(0),
        };
        let mut session = GeolocationSession::new(LocationSamplePolicy::new(1, 60_000));
        assert_eq!(
            session.request_position(LocationAccuracy::High, 100, &backend),
            Err(GeolocationError::Timeout)
        );
        assert_eq!(*backend.calls.lock().unwrap(), 1);
        assert_eq!(session.cached_position(), None);
        assert!(!session.is_timed_out(100));

        let fast = SlowBackend {
            delay: std::time::Duration::ZERO,
            calls: Mutex::new(0),
        };
        let mut session = GeolocationSession::new(LocationSamplePolicy::new(1_000, 60_000));
        let position = session
            .request_position(LocationAccuracy::Balanced, 200, &fast)
            .unwrap();
        assert_eq!(position.latitude_deg, 35.0);
        assert_eq!(session.fresh_position(201), Some(position));
    }

    #[test]
    fn mobile_geolocation_helpers_map_platform_values() {
        use crate::platform::geolocation::{
            android_location_provider, ios_location_accuracy_value,
        };
        assert_eq!(ios_location_accuracy_value(LocationAccuracy::Low), 1000.0);
        assert_eq!(
            ios_location_accuracy_value(LocationAccuracy::Balanced),
            100.0
        );
        assert_eq!(ios_location_accuracy_value(LocationAccuracy::High), -1.0);
        assert_eq!(android_location_provider(LocationAccuracy::High), "gps");
        assert_eq!(android_location_provider(LocationAccuracy::Low), "network");
    }
}
