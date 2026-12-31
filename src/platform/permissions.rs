//! Unified runtime permissions contract (`PermissionStatus` / `request_permission`) (#861).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Microphone,
    Photos,
    Location,
    Notifications,
    Contacts,
    Calendar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionStatus {
    Granted,
    Denied,
    PermanentlyDenied,
    NotDetermined,
}

impl PermissionStatus {
    /// Returns `true` when the permission is granted.
    #[must_use]
    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }

    /// Returns `true` when calling `request` is meaningful (not yet granted or permanently denied).
    #[must_use]
    pub const fn can_request(self) -> bool {
        !matches!(self, Self::Granted | Self::PermanentlyDenied)
    }
}

pub trait PermissionBackend: Send + Sync {
    fn check(&self, permission: Permission) -> PermissionStatus;
    fn request(&self, permission: Permission) -> PermissionStatus;
}

type HostPermissionBackend = std::sync::Arc<dyn PermissionBackend>;

static HOST_PERMISSION_BACKEND: std::sync::OnceLock<
    std::sync::Mutex<Option<HostPermissionBackend>>,
> = std::sync::OnceLock::new();

fn host_permission_slot() -> &'static std::sync::Mutex<Option<HostPermissionBackend>> {
    HOST_PERMISSION_BACKEND.get_or_init(|| std::sync::Mutex::new(None))
}

/// Registers the process-wide host permission backend (for example an Android
/// `ActivityCompat.requestPermissions` or iOS `AVCaptureDevice` / `PHPhotoLibrary`
/// shim). Registering `None` clears the host backend, causing
/// [`NativePermissionBackend`] to report `NotDetermined` / `Denied`.
pub fn register_host_permission_backend(backend: Option<std::sync::Arc<dyn PermissionBackend>>) {
    if let Ok(mut slot) = host_permission_slot().lock() {
        *slot = backend;
    }
}

/// Native permission backend that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards check and request calls.
/// - No adapter registered: reports `NotDetermined` on check and `Denied` on
///   request, matching [`NoopPermissionBackend`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NativePermissionBackend;

impl PermissionBackend for NativePermissionBackend {
    fn check(&self, permission: Permission) -> PermissionStatus {
        let Ok(slot) = host_permission_slot().lock() else {
            return PermissionStatus::NotDetermined;
        };
        match slot.as_ref() {
            Some(backend) => backend.check(permission),
            None => PermissionStatus::NotDetermined,
        }
    }

    fn request(&self, permission: Permission) -> PermissionStatus {
        let Ok(slot) = host_permission_slot().lock() else {
            return PermissionStatus::Denied;
        };
        match slot.as_ref() {
            Some(backend) => backend.request(permission),
            None => PermissionStatus::Denied,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPermissionBackend;

impl PermissionBackend for NoopPermissionBackend {
    fn check(&self, _permission: Permission) -> PermissionStatus {
        PermissionStatus::NotDetermined
    }
    fn request(&self, _permission: Permission) -> PermissionStatus {
        PermissionStatus::Denied
    }
}

pub fn check_permission_with(
    permission: Permission,
    backend: &dyn PermissionBackend,
) -> PermissionStatus {
    backend.check(permission)
}

pub fn request_permission_with(
    permission: Permission,
    backend: &dyn PermissionBackend,
) -> PermissionStatus {
    backend.request(permission)
}

/// Checks `permission` first and only calls `request` when the current status allows prompting.
pub fn ensure_permission_with(
    permission: Permission,
    backend: &dyn PermissionBackend,
) -> PermissionStatus {
    let status = backend.check(permission);
    if status.can_request() {
        backend.request(permission)
    } else {
        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct GrantCamera {
        requests: AtomicUsize,
    }
    impl PermissionBackend for GrantCamera {
        fn check(&self, p: Permission) -> PermissionStatus {
            match p {
                Permission::Camera => PermissionStatus::NotDetermined,
                Permission::Photos => PermissionStatus::Granted,
                Permission::Location => PermissionStatus::PermanentlyDenied,
                _ => PermissionStatus::Denied,
            }
        }
        fn request(&self, p: Permission) -> PermissionStatus {
            self.requests.fetch_add(1, Ordering::SeqCst);
            if p == Permission::Camera {
                PermissionStatus::Granted
            } else {
                PermissionStatus::Denied
            }
        }
    }

    #[test]
    fn checks_and_requests_permissions() {
        let backend = GrantCamera {
            requests: AtomicUsize::new(0),
        };
        assert_eq!(
            check_permission_with(Permission::Camera, &backend),
            PermissionStatus::NotDetermined
        );
        assert_eq!(
            request_permission_with(Permission::Camera, &backend),
            PermissionStatus::Granted
        );
        assert_eq!(backend.requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn ensure_permission_skips_prompt_when_terminal() {
        let backend = GrantCamera {
            requests: AtomicUsize::new(0),
        };
        assert!(ensure_permission_with(Permission::Photos, &backend).is_granted());
        assert_eq!(
            ensure_permission_with(Permission::Location, &backend),
            PermissionStatus::PermanentlyDenied
        );
        assert_eq!(backend.requests.load(Ordering::SeqCst), 0);

        assert!(ensure_permission_with(Permission::Camera, &backend).is_granted());
        assert_eq!(backend.requests.load(Ordering::SeqCst), 1);
    }
}
