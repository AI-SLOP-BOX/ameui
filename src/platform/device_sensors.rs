//! Opt-in device motion and ambient sensor API contract.
//!
//! Covers accelerometer, gyroscope, magnetometer, and ambient light readings
//! (`CoreMotion` on iOS, `SensorManager` on Android) with lifecycle pause/resume.

/// Supported motion and environmental sensor kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SensorKind {
    Accelerometer,
    Gyroscope,
    Magnetometer,
    AmbientLight,
}

/// Latest sample reading from a device sensor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SensorReading {
    Vec3 { x: f32, y: f32, z: f32 },
    Lux(f32),
}

/// Errors reported by a device sensor backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SensorError {
    /// Requested sensor is unavailable on the current device or platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_sensor_backend_returns_unsupported() {
        let backend = NoopDeviceSensorBackend;
        assert_eq!(
            backend.subscribe(SensorKind::Accelerometer),
            Err(SensorError::Unsupported)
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
}
