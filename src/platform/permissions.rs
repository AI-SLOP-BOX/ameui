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

#[cfg(test)]
mod tests {
    use super::*;
    struct GrantCamera;
    impl PermissionBackend for GrantCamera {
        fn check(&self, p: Permission) -> PermissionStatus {
            if p == Permission::Camera {
                PermissionStatus::NotDetermined
            } else {
                PermissionStatus::Denied
            }
        }
        fn request(&self, p: Permission) -> PermissionStatus {
            if p == Permission::Camera {
                PermissionStatus::Granted
            } else {
                PermissionStatus::Denied
            }
        }
    }
    #[test]
    fn checks_and_requests_permissions() {
        assert_eq!(
            check_permission_with(Permission::Camera, &GrantCamera),
            PermissionStatus::NotDetermined
        );
        assert_eq!(
            request_permission_with(Permission::Camera, &GrantCamera),
            PermissionStatus::Granted
        );
    }
}
