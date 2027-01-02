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

impl DevicePermissionState {
    /// Returns `true` when access to the device has been granted.
    #[must_use]
    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }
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

impl ExternalDeviceInfo {
    /// Returns `true` when this device has granted permission.
    #[must_use]
    pub const fn is_authorized(&self) -> bool {
        self.permission.is_granted()
    }

    /// Returns `true` when both vendor and product IDs match `(vendor_id, product_id)`.
    #[must_use]
    pub const fn matches_vid_pid(&self, vendor_id: u16, product_id: u16) -> bool {
        matches!(
            (self.vendor_id, self.product_id),
            (Some(v), Some(p)) if v == vendor_id && p == product_id
        )
    }
}

/// Filters a slice of devices to those matching `transport`.
#[must_use]
pub fn filter_devices_by_transport(
    devices: &[ExternalDeviceInfo],
    transport: DeviceTransport,
) -> Vec<&ExternalDeviceInfo> {
    devices
        .iter()
        .filter(|device| device.transport == transport)
        .collect()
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
            vec![
                ExternalDeviceInfo {
                    id: "hid-1".to_owned(),
                    transport: DeviceTransport::Hid,
                    product_name: "Macro Pad".to_owned(),
                    vendor_id: Some(0x1234),
                    product_id: Some(0x5678),
                    permission: DevicePermissionState::NotRequested,
                },
                ExternalDeviceInfo {
                    id: "ser-1".to_owned(),
                    transport: DeviceTransport::Serial,
                    product_name: "USB UART".to_owned(),
                    vendor_id: Some(0x10c4),
                    product_id: Some(0xea60),
                    permission: DevicePermissionState::Granted,
                },
            ]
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
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].transport, DeviceTransport::Hid);
        assert!(devices[0].matches_vid_pid(0x1234, 0x5678));
        assert!(!devices[0].is_authorized());
        assert!(devices[1].is_authorized());
        assert_eq!(
            filter_devices_by_transport(&devices, DeviceTransport::Serial).len(),
            1
        );
        assert!(provider.request_permission("hid-1").is_granted());
        assert!(!provider.request_permission("other").is_granted());
    }
}
