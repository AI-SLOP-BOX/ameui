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

#[test]
fn ios_status_mappings_cover_authorization_values() {
    use crate::platform::permissions::{
        ios_capture_status_from_raw, ios_location_status_from_raw,
        ios_notification_status_from_raw, ios_photo_status_from_raw,
    };
    assert_eq!(
        ios_capture_status_from_raw(0),
        PermissionStatus::NotDetermined
    );
    assert_eq!(
        ios_capture_status_from_raw(1),
        PermissionStatus::PermanentlyDenied
    );
    assert_eq!(ios_capture_status_from_raw(2), PermissionStatus::Denied);
    assert_eq!(ios_capture_status_from_raw(3), PermissionStatus::Granted);
    assert_eq!(ios_photo_status_from_raw(4), PermissionStatus::Granted);
    assert_eq!(ios_location_status_from_raw(4), PermissionStatus::Granted);
    assert_eq!(
        ios_notification_status_from_raw(1),
        PermissionStatus::Denied
    );
    assert_eq!(
        ios_notification_status_from_raw(3),
        PermissionStatus::Granted
    );
}

#[test]
fn android_permission_names_follow_api_level() {
    use crate::platform::permissions::{
        android_permission_granted_by_default, android_permission_name,
    };
    assert_eq!(
        android_permission_name(Permission::Camera, 33),
        "android.permission.CAMERA"
    );
    assert_eq!(
        android_permission_name(Permission::Photos, 32),
        "android.permission.READ_EXTERNAL_STORAGE"
    );
    assert_eq!(
        android_permission_name(Permission::Photos, 33),
        "android.permission.READ_MEDIA_IMAGES"
    );
    assert_eq!(
        android_permission_name(Permission::Contacts, 33),
        "android.permission.READ_CONTACTS"
    );
    assert_eq!(
        android_permission_name(Permission::Calendar, 33),
        "android.permission.READ_CALENDAR"
    );
    assert!(android_permission_granted_by_default(
        Permission::Notifications,
        32
    ));
    assert!(!android_permission_granted_by_default(
        Permission::Notifications,
        33
    ));
    assert!(!android_permission_granted_by_default(
        Permission::Camera,
        32
    ));
}
