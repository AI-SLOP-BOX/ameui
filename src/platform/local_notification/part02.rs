#[cfg(target_os = "ios")]
pub(crate) mod ios_backend {
    use super::super::{
        LocalNotification, LocalNotificationPermission, local_notification_status_from_raw,
    };
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSString;
    use std::sync::mpsc;
    use std::time::Duration;

    #[link(name = "UserNotifications", kind = "framework")]
    unsafe extern "C" {}

    fn center() -> Option<*mut AnyObject> {
        let cls = AnyClass::get(c"UNUserNotificationCenter")?;
        // SAFETY: `UNUserNotificationCenter` is a valid framework class and `currentNotificationCenter` returns its shared singleton, checked non-null.
        let center: *mut AnyObject = unsafe { objc2::msg_send![cls, currentNotificationCenter] };
        (!center.is_null()).then_some(center)
    }

    pub(crate) fn permission() -> LocalNotificationPermission {
        let Some(center) = center() else {
            return LocalNotificationPermission::NotDetermined;
        };
        let (tx, rx) = mpsc::sync_channel::<isize>(1);
        let block = block2::RcBlock::new(move |settings: *mut AnyObject| {
            let status = if settings.is_null() {
                0
            } else {
                // SAFETY: `settings` is checked non-null and is a live UNNotificationSettings object for the callback's duration.
                unsafe { objc2::msg_send![settings, authorizationStatus] }
            };
            let _ = tx.send(status);
        });
        let block_ref: &block2::Block<dyn Fn(*mut AnyObject)> = &block;
        // SAFETY: `center` is a live non-null singleton and `block_ref` stays alive until the completion callback fires.
        unsafe {
            let _: () = objc2::msg_send![
                center,
                getNotificationSettingsWithCompletionHandler: block_ref
            ];
        }
        rx.recv_timeout(Duration::from_secs(2))
            .map(local_notification_status_from_raw)
            .unwrap_or(LocalNotificationPermission::NotDetermined)
    }

    pub(crate) fn request_permission() -> LocalNotificationPermission {
        let Some(center) = center() else {
            return LocalNotificationPermission::Denied;
        };
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = block2::RcBlock::new(move |granted: Bool, error: *mut AnyObject| {
            let _ = error;
            let _ = tx.send(granted.as_bool());
        });
        let block_ref: &block2::Block<dyn Fn(Bool, *mut AnyObject)> = &block;
        // UNAuthorizationOptionBadge | Sound | Alert
        let options: usize = 7;
        // SAFETY: `center` is a live non-null singleton and `block_ref` stays alive until the completion callback fires.
        unsafe {
            let _: () = objc2::msg_send![
                center,
                requestAuthorizationWithOptions: options,
                completionHandler: block_ref
            ];
        }
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(true) => LocalNotificationPermission::Granted,
            Ok(false) => LocalNotificationPermission::Denied,
            Err(_) => LocalNotificationPermission::Denied,
        }
    }

    pub(crate) fn send(notification: &LocalNotification) -> Result<(), String> {
        let center =
            center().ok_or_else(|| "UNUserNotificationCenter is unavailable".to_string())?;
        let content_cls = AnyClass::get(c"UNMutableNotificationContent")
            .ok_or_else(|| "UNMutableNotificationContent is unavailable".to_string())?;
        let request_cls = AnyClass::get(c"UNNotificationRequest")
            .ok_or_else(|| "UNNotificationRequest is unavailable".to_string())?;
        let identifier = NSString::from_str(&notification.id);
        let title = NSString::from_str(&notification.title);
        let body = NSString::from_str(&notification.body);
        let (tx, rx) = mpsc::sync_channel::<Option<String>>(1);
        // SAFETY: `content_cls` is a valid class; alloc/init returns a +1 object immediately wrapped in `Retained::from_raw` after a null check.
        unsafe {
            let content: *mut AnyObject = objc2::msg_send![content_cls, alloc];
            let content: *mut AnyObject = objc2::msg_send![content, init];
            let Some(content) = Retained::<AnyObject>::from_raw(content) else {
                return Err("failed to create UNMutableNotificationContent".to_string());
            };
            let _: () = objc2::msg_send![&*content, setTitle: &*title];
            let _: () = objc2::msg_send![&*content, setBody: &*body];
            let request: *mut AnyObject = objc2::msg_send![
                request_cls,
                requestWithIdentifier: &*identifier,
                content: &*content,
                trigger: std::ptr::null_mut::<AnyObject>()
            ];
            if request.is_null() {
                return Err("failed to create UNNotificationRequest".to_string());
            }
            let block = block2::RcBlock::new(move |error: *mut AnyObject| {
                let message = if error.is_null() {
                    None
                } else {
                    let text: *mut NSString = objc2::msg_send![error, localizedDescription];
                    if text.is_null() {
                        Some("UNUserNotificationCenter rejected the notification".to_string())
                    } else {
                        Some((*text).to_string())
                    }
                };
                let _ = tx.send(message);
            });
            let block_ref: &block2::Block<dyn Fn(*mut AnyObject)> = &block;
            let _: () = objc2::msg_send![
                center,
                addNotificationRequest: request,
                withCompletionHandler: block_ref
            ];
        }
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(None) => Ok(()),
            Ok(Some(message)) => Err(format!("UNUserNotificationCenter failed: {message}")),
            Err(_) => Err("timed out waiting for UNUserNotificationCenter".to_string()),
        }
    }

    pub(crate) fn cancel(id: &str) -> Result<(), String> {
        let center =
            center().ok_or_else(|| "UNUserNotificationCenter is unavailable".to_string())?;
        let array_cls =
            AnyClass::get(c"NSArray").ok_or_else(|| "NSArray is unavailable".to_string())?;
        let identifier = NSString::from_str(id);
        // SAFETY: `arrayWithObject` returns a valid autoreleased NSArray and `center` is a live non-null singleton.
        unsafe {
            let array: *mut AnyObject = objc2::msg_send![array_cls, arrayWithObject: &*identifier];
            if array.is_null() {
                return Err("failed to build notification identifier list".to_string());
            }
            let _: () = objc2::msg_send![
                center,
                removePendingNotificationRequestsWithIdentifiers: array
            ];
            let _: () = objc2::msg_send![
                center,
                removeDeliveredNotificationsWithIdentifiers: array
            ];
        }
        Ok(())
    }
}
