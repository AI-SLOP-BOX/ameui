//! Opt-in device motion and ambient sensor API contract.
//!
//! Covers accelerometer, gyroscope, magnetometer, and ambient light readings
//! (`CoreMotion` on iOS, `SensorManager` on Android) with lifecycle pause/resume.

use std::sync::{Arc, RwLock};

#[cfg(target_os = "ios")]
#[path = "../host/mobile_ios.rs"]
pub(crate) mod mobile_ios;

/// Supported motion and environmental sensor kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensorKind {
    Accelerometer,
    Gyroscope,
    Magnetometer,
    AmbientLight,
}

impl SensorKind {
    /// Returns `true` when samples from this sensor are 3-axis vectors.
    #[must_use]
    pub const fn is_vector3(self) -> bool {
        matches!(
            self,
            Self::Accelerometer | Self::Gyroscope | Self::Magnetometer
        )
    }

    /// Canonical lowercase identifier for diagnostics and serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accelerometer => "accelerometer",
            Self::Gyroscope => "gyroscope",
            Self::Magnetometer => "magnetometer",
            Self::AmbientLight => "ambient_light",
        }
    }
}

/// Latest sample reading from a device sensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SensorReading {
    Vec3 { x: f32, y: f32, z: f32 },
    Lux(f32),
}

impl SensorReading {
    /// Returns `true` when all numeric components in this reading are finite.
    #[must_use]
    pub const fn is_finite(&self) -> bool {
        match *self {
            Self::Vec3 { x, y, z } => x.is_finite() && y.is_finite() && z.is_finite(),
            Self::Lux(lux) => lux.is_finite(),
        }
    }

    /// Returns the Euclidean magnitude for finite `Vec3` samples.
    #[must_use]
    pub fn magnitude(&self) -> Option<f32> {
        match *self {
            Self::Vec3 { x, y, z } if x.is_finite() && y.is_finite() && z.is_finite() => {
                let x = f64::from(x);
                let y = f64::from(y);
                let z = f64::from(z);
                let magnitude = (x * x + y * y + z * z).sqrt();
                (magnitude <= f64::from(f32::MAX)).then_some(magnitude as f32)
            }
            _ => None,
        }
    }
}

/// Errors reported by a device sensor backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SensorError {
    /// Requested sensor is unavailable on the current device or platform.
    Unsupported,
    /// Motion/sensor permission was denied by the user or OS policy.
    PermissionDenied,
    /// Host backend returned an error description.
    Backend(String),
}

impl SensorError {
    /// Returns `true` when the requested sensor is unsupported.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when sensor permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for subscribing to motion and ambient sensors.
pub trait DeviceSensorBackend {
    /// Starts updates for `kind`.
    fn subscribe(&self, kind: SensorKind) -> Result<(), SensorError>;

    /// Pauses updates for `kind` (e.g. when the app backgrounds).
    fn pause(&self, kind: SensorKind) -> Result<(), SensorError>;

    /// Resumes updates for `kind`.
    fn resume(&self, kind: SensorKind) -> Result<(), SensorError>;

    /// Returns the most recent reading for `kind`, if available.
    fn latest(&self, kind: SensorKind) -> Option<SensorReading>;

    /// Stops updates for `kind` and releases its subscription.
    fn unsubscribe(&self, kind: SensorKind) -> Result<(), SensorError> {
        self.pause(kind)
    }
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopDeviceSensorBackend;

impl DeviceSensorBackend for NoopDeviceSensorBackend {
    fn subscribe(&self, _kind: SensorKind) -> Result<(), SensorError> {
        Err(SensorError::Unsupported)
    }

    fn pause(&self, _kind: SensorKind) -> Result<(), SensorError> {
        Err(SensorError::Unsupported)
    }

    fn resume(&self, _kind: SensorKind) -> Result<(), SensorError> {
        Err(SensorError::Unsupported)
    }

    fn latest(&self, _kind: SensorKind) -> Option<SensorReading> {
        None
    }
}

type HostSensorBackend = Arc<dyn DeviceSensorBackend + Send + Sync>;

static SENSOR_HOST_BACKEND: RwLock<Option<HostSensorBackend>> = RwLock::new(None);

/// Registers a platform host sensor bridge (`CoreMotion` / Android `SensorManager`).
pub fn set_device_sensor_host_backend(backend: HostSensorBackend) {
    if let Ok(mut guard) = SENSOR_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered host sensor bridge.
pub fn clear_device_sensor_host_backend() {
    if let Ok(mut guard) = SENSOR_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered host sensor bridge, if any.
#[must_use]
pub fn device_sensor_host_backend() -> Option<HostSensorBackend> {
    SENSOR_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns `true` when the current target has native motion sensors.
#[must_use]
pub const fn device_sensors_platform_supported() -> bool {
    cfg!(any(target_os = "ios", target_os = "android"))
}

/// Returns `true` when `kind` has a native platform implementation on the
/// current target. iOS exposes `CoreMotion` for the three motion sensors but
/// has no public ambient-light (lux) API; Android `SensorManager` supports all
/// four kinds (via the reference `AmeDeviceSensors` host adapter).
/// Returns `true` when iOS `CoreMotion` exposes this sensor kind. iOS has no
/// public lux API, so `AmbientLight` is unsupported on iOS targets.
#[must_use]
pub const fn ios_core_motion_supports(kind: SensorKind) -> bool {
    !matches!(kind, SensorKind::AmbientLight)
}

#[must_use]
pub const fn sensor_kind_native_supported(kind: SensorKind) -> bool {
    #[cfg(target_os = "ios")]
    {
        ios_core_motion_supports(kind)
    }
    #[cfg(target_os = "android")]
    {
        let _ = kind;
        true
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        let _ = kind;
        false
    }
}

/// Native device sensor backend.
///
/// - iOS: `CoreMotion` (`CMMotionManager`) for accelerometer, gyroscope, and
///   magnetometer; `AmbientLight` returns [`SensorError::Unsupported`].
/// - Android: delegates to the registered `SensorManager` host bridge.
/// - Desktop/web: returns [`SensorError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeDeviceSensorBackend;

impl DeviceSensorBackend for NativeDeviceSensorBackend {
    fn subscribe(&self, kind: SensorKind) -> Result<(), SensorError> {
        if let Some(host) = device_sensor_host_backend() {
            return host.subscribe(kind);
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::sensors::subscribe(kind);
        }
        #[cfg(target_os = "android")]
        {
            if !sensor_kind_native_supported(kind) {
                return Err(SensorError::Unsupported);
            }
            return Err(SensorError::Backend(
                "device sensor host bridge is not registered".to_owned(),
            ));
        }
        #[cfg(not(any(target_os = "ios", target_os = "android")))]
        {
            if sensor_kind_native_supported(kind) {
                Err(SensorError::Backend(
                    "device sensor host bridge is not registered".to_owned(),
                ))
            } else {
                Err(SensorError::Unsupported)
            }
        }
    }

    fn pause(&self, kind: SensorKind) -> Result<(), SensorError> {
        if let Some(host) = device_sensor_host_backend() {
            return host.pause(kind);
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::sensors::pause(kind);
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = kind;
            Err(SensorError::Unsupported)
        }
    }

    fn resume(&self, kind: SensorKind) -> Result<(), SensorError> {
        if let Some(host) = device_sensor_host_backend() {
            return host.resume(kind);
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::sensors::resume(kind);
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = kind;
            Err(SensorError::Unsupported)
        }
    }

    fn latest(&self, kind: SensorKind) -> Option<SensorReading> {
        if let Some(reading) = device_sensor_host_backend().and_then(|host| host.latest(kind)) {
            return Some(reading);
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::sensors::latest(kind);
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = kind;
            None
        }
    }

    fn unsubscribe(&self, kind: SensorKind) -> Result<(), SensorError> {
        if let Some(host) = device_sensor_host_backend() {
            return host.unsubscribe(kind);
        }
        #[cfg(target_os = "ios")]
        {
            return crate::platform::device_sensors::mobile_ios::sensors::pause(kind);
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = kind;
            Err(SensorError::Unsupported)
        }
    }
}

/// App foreground/background lifecycle for sensor subscriptions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorLifecycle {
    Foreground,
    Background,
}

/// Deterministic per-sensor sampling throttle driven by caller-supplied milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SensorSampleThrottle {
    min_interval_ms: u64,
    last_emitted_ms: Option<u64>,
}

impl SensorSampleThrottle {
    /// Creates a throttle that emits at most once per `min_interval_ms`.
    #[must_use]
    pub const fn new(min_interval_ms: u64) -> Self {
        Self {
            min_interval_ms,
            last_emitted_ms: None,
        }
    }

    /// Returns `true` and records `now_ms` when a sample may be emitted.
    pub fn should_emit(&mut self, now_ms: u64) -> bool {
        if let Some(last) = self.last_emitted_ms {
            if now_ms < last.saturating_add(self.min_interval_ms) {
                return false;
            }
        }
        self.last_emitted_ms = Some(now_ms);
        true
    }

    /// Clears the last emitted timestamp so the next sample emits immediately.
    pub fn reset(&mut self) {
        self.last_emitted_ms = None;
    }

    /// Returns the minimum interval between emitted samples.
    #[must_use]
    pub const fn min_interval_ms(&self) -> u64 {
        self.min_interval_ms
    }
}

#[derive(Clone, Copy, Debug)]
struct ActiveSubscription {
    kind: SensorKind,
    paused: bool,
    throttle: SensorSampleThrottle,
}

/// Manages active sensor subscriptions, lifecycle pause/resume, and throttling.
#[derive(Clone, Debug, Default)]
pub struct SensorSubscriptionManager {
    active: Vec<ActiveSubscription>,
}

impl SensorSubscriptionManager {
    /// Creates an empty manager.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribes to `kind` with an optional sampling interval in milliseconds.
    pub fn subscribe(
        &mut self,
        kind: SensorKind,
        min_interval_ms: u64,
        backend: &dyn DeviceSensorBackend,
    ) -> Result<(), SensorError> {
        if self.active.iter().any(|entry| entry.kind == kind) {
            return Ok(());
        }
        backend.subscribe(kind)?;
        self.active.push(ActiveSubscription {
            kind,
            paused: false,
            throttle: SensorSampleThrottle::new(min_interval_ms),
        });
        Ok(())
    }

    /// Unsubscribes from `kind` and asks the backend to stop updates.
    pub fn unsubscribe(
        &mut self,
        kind: SensorKind,
        backend: &dyn DeviceSensorBackend,
    ) -> Result<(), SensorError> {
        if !self.active.iter().any(|entry| entry.kind == kind) {
            return Ok(());
        }
        backend.unsubscribe(kind)?;
        self.active.retain(|entry| entry.kind != kind);
        Ok(())
    }

    /// Pauses all active subscriptions when backgrounded and resumes them on foreground.
    pub fn on_lifecycle_change(
        &mut self,
        lifecycle: SensorLifecycle,
        backend: &dyn DeviceSensorBackend,
    ) -> Result<usize, SensorError> {
        let mut changed = 0;
        for entry in &mut self.active {
            match lifecycle {
                SensorLifecycle::Background if !entry.paused => {
                    backend.pause(entry.kind)?;
                    entry.paused = true;
                    changed += 1;
                }
                SensorLifecycle::Foreground if entry.paused => {
                    backend.resume(entry.kind)?;
                    entry.paused = false;
                    changed += 1;
                }
                _ => {}
            }
        }
        Ok(changed)
    }

    /// Returns a throttled latest reading for a subscribed sensor.
    pub fn sample(
        &mut self,
        kind: SensorKind,
        now_ms: u64,
        backend: &dyn DeviceSensorBackend,
    ) -> Option<SensorReading> {
        let entry = self.active.iter_mut().find(|entry| entry.kind == kind)?;
        if entry.paused {
            return None;
        }
        let reading = backend.latest(kind)?;
        if !reading.is_finite() || !entry.throttle.should_emit(now_ms) {
            return None;
        }
        Some(reading)
    }

    /// Returns the kinds currently subscribed.
    #[must_use]
    pub fn active_sensors(&self) -> Vec<SensorKind> {
        self.active.iter().map(|entry| entry.kind).collect()
    }

    /// Returns `true` when `kind` is subscribed and currently paused.
    #[must_use]
    pub fn is_paused(&self, kind: SensorKind) -> bool {
        self.active
            .iter()
            .find(|entry| entry.kind == kind)
            .is_some_and(|entry| entry.paused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static HOST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn noop_sensor_backend_returns_unsupported() {
        let backend = NoopDeviceSensorBackend;
        assert!(
            backend
                .subscribe(SensorKind::Accelerometer)
                .unwrap_err()
                .is_unsupported()
        );
        assert_eq!(
            backend.pause(SensorKind::Gyroscope),
            Err(SensorError::Unsupported)
        );
        assert_eq!(
            backend.resume(SensorKind::AmbientLight),
            Err(SensorError::Unsupported)
        );
        assert_eq!(backend.latest(SensorKind::Magnetometer), None);
    }

    #[test]
    fn inspects_sensor_kinds_and_readings() {
        assert!(SensorKind::Accelerometer.is_vector3());
        assert!(!SensorKind::AmbientLight.is_vector3());
        assert_eq!(SensorKind::Gyroscope.as_str(), "gyroscope");

        let sample = SensorReading::Vec3 {
            x: 3.0,
            y: 4.0,
            z: 0.0,
        };
        assert!(sample.is_finite());
        assert_eq!(sample.magnitude(), Some(5.0));

        let nan_sample = SensorReading::Vec3 {
            x: f32::NAN,
            y: 0.0,
            z: 0.0,
        };
        assert!(!nan_sample.is_finite());
        assert_eq!(nan_sample.magnitude(), None);

        assert!(SensorReading::Lux(250.0).is_finite());
        assert_eq!(SensorReading::Lux(250.0).magnitude(), None);
    }

    struct MockSensors {
        denied: bool,
        unsupported: Option<SensorKind>,
        subscribed: Mutex<Vec<SensorKind>>,
        paused: Mutex<Vec<SensorKind>>,
        resumed: Mutex<Vec<SensorKind>>,
        unsubscribed: Mutex<Vec<SensorKind>>,
        latest: Mutex<Option<(SensorKind, SensorReading)>>,
    }

    impl MockSensors {
        fn new() -> Self {
            Self {
                denied: false,
                unsupported: None,
                subscribed: Mutex::new(Vec::new()),
                paused: Mutex::new(Vec::new()),
                resumed: Mutex::new(Vec::new()),
                unsubscribed: Mutex::new(Vec::new()),
                latest: Mutex::new(None),
            }
        }
    }

    impl DeviceSensorBackend for MockSensors {
        fn subscribe(&self, kind: SensorKind) -> Result<(), SensorError> {
            if self.denied {
                return Err(SensorError::PermissionDenied);
            }
            if self.unsupported == Some(kind) {
                return Err(SensorError::Unsupported);
            }
            self.subscribed.lock().unwrap().push(kind);
            Ok(())
        }
        fn pause(&self, kind: SensorKind) -> Result<(), SensorError> {
            self.paused.lock().unwrap().push(kind);
            Ok(())
        }
        fn resume(&self, kind: SensorKind) -> Result<(), SensorError> {
            self.resumed.lock().unwrap().push(kind);
            Ok(())
        }
        fn latest(&self, kind: SensorKind) -> Option<SensorReading> {
            self.latest
                .lock()
                .unwrap()
                .as_ref()
                .filter(|(stored, _)| *stored == kind)
                .map(|(_, reading)| *reading)
        }
        fn unsubscribe(&self, kind: SensorKind) -> Result<(), SensorError> {
            self.unsubscribed.lock().unwrap().push(kind);
            Ok(())
        }
    }

    #[test]
    fn throttle_limits_sampling_rate() {
        let mut throttle = SensorSampleThrottle::new(100);
        assert_eq!(throttle.min_interval_ms(), 100);
        assert!(throttle.should_emit(0));
        assert!(!throttle.should_emit(50));
        assert!(!throttle.should_emit(99));
        assert!(throttle.should_emit(100));
        assert!(throttle.should_emit(250));
        throttle.reset();
        assert!(throttle.should_emit(255));
    }

    #[test]
    fn manager_throttles_samples_and_pauses_on_background() {
        let backend = MockSensors::new();
        *backend.latest.lock().unwrap() = Some((
            SensorKind::Accelerometer,
            SensorReading::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 9.8,
            },
        ));
        let mut manager = SensorSubscriptionManager::new();
        manager
            .subscribe(SensorKind::Accelerometer, 50, &backend)
            .unwrap();
        assert_eq!(manager.active_sensors(), vec![SensorKind::Accelerometer]);

        assert!(
            manager
                .sample(SensorKind::Accelerometer, 0, &backend)
                .is_some()
        );
        assert!(
            manager
                .sample(SensorKind::Accelerometer, 25, &backend)
                .is_none()
        );
        assert!(
            manager
                .sample(SensorKind::Accelerometer, 50, &backend)
                .is_some()
        );

        assert_eq!(
            manager
                .on_lifecycle_change(SensorLifecycle::Background, &backend)
                .unwrap(),
            1
        );
        assert!(manager.is_paused(SensorKind::Accelerometer));
        assert!(
            manager
                .sample(SensorKind::Accelerometer, 500, &backend)
                .is_none()
        );
        assert_eq!(
            manager
                .on_lifecycle_change(SensorLifecycle::Background, &backend)
                .unwrap(),
            0
        );
        assert_eq!(
            manager
                .on_lifecycle_change(SensorLifecycle::Foreground, &backend)
                .unwrap(),
            1
        );
        assert!(!manager.is_paused(SensorKind::Accelerometer));
        assert_eq!(
            backend.paused.lock().unwrap().as_slice(),
            &[SensorKind::Accelerometer]
        );
        assert_eq!(
            backend.resumed.lock().unwrap().as_slice(),
            &[SensorKind::Accelerometer]
        );

        manager
            .unsubscribe(SensorKind::Accelerometer, &backend)
            .unwrap();
        assert!(manager.active_sensors().is_empty());
        assert_eq!(
            backend.unsubscribed.lock().unwrap().as_slice(),
            &[SensorKind::Accelerometer]
        );
    }

    #[test]
    fn unsupported_sensor_and_permission_failures_surface_errors() {
        let mut unsupported = MockSensors::new();
        unsupported.unsupported = Some(SensorKind::AmbientLight);
        let mut manager = SensorSubscriptionManager::new();
        assert!(
            manager
                .subscribe(SensorKind::AmbientLight, 10, &unsupported)
                .unwrap_err()
                .is_unsupported()
        );
        assert!(manager.active_sensors().is_empty());

        let mut denied = MockSensors::new();
        denied.denied = true;
        assert!(
            manager
                .subscribe(SensorKind::Gyroscope, 10, &denied)
                .unwrap_err()
                .is_permission_denied()
        );
        assert!(manager.active_sensors().is_empty());
    }

    #[test]
    fn host_bridge_routes_subscriptions_and_lifecycle() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_device_sensor_host_backend();
        let mock = Arc::new(MockSensors::new());
        set_device_sensor_host_backend(Arc::clone(&mock) as HostSensorBackend);

        *mock.latest.lock().unwrap() = Some((
            SensorKind::Gyroscope,
            SensorReading::Vec3 {
                x: 1.0,
                y: 2.0,
                z: 2.0,
            },
        ));
        let native = NativeDeviceSensorBackend;
        native.subscribe(SensorKind::Gyroscope).unwrap();
        assert_eq!(
            native
                .latest(SensorKind::Gyroscope)
                .and_then(|r| r.magnitude()),
            Some(3.0)
        );
        native.pause(SensorKind::Gyroscope).unwrap();
        native.resume(SensorKind::Gyroscope).unwrap();
        native.unsubscribe(SensorKind::Gyroscope).unwrap();
        assert_eq!(
            mock.unsubscribed.lock().unwrap().as_slice(),
            &[SensorKind::Gyroscope]
        );

        clear_device_sensor_host_backend();
        let err = native.subscribe(SensorKind::Accelerometer).unwrap_err();
        assert!(err.is_unsupported() || matches!(err, SensorError::Backend(_)));
    }
}

#[cfg(test)]
mod throttle_regression_tests {
    use super::*;
    use std::sync::Mutex;

    struct SequenceBackend {
        reading: Mutex<Option<SensorReading>>,
    }

    impl DeviceSensorBackend for SequenceBackend {
        fn subscribe(&self, _kind: SensorKind) -> Result<(), SensorError> {
            Ok(())
        }

        fn pause(&self, _kind: SensorKind) -> Result<(), SensorError> {
            Ok(())
        }

        fn resume(&self, _kind: SensorKind) -> Result<(), SensorError> {
            Ok(())
        }

        fn latest(&self, _kind: SensorKind) -> Option<SensorReading> {
            *self.reading.lock().unwrap()
        }
    }

    #[test]
    fn missing_reading_does_not_consume_throttle_window() {
        let backend = SequenceBackend {
            reading: Mutex::new(None),
        };
        let mut manager = SensorSubscriptionManager::new();
        manager
            .subscribe(SensorKind::Accelerometer, 100, &backend)
            .unwrap();
        assert_eq!(
            manager.sample(SensorKind::Accelerometer, 1_000, &backend),
            None
        );

        *backend.reading.lock().unwrap() = Some(SensorReading::Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        });
        assert!(
            manager
                .sample(SensorKind::Accelerometer, 1_050, &backend)
                .is_some(),
            "a reading arriving inside the interval must still be delivered"
        );
        assert_eq!(
            manager.sample(SensorKind::Accelerometer, 1_120, &backend),
            None,
            "throttle window starts at the delivered sample"
        );
        assert!(
            manager
                .sample(SensorKind::Accelerometer, 1_150, &backend)
                .is_some()
        );
    }

    #[test]
    fn ios_core_motion_maps_three_vector_sensors_and_rejects_ambient_light() {
        assert!(ios_core_motion_supports(SensorKind::Accelerometer));
        assert!(ios_core_motion_supports(SensorKind::Gyroscope));
        assert!(ios_core_motion_supports(SensorKind::Magnetometer));
        assert!(!ios_core_motion_supports(SensorKind::AmbientLight));
    }
}
