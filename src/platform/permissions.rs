//! Unified runtime permissions contract (`PermissionStatus` / `request_permission`) (#861).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Microphone,
    Photos,
    Location,
    Notifications,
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

pub trait PermissionBackend {
    fn check(&self, permission: Permission) -> PermissionStatus;
    fn request(&self, permission: Permission) -> PermissionStatus;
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
    use std::cell::Cell;

    struct GrantCamera {
        requests: Cell<usize>,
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
            self.requests.set(self.requests.get() + 1);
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
            requests: Cell::new(0),
        };
        assert_eq!(
            check_permission_with(Permission::Camera, &backend),
            PermissionStatus::NotDetermined
        );
        assert_eq!(
            request_permission_with(Permission::Camera, &backend),
            PermissionStatus::Granted
        );
        assert_eq!(backend.requests.get(), 1);
    }

    #[test]
    fn ensure_permission_skips_prompt_when_terminal() {
        let backend = GrantCamera {
            requests: Cell::new(0),
        };
        assert!(ensure_permission_with(Permission::Photos, &backend).is_granted());
        assert_eq!(
            ensure_permission_with(Permission::Location, &backend),
            PermissionStatus::PermanentlyDenied
        );
        assert_eq!(backend.requests.get(), 0);

        assert!(ensure_permission_with(Permission::Camera, &backend).is_granted());
        assert_eq!(backend.requests.get(), 1);
    }
}
