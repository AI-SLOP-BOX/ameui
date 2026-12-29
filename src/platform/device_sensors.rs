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
    /// Host backend returned an error description.
    Backend(String),
}

impl SensorError {
    /// Returns `true` when the requested sensor is unsupported.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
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
}
