//! Permission-aware OS contacts access contract (`CNContactStore` / `ContactsContract`) (#933).
//!
//! Defines explicit authorization states and minimal contact summary records
//! for opt-in contact pickers and read bridges on iOS, macOS, and Android.

/// OS authorization state for contacts access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContactsAccessStatus {
    #[default]
    NotDetermined,
    Authorized,
    Limited,
    Denied,
    Restricted,
}

impl ContactsAccessStatus {
    /// Returns `true` when at least partial contact reading is permitted.
    pub const fn can_read(self) -> bool {
        matches!(self, Self::Authorized | Self::Limited)
    }

    /// Returns `true` when the OS has not yet prompted the user.
    #[must_use]
    pub const fn needs_prompt(self) -> bool {
        matches!(self, Self::NotDetermined)
    }

    /// Returns `true` when access is denied or restricted by policy.
    #[must_use]
    pub const fn is_denied(self) -> bool {
        matches!(self, Self::Denied | Self::Restricted)
    }
}

/// Minimal contact summary returned by a host picker or read query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactSummary {
    pub id: String,
    pub display_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
}

impl ContactSummary {
    /// Returns the preferred reachable contact string (trimmed email, falling back to phone).
    #[must_use]
    pub fn primary_contact(&self) -> Option<&str> {
        self.email
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .or_else(|| {
                self.phone
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
            })
    }

    /// Returns `true` when the contact record has at least one reachable method.
    pub fn has_reachability(&self) -> bool {
        self.primary_contact().is_some()
    }

    /// Returns `true` when `query` matches display name, email, or phone (ASCII case-insensitive).
    #[must_use]
    pub fn matches_query(&self, query: &str) -> bool {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        self.display_name.to_ascii_lowercase().contains(&needle)
            || self
                .email
                .as_deref()
                .is_some_and(|e| e.to_ascii_lowercase().contains(&needle))
            || self
                .phone
                .as_deref()
                .is_some_and(|p| p.to_ascii_lowercase().contains(&needle))
    }
}

/// Maps a raw `CNAuthorizationStatus` value to [`ContactsAccessStatus`].
#[must_use]
pub const fn contacts_status_from_raw(raw: isize) -> ContactsAccessStatus {
    match raw {
        0 => ContactsAccessStatus::NotDetermined,
        1 => ContactsAccessStatus::Restricted,
        2 => ContactsAccessStatus::Denied,
        3 => ContactsAccessStatus::Authorized,
        4 => ContactsAccessStatus::Limited,
        _ => ContactsAccessStatus::NotDetermined,
    }
}

/// Host backend contract for the OS contacts store.
pub trait ContactsStoreBackend {
    /// Returns the current contacts authorization state.
    fn authorization_status(&self) -> ContactsAccessStatus;
    /// Requests contacts access from the OS, returning the resulting state.
    fn request_access(&self) -> ContactsAccessStatus;
    /// Lists contacts matching `query` (empty matches all), bounded by `limit`.
    fn list_contacts(&self, query: &str, limit: usize) -> Result<Vec<ContactSummary>, String>;
}

/// Default no-op backend returning no contacts.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopContactsStoreBackend;

impl ContactsStoreBackend for NoopContactsStoreBackend {
    fn authorization_status(&self) -> ContactsAccessStatus {
        ContactsAccessStatus::NotDetermined
    }
    fn request_access(&self) -> ContactsAccessStatus {
        ContactsAccessStatus::Denied
    }
    fn list_contacts(&self, _query: &str, _limit: usize) -> Result<Vec<ContactSummary>, String> {
        Ok(Vec::new())
    }
}

/// Native OS contacts backend (`CNContactStore` on Apple platforms,
/// `ContactsContract` on Android).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeContactsStoreBackend;

impl ContactsStoreBackend for NativeContactsStoreBackend {
    fn authorization_status(&self) -> ContactsAccessStatus {
        native_authorization_status()
    }
    fn request_access(&self) -> ContactsAccessStatus {
        native_request_access()
    }
    fn list_contacts(&self, query: &str, limit: usize) -> Result<Vec<ContactSummary>, String> {
        let limit = limit.clamp(1, 500);
        native_list_contacts(query.trim(), limit)
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod apple {
    use super::{ContactSummary, ContactsAccessStatus, contacts_status_from_raw};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSArray, NSString};

    fn error_description(error: *mut AnyObject) -> Option<String> {
        if error.is_null() {
            return None;
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let text: *mut NSString = unsafe { objc2::msg_send![error, localizedDescription] };
        if text.is_null() {
            return None;
        }
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        Some(unsafe { (*text).to_string() })
    }
    use std::sync::mpsc;
    use std::time::Duration;

    #[link(name = "Contacts", kind = "framework")]
    unsafe extern "C" {}

    pub(super) fn status() -> ContactsAccessStatus {
        let Some(cls) = AnyClass::get(c"CNContactStore") else {
            return ContactsAccessStatus::NotDetermined;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let raw: isize = unsafe { objc2::msg_send![cls, authorizationStatusForEntityType: 0isize] };
        contacts_status_from_raw(raw)
    }

    pub(super) fn request() -> ContactsAccessStatus {
        if status() != ContactsAccessStatus::NotDetermined {
            return status();
        }
        let Some(cls) = AnyClass::get(c"CNContactStore") else {
            return ContactsAccessStatus::Denied;
        };
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = block2::RcBlock::new(move |granted: Bool, _error: *mut AnyObject| {
            let _ = tx.send(granted.as_bool());
        });
        let block_ref: &block2::Block<dyn Fn(Bool, *mut AnyObject)> = &block;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = objc2::msg_send![
                cls,
                requestAccessForEntityType: 0isize,
                completionHandler: block_ref
            ];
        }
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(true) => ContactsAccessStatus::Authorized,
            Ok(false) => ContactsAccessStatus::Denied,
            Err(_) => ContactsAccessStatus::NotDetermined,
        }
    }

    fn string_of(obj: *mut AnyObject) -> String {
        if obj.is_null() {
            return String::new();
        }
        let ptr: *mut NSString = obj.cast();
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        unsafe { (*ptr).to_string() }
    }

    fn first_labeled_value(array: *mut AnyObject) -> Option<*mut AnyObject> {
        if array.is_null() {
            return None;
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let count: usize = unsafe { objc2::msg_send![array, count] };
        if count == 0 {
            return None;
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let item: *mut AnyObject = unsafe { objc2::msg_send![array, objectAtIndex: 0usize] };
        if item.is_null() {
            return None;
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let value: *mut AnyObject = unsafe { objc2::msg_send![item, value] };
        (!value.is_null()).then_some(value)
    }

    fn first_labeled_email_string(array: *mut AnyObject) -> Option<String> {
        let value = first_labeled_value(array)?;
        let text = string_of(value);
        (!text.trim().is_empty()).then_some(text)
    }

    fn first_labeled_phone_string(array: *mut AnyObject) -> Option<String> {
        let number = first_labeled_value(array)?;
        // `phoneNumbers` holds CNLabeledValue<CNPhoneNumber *>; convert the
        // CNPhoneNumber to its string representation instead of casting it
        // directly to NSString.
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let value: *mut AnyObject = unsafe { objc2::msg_send![number, stringValue] };
        let text = string_of(value);
        (!text.trim().is_empty()).then_some(text)
    }

    fn contact_summary(contact: *mut AnyObject) -> Option<ContactSummary> {
        if contact.is_null() {
            return None;
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let identifier: *mut AnyObject = unsafe { objc2::msg_send![contact, identifier] };
        let given: *mut AnyObject = unsafe { objc2::msg_send![contact, givenName] };
        let family: *mut AnyObject = unsafe { objc2::msg_send![contact, familyName] };
        let display_name = format!("{} {}", string_of(given), string_of(family))
            .trim()
            .to_string();
        if display_name.is_empty() {
            return None;
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let emails: *mut AnyObject = unsafe { objc2::msg_send![contact, emailAddresses] };
        let phones: *mut AnyObject = unsafe { objc2::msg_send![contact, phoneNumbers] };
        Some(ContactSummary {
            id: string_of(identifier),
            display_name,
            email: first_labeled_email_string(emails),
            phone: first_labeled_phone_string(phones),
        })
    }

    pub(super) fn list(query: &str, limit: usize) -> Result<Vec<ContactSummary>, String> {
        if !status().can_read() || limit == 0 {
            return Ok(Vec::new());
        }
        let Some(cls) = AnyClass::get(c"CNContactStore") else {
            return Err("CNContactStore is unavailable".to_string());
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let store: Retained<AnyObject> = unsafe {
            let raw: *mut AnyObject = objc2::msg_send![cls, alloc];
            let raw: *mut AnyObject = objc2::msg_send![raw, init];
            match Retained::from_raw(raw) {
                Some(store) => store,
                None => return Err("could not create CNContactStore".to_string()),
            }
        };
        let keys: Vec<Retained<AnyObject>> = [
            "identifier",
            "givenName",
            "familyName",
            "emailAddresses",
            "phoneNumbers",
        ]
        .iter()
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        .map(|key| unsafe { Retained::cast::<AnyObject>(NSString::from_str(key)) })
        .collect();
        let keys_array = NSArray::from_retained_slice(&keys);
        if query.is_empty() {
            let Some(request_cls) = AnyClass::get(c"CNContactFetchRequest") else {
                return Err("CNContactFetchRequest is unavailable".to_string());
            };
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let request: Retained<AnyObject> = unsafe {
                let alloc: *mut AnyObject = objc2::msg_send![request_cls, alloc];
                let raw: *mut AnyObject =
                    objc2::msg_send![alloc, initWithKeysToFetch: &*keys_array];
                match Retained::from_raw(raw) {
                    Some(request) => request,
                    None => return Err("could not create CNContactFetchRequest".to_string()),
                }
            };
            let contacts: std::sync::Arc<std::sync::Mutex<Vec<ContactSummary>>> =
                std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let collected = std::sync::Arc::clone(&contacts);
            let block = block2::RcBlock::new(move |contact: *mut AnyObject, stop: *mut Bool| {
                if let Some(summary) = contact_summary(contact) {
                    let mut guard = collected.lock().unwrap_or_else(|e| e.into_inner());
                    guard.push(summary);
                    if guard.len() >= limit {
                        drop(guard);
                        if !stop.is_null() {
                            // SAFETY: the Contacts framework passes a writable BOOL pointer.
                            unsafe { *stop = Bool::YES };
                        }
                    }
                }
            });
            let block_ref: &block2::Block<dyn Fn(*mut AnyObject, *mut Bool)> = &block;
            let mut error: *mut AnyObject = std::ptr::null_mut();
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let ok: Bool = unsafe {
                objc2::msg_send![
                    &*store,
                    enumerateContactsWithFetchRequest: &*request,
                    error: &mut error,
                    usingBlock: block_ref
                ]
            };
            if !ok.as_bool() {
                return Err(match error_description(error) {
                    Some(description) => format!("contact query failed: {description}"),
                    None => "contact query failed".to_string(),
                });
            }
            return Ok(contacts
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default());
        }
        let Some(contact_cls) = AnyClass::get(c"CNContact") else {
            return Err("CNContact is unavailable".to_string());
        };
        let ns_query = NSString::from_str(query);
        let predicate: *mut AnyObject =
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe { objc2::msg_send![contact_cls, predicateForContactsMatchingName: &*ns_query] };
        if predicate.is_null() {
            return Err("contact query predicate is unavailable".to_string());
        }
        let mut error: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let result: *mut AnyObject = unsafe {
            objc2::msg_send![
                &*store,
                unifiedContactsMatchingPredicate: predicate,
                keysToFetch: &*keys_array,
                error: &mut error
            ]
        };
        if result.is_null() {
            return Err(match error_description(error) {
                Some(description) => format!("contact query failed: {description}"),
                None => "contact query failed".to_string(),
            });
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let count: usize = unsafe { objc2::msg_send![result, count] };
        let mut contacts = Vec::new();
        for index in 0..count.min(limit) {
            let contact: *mut AnyObject = unsafe { objc2::msg_send![result, objectAtIndex: index] };
            if let Some(summary) = contact_summary(contact) {
                contacts.push(summary);
            }
        }
        Ok(contacts)
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
fn native_authorization_status() -> ContactsAccessStatus {
    apple::status()
}
#[cfg(any(target_os = "ios", target_os = "macos"))]
fn native_request_access() -> ContactsAccessStatus {
    apple::request()
}
#[cfg(any(target_os = "ios", target_os = "macos"))]
fn native_list_contacts(query: &str, limit: usize) -> Result<Vec<ContactSummary>, String> {
    apple::list(query, limit)
}

#[cfg(target_os = "android")]
mod android {
    use super::{ContactSummary, ContactsAccessStatus};
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    struct JniError(String);
    impl std::fmt::Display for JniError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl From<jni::errors::Error> for JniError {
        fn from(error: jni::errors::Error) -> Self {
            Self(error.to_string())
        }
    }

    fn attach<R>(
        work: impl FnOnce(&mut Env<'_>, &JObject) -> Result<R, JniError>,
    ) -> Result<R, String> {
        let app = crate::platform::android::android_app()
            .ok_or_else(|| "AndroidApp is not registered".to_string())?;
        let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
        let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
        if vm_ptr.is_null() || act_ptr.is_null() {
            return Err("Android JVM or activity pointer is null".to_string());
        }
        // SAFETY: the JavaVM pointer comes from the live AndroidApp handle.
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        vm.attach_current_thread(|env: &mut Env<'_>| -> Result<R, JniError> {
            let result = (|| {
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                work(env, &activity)
            })();
            if result.is_err() {
                let _ = crate::platform::clear_and_describe_exception(env);
            }
            result
        })
        .map_err(|error| error.to_string())
    }

    fn has_permission(env: &mut Env<'_>, activity: &JObject) -> Result<bool, JniError> {
        let permission = env.new_string("android.permission.READ_CONTACTS")?;
        let granted: i32 = env
            .call_method(
                activity,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission)],
            )?
            .i()?;
        Ok(granted == 0)
    }

    pub(super) fn status() -> ContactsAccessStatus {
        match attach(|env, activity| has_permission(env, activity)) {
            Ok(true) => ContactsAccessStatus::Authorized,
            Ok(false) => ContactsAccessStatus::Denied,
            Err(_) => ContactsAccessStatus::NotDetermined,
        }
    }

    pub(super) fn request() -> ContactsAccessStatus {
        if status() == ContactsAccessStatus::Authorized {
            return ContactsAccessStatus::Authorized;
        }
        let requested = attach(|env, activity| {
            let permission = env.new_string("android.permission.READ_CONTACTS")?;
            let args = env.new_object_array(1, jni_str!("java/lang/String"), JObject::null())?;
            args.set_element(env, 0, &permission)?;
            env.call_method(
                activity,
                jni_str!("requestPermissions"),
                jni_sig!("([Ljava/lang/String;I)V"),
                &[JValue::Object(&args), JValue::Int(0x4A01)],
            )?;
            Ok(())
        });
        match requested {
            Ok(()) => ContactsAccessStatus::NotDetermined,
            Err(_) => ContactsAccessStatus::Denied,
        }
    }

    pub(super) fn list(query: &str, limit: usize) -> Result<Vec<ContactSummary>, String> {
        if status() != ContactsAccessStatus::Authorized {
            return Ok(Vec::new());
        }
        attach(|env, activity| {
            let resolver = env
                .call_method(
                    activity,
                    jni_str!("getContentResolver"),
                    jni_sig!("()Landroid/content/ContentResolver;"),
                    &[],
                )?
                .l()?;
            let uri_text = env.new_string("content://com.android.contacts/data/phones")?;
            let uri = env
                .call_static_method(
                    jni_str!("android/net/Uri"),
                    jni_str!("parse"),
                    jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                    &[JValue::Object(&uri_text)],
                )?
                .l()?;
            let projection =
                env.new_object_array(3, jni_str!("java/lang/String"), JObject::null())?;
            for (index, column) in ["contact_id", "display_name", "data1"].iter().enumerate() {
                let text = env.new_string(column)?;
                projection.set_element(env, index, &text)?;
            }
            let (selection, selection_args): (JObject, JObject) = if query.is_empty() {
                (JObject::null(), JObject::null())
            } else {
                let selection = env.new_string("display_name LIKE ?")?;
                let args =
                    env.new_object_array(1, jni_str!("java/lang/String"), JObject::null())?;
                let pattern = env.new_string(format!("%{query}%"))?;
                args.set_element(env, 0, &pattern)?;
                (selection.into(), args.into())
            };
            let cursor = env
                .call_method(
                    &resolver,
                    jni_str!("query"),
                    jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
                    &[
                        JValue::Object(&uri),
                        JValue::Object(&projection),
                        JValue::Object(&selection),
                        JValue::Object(&selection_args),
                        JValue::Object(&JObject::null()),
                    ],
                )?
                .l()?;
            if cursor.is_null() {
                return Ok(Vec::new());
            }
            let rows = (|| -> Result<Vec<ContactSummary>, JniError> {
                let mut contacts = Vec::new();
                let count: i32 = env
                    .call_method(&cursor, jni_str!("getCount"), jni_sig!("()I"), &[])?
                    .i()?;
                let max = (count.max(0) as usize).min(limit);
                for _ in 0..max {
                    let has_next: bool = env
                        .call_method(&cursor, jni_str!("moveToNext"), jni_sig!("()Z"), &[])?
                        .z()?;
                    if !has_next {
                        break;
                    }
                    let mut values = [String::new(), String::new(), String::new()];
                    for (index, value) in values.iter_mut().enumerate() {
                        let column: i32 = index as i32;
                        let text: JObject = env
                            .call_method(
                                &cursor,
                                jni_str!("getString"),
                                jni_sig!("(I)Ljava/lang/String;"),
                                &[JValue::Int(column)],
                            )?
                            .l()?;
                        if !text.is_null() {
                            let text = jni::objects::JString::cast_local(env, text)?;
                            *value = text.try_to_string(env)?;
                        }
                    }
                    let display_name = values[1].trim().to_string();
                    if display_name.is_empty() && values[2].trim().is_empty() {
                        continue;
                    }
                    contacts.push(ContactSummary {
                        id: values[0].clone(),
                        display_name,
                        email: None,
                        phone: (!values[2].trim().is_empty()).then(|| values[2].clone()),
                    });
                }
                Ok(contacts)
            })();
            let closed = env.call_method(&cursor, jni_str!("close"), jni_sig!("()V"), &[]);
            if rows.is_ok() {
                closed?;
            }
            rows
        })
    }
}

#[cfg(target_os = "android")]
fn native_authorization_status() -> ContactsAccessStatus {
    android::status()
}
#[cfg(target_os = "android")]
fn native_request_access() -> ContactsAccessStatus {
    android::request()
}
#[cfg(target_os = "android")]
fn native_list_contacts(query: &str, limit: usize) -> Result<Vec<ContactSummary>, String> {
    android::list(query, limit)
}

#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
fn native_authorization_status() -> ContactsAccessStatus {
    ContactsAccessStatus::NotDetermined
}
#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
fn native_request_access() -> ContactsAccessStatus {
    ContactsAccessStatus::Denied
}
#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
fn native_list_contacts(_query: &str, _limit: usize) -> Result<Vec<ContactSummary>, String> {
    Err("contacts store is not supported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_contacts_permission_and_reachability() {
        assert!(!ContactsAccessStatus::Denied.can_read());
        assert!(ContactsAccessStatus::Denied.is_denied());
        assert!(ContactsAccessStatus::NotDetermined.needs_prompt());
        assert!(ContactsAccessStatus::Limited.can_read());
        assert!(ContactsAccessStatus::Authorized.can_read());

        let reachable = ContactSummary {
            id: "c1".to_owned(),
            display_name: "Ada".to_owned(),
            email: Some(" ada@example.com ".to_owned()),
            phone: Some("+1-555-0100".to_owned()),
        };
        let empty = ContactSummary {
            id: "c2".to_owned(),
            display_name: "No Info".to_owned(),
            email: Some("   ".to_owned()),
            phone: None,
        };
        assert_eq!(reachable.primary_contact(), Some("ada@example.com"));
        assert!(reachable.has_reachability());
        assert!(reachable.matches_query("EXAMPLE.COM"));
        assert!(reachable.matches_query("0100"));
        assert!(!reachable.matches_query("bob"));
        assert!(empty.matches_query("   "));
        assert_eq!(empty.primary_contact(), None);
        assert!(!empty.has_reachability());
    }

    #[test]
    fn maps_native_status_and_handles_denied_or_empty_results() {
        assert_eq!(
            contacts_status_from_raw(0),
            ContactsAccessStatus::NotDetermined
        );
        assert_eq!(
            contacts_status_from_raw(1),
            ContactsAccessStatus::Restricted
        );
        assert_eq!(contacts_status_from_raw(2), ContactsAccessStatus::Denied);
        assert_eq!(
            contacts_status_from_raw(3),
            ContactsAccessStatus::Authorized
        );
        assert_eq!(contacts_status_from_raw(4), ContactsAccessStatus::Limited);
        assert_eq!(
            contacts_status_from_raw(99),
            ContactsAccessStatus::NotDetermined
        );

        struct Stub;
        impl ContactsStoreBackend for Stub {
            fn authorization_status(&self) -> ContactsAccessStatus {
                ContactsAccessStatus::Denied
            }
            fn request_access(&self) -> ContactsAccessStatus {
                ContactsAccessStatus::Denied
            }
            fn list_contacts(&self, _q: &str, _l: usize) -> Result<Vec<ContactSummary>, String> {
                Ok(Vec::new())
            }
        }
        assert_eq!(
            NoopContactsStoreBackend.authorization_status(),
            ContactsAccessStatus::NotDetermined
        );
        assert_eq!(
            NoopContactsStoreBackend.request_access(),
            ContactsAccessStatus::Denied
        );
        assert!(Stub.list_contacts("ada", 10).unwrap().is_empty());
        let _ = NativeContactsStoreBackend.authorization_status();
        #[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
        assert!(NativeContactsStoreBackend.list_contacts("", 5).is_err());
    }
}
