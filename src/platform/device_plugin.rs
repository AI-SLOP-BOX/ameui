//! Optional USB / HID / serial device plugin contract (#937).
//!
//! Defines a permission-aware descriptor and trait boundary for hardware
//! companion apps, MIDI/synth tools, and serial utilities without pulling
//! platform driver crates into the core framework.

/// Transport bus category for an external hardware device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceTransport {
    Usb,
    Hid,
    Serial,
}

/// Permission status for accessing an enumerated hardware device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DevicePermissionState {
    #[default]
    NotRequested,
    Granted,
    Denied,
}

/// Minimal metadata describing an attached USB, HID, or serial device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalDeviceInfo {
    pub id: String,
    pub transport: DeviceTransport,
    pub product_name: String,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub permission: DevicePermissionState,
}

/// Opt-in plugin contract for discovering external hardware devices.
pub trait ExternalDeviceProvider: Send + Sync {
    /// Enumerate currently visible devices for this provider.
    fn list_devices(&self) -> Vec<ExternalDeviceInfo>;

    /// Request runtime access permission for a specific device ID.
    fn request_permission(&self, device_id: &str) -> DevicePermissionState;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockProvider;
    impl ExternalDeviceProvider for MockProvider {
        fn list_devices(&self) -> Vec<ExternalDeviceInfo> {
            vec![ExternalDeviceInfo {
                id: "hid-1".to_owned(),
                transport: DeviceTransport::Hid,
                product_name: "Macro Pad".to_owned(),
                vendor_id: Some(0x1234),
                product_id: Some(0x5678),
                permission: DevicePermissionState::NotRequested,
            }]
        }

        fn request_permission(&self, device_id: &str) -> DevicePermissionState {
            if device_id == "hid-1" {
                DevicePermissionState::Granted
            } else {
                DevicePermissionState::Denied
            }
        }
    }

    #[test]
    fn mock_device_provider_lists_and_authorizes_device() {
        let provider = MockProvider;
        let devices = provider.list_devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].transport, DeviceTransport::Hid);
        assert_eq!(
            provider.request_permission("hid-1"),
            DevicePermissionState::Granted
        );
        assert_eq!(
            provider.request_permission("other"),
            DevicePermissionState::Denied
        );
    }
}
