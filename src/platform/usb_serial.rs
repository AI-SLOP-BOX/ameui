//! USB serial communication contract (`usb_serial`) (#2636).
//!
//! Covers Android `UsbManager` / USB Host API and desktop OS serial ports
//! (`/dev/tty*`, `COM*`). Hosts register an adapter that performs device
//! enumeration, permission negotiation, and serial I/O.

use std::sync::Arc;

/// Serial data bits per character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SerialDataBits {
    Five,
    Six,
    Seven,
    #[default]
    Eight,
}

/// Serial parity mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SerialParity {
    #[default]
    None,
    Odd,
    Even,
}

/// Serial stop bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SerialStopBits {
    #[default]
    One,
    Two,
}

/// Serial port configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbSerialConfig {
    pub baud_rate: u32,
    pub data_bits: SerialDataBits,
    pub parity: SerialParity,
    pub stop_bits: SerialStopBits,
}

impl Default for UsbSerialConfig {
    fn default() -> Self {
        Self {
            baud_rate: 9600,
            data_bits: SerialDataBits::Eight,
            parity: SerialParity::None,
            stop_bits: SerialStopBits::One,
        }
    }
}

impl UsbSerialConfig {
    /// Validates the baud rate.
    pub fn validate(&self) -> Result<(), UsbSerialError> {
        if self.baud_rate == 0 {
            return Err(UsbSerialError::InvalidConfig(
                "baud_rate must be greater than zero".to_string(),
            ));
        }
        Ok(())
    }
}

/// A discovered USB serial device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbSerialDevice {
    pub device_id: String,
    pub name: String,
    pub vendor_id: Option<u16>,
    pub product_id: Option<u16>,
    pub port_name: Option<String>,
}

/// Errors reported by a USB serial backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsbSerialError {
    /// USB serial is unavailable on this platform.
    Unsupported,
    /// USB permission was denied by the user.
    PermissionDenied,
    /// No device or port is open.
    NotOpen,
    /// Device or port was not found.
    NotFound,
    /// Invalid serial configuration.
    InvalidConfig(String),
    /// Host backend returned an error description.
    Backend(String),
}

impl UsbSerialError {
    /// Returns `true` when USB serial is unsupported.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when USB permission was denied.
    #[must_use]
    pub const fn is_permission_denied(&self) -> bool {
        matches!(self, Self::PermissionDenied)
    }
}

/// Host backend contract for USB serial enumeration and byte I/O.
pub trait UsbSerialBackend: Send + Sync {
    /// Enumerates connected USB serial devices / ports.
    fn list_devices(&self) -> Result<Vec<UsbSerialDevice>, UsbSerialError>;

    /// Requests USB host permission for `device_id` (Android requires this).
    fn request_permission(&self, device_id: &str) -> Result<bool, UsbSerialError>;

    /// Opens `device_id` with the given serial `config`.
    fn open(&self, device_id: &str, config: &UsbSerialConfig) -> Result<(), UsbSerialError>;

    /// Reads available bytes into `buffer`, returning the byte count.
    fn read(&self, buffer: &mut [u8]) -> Result<usize, UsbSerialError>;

    /// Writes `data`, returning the byte count written.
    fn write(&self, data: &[u8]) -> Result<usize, UsbSerialError>;

    /// Closes the active serial connection.
    fn close(&self) -> Result<(), UsbSerialError>;
}

type HostUsbSerialBackend = Arc<dyn UsbSerialBackend>;

static HOST_USB_SERIAL_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostUsbSerialBackend>>,
> = std::sync::OnceLock::new();

fn host_usb_serial_slot() -> &'static std::sync::Mutex<Option<HostUsbSerialBackend>> {
    HOST_USB_SERIAL_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_usb_serial_backend() -> Option<HostUsbSerialBackend> {
    let slot = host_usb_serial_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host USB serial backend.
pub fn register_host_usb_serial_backend(backend: Option<Arc<dyn UsbSerialBackend>>) {
    if let Ok(mut slot) = host_usb_serial_slot().lock() {
        *slot = backend;
    }
}

/// Native USB serial backend forwarding to the registered host adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeUsbSerialBackend;

impl UsbSerialBackend for NativeUsbSerialBackend {
    fn list_devices(&self) -> Result<Vec<UsbSerialDevice>, UsbSerialError> {
        host_usb_serial_backend().map_or(Err(UsbSerialError::Unsupported), |b| b.list_devices())
    }

    fn request_permission(&self, device_id: &str) -> Result<bool, UsbSerialError> {
        host_usb_serial_backend().map_or(Err(UsbSerialError::Unsupported), |b| {
            b.request_permission(device_id)
        })
    }

    fn open(&self, device_id: &str, config: &UsbSerialConfig) -> Result<(), UsbSerialError> {
        config.validate()?;
        host_usb_serial_backend().map_or(Err(UsbSerialError::Unsupported), |b| {
            b.open(device_id, config)
        })
    }

    fn read(&self, buffer: &mut [u8]) -> Result<usize, UsbSerialError> {
        host_usb_serial_backend().map_or(Err(UsbSerialError::Unsupported), |b| b.read(buffer))
    }

    fn write(&self, data: &[u8]) -> Result<usize, UsbSerialError> {
        host_usb_serial_backend().map_or(Err(UsbSerialError::Unsupported), |b| b.write(data))
    }

    fn close(&self) -> Result<(), UsbSerialError> {
        host_usb_serial_backend().map_or(Err(UsbSerialError::Unsupported), |b| b.close())
    }
}

/// Default no-op USB serial backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopUsbSerialBackend;

impl UsbSerialBackend for NoopUsbSerialBackend {
    fn list_devices(&self) -> Result<Vec<UsbSerialDevice>, UsbSerialError> {
        Err(UsbSerialError::Unsupported)
    }

    fn request_permission(&self, _device_id: &str) -> Result<bool, UsbSerialError> {
        Err(UsbSerialError::Unsupported)
    }

    fn open(&self, _device_id: &str, config: &UsbSerialConfig) -> Result<(), UsbSerialError> {
        config.validate()?;
        Err(UsbSerialError::Unsupported)
    }

    fn read(&self, _buffer: &mut [u8]) -> Result<usize, UsbSerialError> {
        Err(UsbSerialError::Unsupported)
    }

    fn write(&self, _data: &[u8]) -> Result<usize, UsbSerialError> {
        Err(UsbSerialError::Unsupported)
    }

    fn close(&self) -> Result<(), UsbSerialError> {
        Err(UsbSerialError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_validation_and_defaults() {
        let cfg = UsbSerialConfig::default();
        assert_eq!(cfg.baud_rate, 9600);
        assert_eq!(cfg.data_bits, SerialDataBits::Eight);
        assert!(cfg.validate().is_ok());
        let bad = UsbSerialConfig {
            baud_rate: 0,
            ..cfg
        };
        assert!(matches!(
            bad.validate(),
            Err(UsbSerialError::InvalidConfig(_))
        ));
    }

    #[test]
    fn noop_usb_serial_returns_unsupported() {
        let noop = NoopUsbSerialBackend;
        assert!(noop.list_devices().unwrap_err().is_unsupported());
        let err = noop.request_permission("dev").unwrap_err();
        assert!(err.is_unsupported());
        assert!(!err.is_permission_denied());
        let mut buf = [0u8; 4];
        assert!(noop.read(&mut buf).is_err());
        assert!(noop.write(&[1, 2]).is_err());
        assert!(noop.close().is_err());
    }

    #[test]
    fn host_backend_echo_roundtrip() {
        use std::sync::Mutex;
        struct Echo {
            buf: Mutex<Vec<u8>>,
        }
        impl UsbSerialBackend for Echo {
            fn list_devices(&self) -> Result<Vec<UsbSerialDevice>, UsbSerialError> {
                Ok(vec![UsbSerialDevice {
                    device_id: "usb-1".to_string(),
                    name: "Arduino".to_string(),
                    vendor_id: Some(0x2341),
                    product_id: Some(0x0043),
                    port_name: None,
                }])
            }
            fn request_permission(&self, _id: &str) -> Result<bool, UsbSerialError> {
                Ok(true)
            }
            fn open(&self, _id: &str, _c: &UsbSerialConfig) -> Result<(), UsbSerialError> {
                Ok(())
            }
            fn read(&self, buffer: &mut [u8]) -> Result<usize, UsbSerialError> {
                let mut g = self.buf.lock().unwrap();
                let n = buffer.len().min(g.len());
                buffer[..n].copy_from_slice(&g[..n]);
                g.drain(..n);
                Ok(n)
            }
            fn write(&self, data: &[u8]) -> Result<usize, UsbSerialError> {
                self.buf.lock().unwrap().extend_from_slice(data);
                Ok(data.len())
            }
            fn close(&self) -> Result<(), UsbSerialError> {
                Ok(())
            }
        }
        register_host_usb_serial_backend(Some(Arc::new(Echo {
            buf: Mutex::new(Vec::new()),
        })));
        let native = NativeUsbSerialBackend;
        assert_eq!(native.list_devices().unwrap().len(), 1);
        assert!(native.request_permission("usb-1").unwrap());
        native.open("usb-1", &UsbSerialConfig::default()).unwrap();
        assert_eq!(native.write(b"hi").unwrap(), 2);
        let mut buf = [0u8; 2];
        assert_eq!(native.read(&mut buf).unwrap(), 2);
        assert_eq!(&buf, b"hi");
        native.close().unwrap();
        register_host_usb_serial_backend(None);
        assert!(native.list_devices().is_err());
    }
}
