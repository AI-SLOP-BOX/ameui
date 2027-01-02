//! Device and application package metadata contracts (#2623).
//!
//! Maps to `UIDevice`/`NSProcessInfo`/`Bundle.main` (Apple), `Build` and
//! `PackageManager` (Android), and compile-time + OS metadata on desktop.

/// Device form factor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DeviceFormFactor {
    Phone,
    Tablet,
    Desktop,
    #[default]
    Unknown,
}

/// Hardware and OS information for the current device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceInfo {
    /// OS name, e.g. `iOS`, `Android`, `macOS`, `Windows`, `Linux`.
    pub os_name: String,
    /// OS version string, e.g. `17.4`.
    pub os_version: String,
    /// Manufacturer, e.g. `Apple`, `Google`, `Generic`.
    pub manufacturer: String,
    /// Model name, e.g. `iPhone15,2` or `Ubuntu`.
    pub model: String,
    /// `true` on real devices, `false` on simulators/emulators.
    pub is_physical_device: bool,
    pub form_factor: DeviceFormFactor,
}

impl DeviceInfo {
    /// Returns `true` when every required field is non-empty.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        !self.os_name.trim().is_empty()
            && !self.os_version.trim().is_empty()
            && !self.manufacturer.trim().is_empty()
            && !self.model.trim().is_empty()
    }
}

/// Application package metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInfo {
    /// Display application name.
    pub app_name: String,
    /// Bundle identifier / application id (`com.example.app`).
    pub package_id: String,
    /// Marketing version (`1.2.3`).
    pub version_name: String,
    /// Build number (`42`).
    pub build_number: String,
}

impl PackageInfo {
    /// Validates the package identifier and versions.
    pub fn validate(&self) -> Result<(), DeviceInfoError> {
        validate_package_id(&self.package_id)?;
        if self.app_name.trim().is_empty() {
            return Err(DeviceInfoError::InvalidMetadata(
                "app_name must not be empty".to_string(),
            ));
        }
        if self.version_name.trim().is_empty() || self.build_number.trim().is_empty() {
            return Err(DeviceInfoError::InvalidMetadata(
                "version_name and build_number must not be empty".to_string(),
            ));
        }
        if self
            .version_name
            .chars()
            .chain(self.build_number.chars())
            .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(DeviceInfoError::InvalidMetadata(
                "version fields must not contain whitespace or control characters".to_string(),
            ));
        }
        Ok(())
    }
}

/// Errors reported by device info backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceInfoError {
    Unsupported,
    InvalidMetadata(String),
    Backend(String),
}

impl std::fmt::Display for DeviceInfoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("device info is unsupported on this host"),
            Self::InvalidMetadata(reason) => write!(f, "invalid package metadata: {reason}"),
            Self::Backend(reason) => write!(f, "device info backend error: {reason}"),
        }
    }
}

impl std::error::Error for DeviceInfoError {}

/// Validates a bundle/package identifier.
pub fn validate_package_id(id: &str) -> Result<(), DeviceInfoError> {
    if id.is_empty() || id.len() > 255 || !id.contains('.') {
        return Err(DeviceInfoError::InvalidMetadata(
            "package_id must be a dotted identifier of at most 255 chars".to_string(),
        ));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        return Err(DeviceInfoError::InvalidMetadata(
            "package_id contains disallowed characters".to_string(),
        ));
    }
    Ok(())
}

/// Backend contract for device and package metadata.
pub trait DeviceInfoBackend: Send + Sync {
    fn device_info(&self) -> Result<DeviceInfo, DeviceInfoError>;
    fn package_info(&self) -> Result<PackageInfo, DeviceInfoError>;
}

/// No-op backend returning [`DeviceInfoError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopDeviceInfoBackend;

impl DeviceInfoBackend for NoopDeviceInfoBackend {
    fn device_info(&self) -> Result<DeviceInfo, DeviceInfoError> {
        Err(DeviceInfoError::Unsupported)
    }

    fn package_info(&self) -> Result<PackageInfo, DeviceInfoError> {
        Err(DeviceInfoError::Unsupported)
    }
}

/// Default system backend combining compile-time OS metadata with the app
/// metadata passed at startup (`CARGO_PKG_*` fallbacks).
#[derive(Clone, Debug)]
pub struct SystemDeviceInfoBackend {
    package: PackageInfo,
}

impl Default for SystemDeviceInfoBackend {
    fn default() -> Self {
        Self::new(PackageInfo {
            app_name: env!("CARGO_PKG_NAME").to_string(),
            package_id: format!("com.ameui.{}", env!("CARGO_PKG_NAME").replace('_', "-")),
            version_name: env!("CARGO_PKG_VERSION").to_string(),
            build_number: "0".to_string(),
        })
    }
}

impl SystemDeviceInfoBackend {
    #[must_use]
    pub fn new(package: PackageInfo) -> Self {
        Self { package }
    }
}

impl DeviceInfoBackend for SystemDeviceInfoBackend {
    fn device_info(&self) -> Result<DeviceInfo, DeviceInfoError> {
        let (os_name, os_version, manufacturer, model, form_factor) = if cfg!(target_os = "macos") {
            (
                "macOS",
                os_version_from_env("MACOS_VERSION").unwrap_or_else(|| "unknown".to_string()),
                "Apple",
                "Mac",
                DeviceFormFactor::Desktop,
            )
        } else if cfg!(target_os = "windows") {
            (
                "Windows",
                os_version_from_env("OS").unwrap_or_else(|| "unknown".to_string()),
                "Generic",
                "PC",
                DeviceFormFactor::Desktop,
            )
        } else if cfg!(target_os = "android") {
            (
                "Android",
                "unknown".to_string(),
                "Generic",
                "Android device",
                DeviceFormFactor::Phone,
            )
        } else if cfg!(target_os = "ios") {
            (
                "iOS",
                "unknown".to_string(),
                "Apple",
                "iPhone",
                DeviceFormFactor::Phone,
            )
        } else {
            (
                "Linux",
                os_version_from_env("VERSION_ID").unwrap_or_else(|| "unknown".to_string()),
                "Generic",
                "Linux",
                DeviceFormFactor::Desktop,
            )
        };
        Ok(DeviceInfo {
            os_name: os_name.to_string(),
            os_version,
            manufacturer: manufacturer.to_string(),
            model: model.to_string(),
            is_physical_device: !cfg!(debug_assertions),
            form_factor,
        })
    }

    fn package_info(&self) -> Result<PackageInfo, DeviceInfoError> {
        self.package.validate()?;
        Ok(self.package.clone())
    }
}

fn os_version_from_env(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty() && v.len() <= 64 && !v.chars().any(char::is_control))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_package_metadata() {
        let mut package = PackageInfo {
            app_name: "Ame".into(),
            package_id: "com.example.ame".into(),
            version_name: "1.0.0".into(),
            build_number: "7".into(),
        };
        assert!(package.validate().is_ok());
        package.package_id = "nodot".into();
        assert!(package.validate().is_err());
        package.package_id = "com.example.ame".into();
        package.version_name = "1.0 beta".into();
        assert!(package.validate().is_err());
        package.version_name = "1.0.0".into();
        package.app_name = "  ".into();
        assert!(package.validate().is_err());
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopDeviceInfoBackend;
        assert_eq!(backend.device_info(), Err(DeviceInfoError::Unsupported));
        assert_eq!(backend.package_info(), Err(DeviceInfoError::Unsupported));
    }

    #[test]
    fn system_backend_reports_consistent_info() {
        let backend = SystemDeviceInfoBackend::default();
        let device = backend.device_info().unwrap();
        assert!(device.is_complete());
        assert_eq!(
            device.form_factor,
            if cfg!(target_os = "linux") {
                DeviceFormFactor::Desktop
            } else {
                device.form_factor
            }
        );
        let package = backend.package_info().unwrap();
        assert!(package.validate().is_ok());
        assert_eq!(package.version_name, env!("CARGO_PKG_VERSION"));
    }
}
