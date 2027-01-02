//! Health data contract for Apple HealthKit and Android Health Connect (#2628).
//!
//! The contract is intentionally thin so the heavyweight SDK bindings can live
//! in the optional `ameui-health` plugin crate. Hosts without a binding use
//! [`NoopHealthBackend`].

/// Health metrics supported by the cross-platform contract.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HealthDataType {
    Steps,
    HeartRate,
    Sleep,
    ActiveEnergyBurned,
    BaselineDistanceWalkingRunning,
    BodyMass,
    BloodOxygen,
    /// Plugin-specific identifier (e.g. an `HKQuantityTypeIdentifier*`).
    Custom(String),
}

impl HealthDataType {
    /// Canonical identifier used when bridging to native APIs.
    #[must_use]
    pub fn identifier(&self) -> &str {
        match self {
            Self::Steps => "steps",
            Self::HeartRate => "heart_rate",
            Self::Sleep => "sleep",
            Self::ActiveEnergyBurned => "active_energy_burned",
            Self::BaselineDistanceWalkingRunning => "distance_walking_running",
            Self::BodyMass => "body_mass",
            Self::BloodOxygen => "blood_oxygen",
            Self::Custom(id) => id,
        }
    }

    /// Returns `true` for a non-empty custom identifier.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Custom(id) => {
                !id.trim().is_empty()
                    && id.len() <= 128
                    && id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
            }
            _ => true,
        }
    }
}

/// Global read/write authorization state for a data type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthAuthorization {
    Authorized,
    Denied,
    NotDetermined,
    Unavailable,
}

/// A single timestamped health sample.
#[derive(Clone, Debug, PartialEq)]
pub struct HealthSample {
    pub data_type: HealthDataType,
    /// Value in the unit documented by the platform binding.
    pub value: f64,
    /// Unix epoch milliseconds (inclusive start).
    pub start_ms: i64,
    /// Unix epoch milliseconds (inclusive end).
    pub end_ms: i64,
}

impl HealthSample {
    /// Validates value finiteness and the time range.
    pub fn validate(&self) -> Result<(), HealthError> {
        if !self.data_type.is_valid() {
            return Err(HealthError::InvalidSample(
                "invalid data type identifier".to_string(),
            ));
        }
        if !self.value.is_finite() {
            return Err(HealthError::InvalidSample(
                "value must be finite".to_string(),
            ));
        }
        if self.end_ms < self.start_ms {
            return Err(HealthError::InvalidSample(
                "end_ms must be greater than or equal to start_ms".to_string(),
            ));
        }
        Ok(())
    }
}

/// Errors returned by health backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HealthError {
    Unsupported,
    PermissionDenied,
    InvalidSample(String),
    InvalidRange(String),
    Backend(String),
}

impl std::fmt::Display for HealthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("health data is unsupported on this host"),
            Self::PermissionDenied => f.write_str("health permission was denied"),
            Self::InvalidSample(reason) => write!(f, "invalid health sample: {reason}"),
            Self::InvalidRange(reason) => write!(f, "invalid time range: {reason}"),
            Self::Backend(reason) => write!(f, "health backend error: {reason}"),
        }
    }
}

impl std::error::Error for HealthError {}

/// Validates a query range: `start_ms <= end_ms` and non-negative timestamps.
pub fn validate_health_range(start_ms: i64, end_ms: i64) -> Result<(), HealthError> {
    if start_ms < 0 || end_ms < 0 || end_ms < start_ms {
        return Err(HealthError::InvalidRange(
            "time range must satisfy 0 <= start_ms <= end_ms".to_string(),
        ));
    }
    Ok(())
}

/// Backend contract for HealthKit / Health Connect.
pub trait HealthBackend: Send + Sync {
    /// Requests read/write authorization for `types`.
    fn request_authorization(
        &self,
        types: &[HealthDataType],
    ) -> Result<Vec<(HealthDataType, HealthAuthorization)>, HealthError>;
    /// Reads samples of `data_type` in `[start_ms, end_ms]`.
    fn read_samples(
        &self,
        data_type: &HealthDataType,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<Vec<HealthSample>, HealthError>;
    /// Writes samples, returning the number accepted.
    fn write_samples(&self, samples: &[HealthSample]) -> Result<usize, HealthError>;
}

/// No-op health backend used without an `ameui-health` binding.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHealthBackend;

impl HealthBackend for NoopHealthBackend {
    fn request_authorization(
        &self,
        types: &[HealthDataType],
    ) -> Result<Vec<(HealthDataType, HealthAuthorization)>, HealthError> {
        if types.iter().any(|t| !t.is_valid()) {
            return Err(HealthError::InvalidSample(
                "invalid data type identifier".to_string(),
            ));
        }
        Ok(types
            .iter()
            .cloned()
            .map(|t| (t, HealthAuthorization::Unavailable))
            .collect())
    }

    fn read_samples(
        &self,
        data_type: &HealthDataType,
        start_ms: i64,
        end_ms: i64,
    ) -> Result<Vec<HealthSample>, HealthError> {
        if !data_type.is_valid() {
            return Err(HealthError::InvalidSample(
                "invalid data type identifier".to_string(),
            ));
        }
        validate_health_range(start_ms, end_ms)?;
        Err(HealthError::Unsupported)
    }

    fn write_samples(&self, samples: &[HealthSample]) -> Result<usize, HealthError> {
        for sample in samples {
            sample.validate()?;
        }
        Err(HealthError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> HealthSample {
        HealthSample {
            data_type: HealthDataType::Steps,
            value: 1234.0,
            start_ms: 1_000,
            end_ms: 2_000,
        }
    }

    #[test]
    fn validates_samples_and_ranges() {
        assert!(sample().validate().is_ok());
        let bad = HealthSample {
            value: f64::NAN,
            ..sample()
        };
        assert!(bad.validate().is_err());
        let bad = HealthSample {
            end_ms: 500,
            ..sample()
        };
        assert!(bad.validate().is_err());
        assert!(HealthDataType::Custom("bad id".into()).is_valid() == false);
        assert!(HealthDataType::Custom("custom_type".into()).is_valid());
        assert_eq!(HealthDataType::Steps.identifier(), "steps");
        assert!(validate_health_range(0, 10).is_ok());
        assert!(validate_health_range(-1, 10).is_err());
        assert!(validate_health_range(10, 5).is_err());
    }

    #[test]
    fn noop_backend_reports_unavailable_and_unsupported() {
        let backend = NoopHealthBackend;
        let auth = backend
            .request_authorization(&[HealthDataType::Steps, HealthDataType::Sleep])
            .unwrap();
        assert_eq!(auth.len(), 2);
        assert!(
            auth.iter()
                .all(|(_, state)| *state == HealthAuthorization::Unavailable)
        );
        assert_eq!(
            backend.read_samples(&HealthDataType::Steps, 0, 10),
            Err(HealthError::Unsupported)
        );
        assert_eq!(
            backend.write_samples(&[sample()]),
            Err(HealthError::Unsupported)
        );
        assert!(
            backend
                .write_samples(&[HealthSample {
                    value: f64::INFINITY,
                    ..sample()
                }])
                .is_err()
        );
    }
}
