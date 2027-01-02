//! Permission-aware OS calendar / event store contract (`EventKit` / `CalendarContract`) (#934).
//!
//! Defines explicit authorization states and event records so iOS/macOS
//! `EKEventStore` and Android `CalendarContract` bridges can share one API.

/// OS authorization state for calendar access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarAccessStatus {
    #[default]
    NotDetermined,
    Authorized,
    WriteOnly,
    Denied,
    Restricted,
}

impl CalendarAccessStatus {
    /// Returns `true` when reading calendar events is permitted.
    pub const fn can_read(self) -> bool {
        matches!(self, Self::Authorized)
    }

    /// Returns `true` when creating calendar events is permitted.
    pub const fn can_write(self) -> bool {
        matches!(self, Self::Authorized | Self::WriteOnly)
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

/// Minimal cross-platform calendar event descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventDraft {
    pub title: String,
    pub start_epoch_ms: i64,
    pub end_epoch_ms: i64,
    pub all_day: bool,
}

impl CalendarEventDraft {
    /// Validate that the title is non-empty and `end_epoch_ms >= start_epoch_ms`.
    pub fn is_valid(&self) -> bool {
        !self.title.trim().is_empty() && self.end_epoch_ms >= self.start_epoch_ms
    }

    /// Returns the event duration in milliseconds, or `None` if reversed or overflowing.
    #[must_use]
    pub fn duration_ms(&self) -> Option<i64> {
        let diff = self.end_epoch_ms.checked_sub(self.start_epoch_ms)?;
        (diff >= 0).then_some(diff)
    }

    /// Returns `true` when this event overlaps `other` on a half-open `[start, end)` interval.
    #[must_use]
    pub const fn overlaps(&self, other: &Self) -> bool {
        self.start_epoch_ms < self.end_epoch_ms
            && other.start_epoch_ms < other.end_epoch_ms
            && self.start_epoch_ms < other.end_epoch_ms
            && other.start_epoch_ms < self.end_epoch_ms
    }
}

/// Maps a raw `EKAuthorizationStatus` value to [`CalendarAccessStatus`].
#[must_use]
pub const fn calendar_status_from_raw(raw: isize) -> CalendarAccessStatus {
    match raw {
        0 => CalendarAccessStatus::NotDetermined,
        1 => CalendarAccessStatus::Restricted,
        2 => CalendarAccessStatus::Denied,
        3 => CalendarAccessStatus::Authorized,
        4 => CalendarAccessStatus::WriteOnly,
        _ => CalendarAccessStatus::NotDetermined,
    }
}

/// Host backend contract for the OS calendar / event store.
pub trait CalendarStoreBackend {
    /// Returns the current calendar authorization state.
    fn authorization_status(&self) -> CalendarAccessStatus;
    /// Requests calendar access from the OS, returning the resulting state.
    fn request_access(&self) -> CalendarAccessStatus;
    /// Creates an event and returns its OS identifier or launch confirmation.
    fn create_event(&self, draft: &CalendarEventDraft) -> Result<String, String>;
    /// Lists events in `[start_epoch_ms, end_epoch_ms)`, bounded by `limit`.
    fn list_events(
        &self,
        start_epoch_ms: i64,
        end_epoch_ms: i64,
        limit: usize,
    ) -> Result<Vec<CalendarEventDraft>, String>;
}

/// Default no-op backend returning explicit unsupported errors.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopCalendarStoreBackend;

impl CalendarStoreBackend for NoopCalendarStoreBackend {
    fn authorization_status(&self) -> CalendarAccessStatus {
        CalendarAccessStatus::NotDetermined
    }
    fn request_access(&self) -> CalendarAccessStatus {
        CalendarAccessStatus::Denied
    }
    fn create_event(&self, _draft: &CalendarEventDraft) -> Result<String, String> {
        Err("calendar store is not connected on this platform".to_string())
    }
    fn list_events(
        &self,
        _start_epoch_ms: i64,
        _end_epoch_ms: i64,
        _limit: usize,
    ) -> Result<Vec<CalendarEventDraft>, String> {
        Ok(Vec::new())
    }
}

/// Native OS calendar backend (`EventKit` on Apple platforms,
/// `CalendarContract` on Android).
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeCalendarStoreBackend;

impl CalendarStoreBackend for NativeCalendarStoreBackend {
    fn authorization_status(&self) -> CalendarAccessStatus {
        native_authorization_status()
    }
    fn request_access(&self) -> CalendarAccessStatus {
        native_request_access()
    }
    fn create_event(&self, draft: &CalendarEventDraft) -> Result<String, String> {
        if !draft.is_valid() {
            return Err(
                "calendar event title must be non-empty and end must follow start".to_string(),
            );
        }
        native_create_event(draft)
    }
    fn list_events(
        &self,
        start_epoch_ms: i64,
        end_epoch_ms: i64,
        limit: usize,
    ) -> Result<Vec<CalendarEventDraft>, String> {
        if end_epoch_ms < start_epoch_ms {
            return Err("calendar event query range is reversed".to_string());
        }
        native_list_events(start_epoch_ms, end_epoch_ms, limit.clamp(1, 500))
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod apple {
    use super::{CalendarAccessStatus, CalendarEventDraft, calendar_status_from_raw};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::NSString;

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

    #[link(name = "EventKit", kind = "framework")]
    unsafe extern "C" {}

    pub(super) fn status() -> CalendarAccessStatus {
        let Some(cls) = AnyClass::get(c"EKEventStore") else {
            return CalendarAccessStatus::NotDetermined;
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let raw: isize = unsafe { objc2::msg_send![cls, authorizationStatusForEntityType: 0isize] };
        calendar_status_from_raw(raw)
    }

    fn new_store() -> Option<Retained<AnyObject>> {
        let cls = AnyClass::get(c"EKEventStore")?;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let store: *mut AnyObject = objc2::msg_send![cls, alloc];
            let store: *mut AnyObject = objc2::msg_send![store, init];
            Retained::from_raw(store)
        }
    }

    pub(super) fn request() -> CalendarAccessStatus {
        if status() != CalendarAccessStatus::NotDetermined {
            return status();
        }
        let Some(store) = new_store() else {
            return CalendarAccessStatus::Denied;
        };
        let (tx, rx) = mpsc::sync_channel::<bool>(1);
        let block = block2::RcBlock::new(move |granted: Bool, _error: *mut AnyObject| {
            let _ = tx.send(granted.as_bool());
        });
        let block_ref: &block2::Block<dyn Fn(Bool, *mut AnyObject)> = &block;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let has_full_access: Bool = unsafe {
            objc2::msg_send![
                &*store,
                respondsToSelector: objc2::sel!(requestFullAccessToEventsWithCompletion:)
            ]
        };
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            if has_full_access.as_bool() {
                let _: () = objc2::msg_send![
                    &*store,
                    requestFullAccessToEventsWithCompletion: block_ref
                ];
            } else {
                let _: () = objc2::msg_send![
                    &*store,
                    requestAccessToEntityType: 0isize,
                    completionHandler: block_ref
                ];
            }
        }
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(true) => CalendarAccessStatus::Authorized,
            Ok(false) => CalendarAccessStatus::Denied,
            Err(_) => CalendarAccessStatus::NotDetermined,
        }
    }

    fn ns_date(epoch_ms: i64) -> *mut AnyObject {
        let Some(cls) = AnyClass::get(c"NSDate") else {
            return std::ptr::null_mut();
        };
        let seconds = epoch_ms as f64 / 1000.0;
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe { objc2::msg_send![cls, dateWithTimeIntervalSince1970: seconds] }
    }

    pub(super) fn create_event(draft: &CalendarEventDraft) -> Result<String, String> {
        let Some(store) = new_store() else {
            return Err("EKEventStore is unavailable".to_string());
        };
        let Some(event_cls) = AnyClass::get(c"EKEvent") else {
            return Err("EKEvent is unavailable".to_string());
        };
        let event: *mut AnyObject =
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe { objc2::msg_send![event_cls, eventWithEventStore: &*store] };
        if event.is_null() {
            return Err("could not allocate EKEvent".to_string());
        }
        let title = NSString::from_str(&draft.title);
        let start = ns_date(draft.start_epoch_ms);
        let end = ns_date(draft.end_epoch_ms);
        if start.is_null() || end.is_null() {
            return Err("calendar event dates are unavailable".to_string());
        }
        let default_calendar: *mut AnyObject =
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe { objc2::msg_send![&*store, defaultCalendarForNewEvents] };
        if default_calendar.is_null() {
            return Err("no default calendar is configured".to_string());
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        unsafe {
            let _: () = objc2::msg_send![event, setTitle: &*title];
            let _: () = objc2::msg_send![event, setStartDate: start];
            let _: () = objc2::msg_send![event, setEndDate: end];
            let _: () = objc2::msg_send![event, setAllDay: Bool::from(draft.all_day)];
            let _: () = objc2::msg_send![event, setCalendar: default_calendar];
        }
        let mut error: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let saved: Bool = unsafe {
            objc2::msg_send![
                &*store,
                saveEvent: event,
                span: 0isize,
                error: &mut error
            ]
        };
        if !saved.as_bool() {
            return Err(match error_description(error) {
                Some(description) => format!("saving the calendar event failed: {description}"),
                None => "saving the calendar event failed".to_string(),
            });
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let identifier: *mut AnyObject = unsafe { objc2::msg_send![event, eventIdentifier] };
        if identifier.is_null() {
            Ok("saved".to_string())
        } else {
            let ptr: *mut NSString = identifier.cast();
            // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
            Ok(unsafe { (*ptr).to_string() })
        }
    }

    pub(super) fn list(
        start_epoch_ms: i64,
        end_epoch_ms: i64,
        limit: usize,
    ) -> Result<Vec<CalendarEventDraft>, String> {
        if !status().can_read() {
            return Ok(Vec::new());
        }
        let Some(store) = new_store() else {
            return Err("EKEventStore is unavailable".to_string());
        };
        let start = ns_date(start_epoch_ms);
        let end = ns_date(end_epoch_ms);
        if start.is_null() || end.is_null() {
            return Err("calendar event dates are unavailable".to_string());
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let predicate: *mut AnyObject = unsafe {
            objc2::msg_send![
                &*store,
                predicateForEventsWithStartDate: start,
                endDate: end,
                calendars: std::ptr::null_mut::<AnyObject>()
            ]
        };
        if predicate.is_null() {
            return Ok(Vec::new());
        }
        let events: *mut AnyObject =
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            unsafe { objc2::msg_send![&*store, eventsMatchingPredicate: predicate] };
        if events.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: Objective-C message send uses the validated receiver and selector types.
        let count: usize = unsafe { objc2::msg_send![events, count] };
        let mut result = Vec::new();
        for index in 0..count.min(limit) {
            let event: *mut AnyObject = unsafe { objc2::msg_send![events, objectAtIndex: index] };
            if event.is_null() {
                continue;
            }
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let title_obj: *mut AnyObject = unsafe { objc2::msg_send![event, title] };
            let title = if title_obj.is_null() {
                String::new()
            } else {
                let ptr: *mut NSString = title_obj.cast();
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { (*ptr).to_string() }
            };
            let start_obj: *mut AnyObject = unsafe { objc2::msg_send![event, startDate] };
            let end_obj: *mut AnyObject = unsafe { objc2::msg_send![event, endDate] };
            // SAFETY: Objective-C message send uses the validated receiver and selector types.
            let all_day: Bool = unsafe { objc2::msg_send![event, isAllDay] };
            let start_sec: f64 = if start_obj.is_null() {
                0.0
            } else {
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { objc2::msg_send![start_obj, timeIntervalSince1970] }
            };
            let end_sec: f64 = if end_obj.is_null() {
                0.0
            } else {
                // SAFETY: Objective-C message send uses the validated receiver and selector types.
                unsafe { objc2::msg_send![end_obj, timeIntervalSince1970] }
            };
            result.push(CalendarEventDraft {
                title,
                start_epoch_ms: (start_sec * 1000.0) as i64,
                end_epoch_ms: (end_sec * 1000.0) as i64,
                all_day: all_day.as_bool(),
            });
        }
        Ok(result)
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
fn native_authorization_status() -> CalendarAccessStatus {
    apple::status()
}
#[cfg(any(target_os = "ios", target_os = "macos"))]
fn native_request_access() -> CalendarAccessStatus {
    apple::request()
}
#[cfg(any(target_os = "ios", target_os = "macos"))]
fn native_create_event(draft: &CalendarEventDraft) -> Result<String, String> {
    apple::create_event(draft)
}
#[cfg(any(target_os = "ios", target_os = "macos"))]
fn native_list_events(
    start_epoch_ms: i64,
    end_epoch_ms: i64,
    limit: usize,
) -> Result<Vec<CalendarEventDraft>, String> {
    apple::list(start_epoch_ms, end_epoch_ms, limit)
}

#[cfg(target_os = "android")]
mod android {
    use super::{CalendarAccessStatus, CalendarEventDraft};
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
        let permission = env.new_string("android.permission.READ_CALENDAR")?;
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

    pub(super) fn status() -> CalendarAccessStatus {
        match attach(|env, activity| has_permission(env, activity)) {
            Ok(true) => CalendarAccessStatus::Authorized,
            Ok(false) => CalendarAccessStatus::Denied,
            Err(_) => CalendarAccessStatus::NotDetermined,
        }
    }

    pub(super) fn request() -> CalendarAccessStatus {
        if status() == CalendarAccessStatus::Authorized {
            return CalendarAccessStatus::Authorized;
        }
        let requested = attach(|env, activity| {
            let permission = env.new_string("android.permission.READ_CALENDAR")?;
            let args = env.new_object_array(1, jni_str!("java/lang/String"), JObject::null())?;
            args.set_element(env, 0, &permission)?;
            env.call_method(
                activity,
                jni_str!("requestPermissions"),
                jni_sig!("([Ljava/lang/String;I)V"),
                &[JValue::Object(&args), JValue::Int(0x4A02)],
            )?;
            Ok(())
        });
        match requested {
            Ok(()) => CalendarAccessStatus::NotDetermined,
            Err(_) => CalendarAccessStatus::Denied,
        }
    }

    pub(super) fn create_event(draft: &CalendarEventDraft) -> Result<String, String> {
        attach(|env, activity| {
            let action = env.new_string("android.intent.action.INSERT")?;
            let uri_text = env.new_string("content://com.android.calendar/events")?;
            let data = env
                .call_static_method(
                    jni_str!("android/net/Uri"),
                    jni_str!("parse"),
                    jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                    &[JValue::Object(&uri_text)],
                )?
                .l()?;
            let intent = env.new_object(
                jni_str!("android/content/Intent"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&action)],
            )?;
            env.call_method(
                &intent,
                jni_str!("setData"),
                jni_sig!("(Landroid/net/Uri;)Landroid/content/Intent;"),
                &[JValue::Object(&data)],
            )?;
            let title: JObject = env.new_string(&draft.title)?.into();
            let key_title: JObject = env.new_string("title")?.into();
            let key_begin: JObject = env.new_string("beginTime")?.into();
            let key_end: JObject = env.new_string("endTime")?.into();
            let key_all_day: JObject = env.new_string("allDay")?.into();
            env.call_method(
                &intent,
                jni_str!("putExtra"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"),
                &[JValue::Object(&key_title), JValue::Object(&title)],
            )?;
            env.call_method(
                &intent,
                jni_str!("putExtra"),
                jni_sig!("(Ljava/lang/String;J)Landroid/content/Intent;"),
                &[
                    JValue::Object(&key_begin),
                    JValue::Long(draft.start_epoch_ms),
                ],
            )?;
            env.call_method(
                &intent,
                jni_str!("putExtra"),
                jni_sig!("(Ljava/lang/String;J)Landroid/content/Intent;"),
                &[JValue::Object(&key_end), JValue::Long(draft.end_epoch_ms)],
            )?;
            env.call_method(
                &intent,
                jni_str!("putExtra"),
                jni_sig!("(Ljava/lang/String;Z)Landroid/content/Intent;"),
                &[JValue::Object(&key_all_day), JValue::Bool(draft.all_day)],
            )?;
            env.call_method(
                &*activity,
                jni_str!("startActivity"),
                jni_sig!("(Landroid/content/Intent;)V"),
                &[JValue::Object(&intent)],
            )?;
            Ok("calendar activity".to_string())
        })
    }

    pub(super) fn list(
        start_epoch_ms: i64,
        end_epoch_ms: i64,
        limit: usize,
    ) -> Result<Vec<CalendarEventDraft>, String> {
        if status() != CalendarAccessStatus::Authorized {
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
            let uri_text = env.new_string("content://com.android.calendar/events")?;
            let uri = env
                .call_static_method(
                    jni_str!("android/net/Uri"),
                    jni_str!("parse"),
                    jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                    &[JValue::Object(&uri_text)],
                )?
                .l()?;
            let projection =
                env.new_object_array(4, jni_str!("java/lang/String"), JObject::null())?;
            for (index, column) in ["title", "dtstart", "dtend", "allDay"].iter().enumerate() {
                let text = env.new_string(column)?;
                projection.set_element(env, index, &text)?;
            }
            let selection = env.new_string("dtstart < ? AND dtend > ?")?;
            let args = env.new_object_array(2, jni_str!("java/lang/String"), JObject::null())?;
            let end_text = env.new_string(end_epoch_ms.to_string())?;
            let start_text = env.new_string(start_epoch_ms.to_string())?;
            args.set_element(env, 0, &end_text)?;
            args.set_element(env, 1, &start_text)?;
            let cursor = env
                .call_method(
                    &resolver,
                    jni_str!("query"),
                    jni_sig!("(Landroid/net/Uri;[Ljava/lang/String;Ljava/lang/String;[Ljava/lang/String;Ljava/lang/String;)Landroid/database/Cursor;"),
                    &[
                        JValue::Object(&uri),
                        JValue::Object(&projection),
                        JValue::Object(&selection),
                        JValue::Object(&args),
                        JValue::Object(&JObject::null()),
                    ],
                )?
                .l()?;
            if cursor.is_null() {
                return Ok(Vec::new());
            }
            let rows = (|| -> Result<Vec<CalendarEventDraft>, JniError> {
                let mut events = Vec::new();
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
                    let mut title = String::new();
                    let title_obj: JObject = env
                        .call_method(
                            &cursor,
                            jni_str!("getString"),
                            jni_sig!("(I)Ljava/lang/String;"),
                            &[JValue::Int(0)],
                        )?
                        .l()?;
                    if !title_obj.is_null() {
                        let title_string = jni::objects::JString::cast_local(env, title_obj)?;
                        title = title_string.try_to_string(env)?;
                    }
                    let start = env
                        .call_method(
                            &cursor,
                            jni_str!("getLong"),
                            jni_sig!("(I)J"),
                            &[JValue::Int(1)],
                        )?
                        .j()?;
                    let end = env
                        .call_method(
                            &cursor,
                            jni_str!("getLong"),
                            jni_sig!("(I)J"),
                            &[JValue::Int(2)],
                        )?
                        .j()?;
                    let all_day = env
                        .call_method(
                            &cursor,
                            jni_str!("getInt"),
                            jni_sig!("(I)I"),
                            &[JValue::Int(3)],
                        )?
                        .i()?
                        != 0;
                    if !title.trim().is_empty() {
                        events.push(CalendarEventDraft {
                            title,
                            start_epoch_ms: start,
                            end_epoch_ms: end,
                            all_day,
                        });
                    }
                }
                Ok(events)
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
fn native_authorization_status() -> CalendarAccessStatus {
    android::status()
}
#[cfg(target_os = "android")]
fn native_request_access() -> CalendarAccessStatus {
    android::request()
}
#[cfg(target_os = "android")]
fn native_create_event(draft: &CalendarEventDraft) -> Result<String, String> {
    android::create_event(draft)
}
#[cfg(target_os = "android")]
fn native_list_events(
    start_epoch_ms: i64,
    end_epoch_ms: i64,
    limit: usize,
) -> Result<Vec<CalendarEventDraft>, String> {
    android::list(start_epoch_ms, end_epoch_ms, limit)
}

#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
fn native_authorization_status() -> CalendarAccessStatus {
    CalendarAccessStatus::NotDetermined
}
#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
fn native_request_access() -> CalendarAccessStatus {
    CalendarAccessStatus::Denied
}
#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
fn native_create_event(_draft: &CalendarEventDraft) -> Result<String, String> {
    Err("calendar store is not supported on this platform".to_string())
}
#[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
fn native_list_events(
    _start_epoch_ms: i64,
    _end_epoch_ms: i64,
    _limit: usize,
) -> Result<Vec<CalendarEventDraft>, String> {
    Err("calendar store is not supported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_calendar_permissions_and_event_validity() {
        assert!(!CalendarAccessStatus::NotDetermined.can_read());
        assert!(CalendarAccessStatus::NotDetermined.needs_prompt());
        assert!(CalendarAccessStatus::Denied.is_denied());
        assert!(CalendarAccessStatus::Restricted.is_denied());
        assert!(CalendarAccessStatus::WriteOnly.can_write());
        assert!(!CalendarAccessStatus::WriteOnly.can_read());
        assert!(CalendarAccessStatus::Authorized.can_read());
        assert!(CalendarAccessStatus::Authorized.can_write());

        let ok = CalendarEventDraft {
            title: "Standup".to_owned(),
            start_epoch_ms: 1_000,
            end_epoch_ms: 2_000,
            all_day: false,
        };
        let overlap = CalendarEventDraft {
            title: "Sync".to_owned(),
            start_epoch_ms: 1_500,
            end_epoch_ms: 3_000,
            all_day: false,
        };
        let adjacent = CalendarEventDraft {
            title: "Next".to_owned(),
            start_epoch_ms: 2_000,
            end_epoch_ms: 3_000,
            all_day: false,
        };
        let bad = CalendarEventDraft {
            title: "  ".to_owned(),
            start_epoch_ms: 2_000,
            end_epoch_ms: 1_000,
            all_day: false,
        };
        assert!(ok.is_valid());
        assert_eq!(ok.duration_ms(), Some(1_000));
        assert!(ok.overlaps(&overlap));
        assert!(!ok.overlaps(&adjacent));
        assert!(!bad.is_valid());
        assert_eq!(bad.duration_ms(), None);
    }

    #[test]
    fn maps_calendar_status_and_reports_unsupported_fallbacks() {
        assert_eq!(
            calendar_status_from_raw(0),
            CalendarAccessStatus::NotDetermined
        );
        assert_eq!(
            calendar_status_from_raw(1),
            CalendarAccessStatus::Restricted
        );
        assert_eq!(calendar_status_from_raw(2), CalendarAccessStatus::Denied);
        assert_eq!(
            calendar_status_from_raw(3),
            CalendarAccessStatus::Authorized
        );
        assert_eq!(calendar_status_from_raw(4), CalendarAccessStatus::WriteOnly);

        let draft = CalendarEventDraft {
            title: "Standup".to_owned(),
            start_epoch_ms: 1_000,
            end_epoch_ms: 2_000,
            all_day: false,
        };
        assert!(NoopCalendarStoreBackend.create_event(&draft).is_err());
        assert_eq!(
            NoopCalendarStoreBackend.authorization_status(),
            CalendarAccessStatus::NotDetermined
        );
        let invalid = CalendarEventDraft {
            title: " ".to_owned(),
            start_epoch_ms: 1_000,
            end_epoch_ms: 2_000,
            all_day: false,
        };
        assert!(NativeCalendarStoreBackend.create_event(&invalid).is_err());
        assert!(
            NativeCalendarStoreBackend
                .list_events(2_000, 1_000, 10)
                .is_err()
        );
        #[cfg(not(any(target_os = "ios", target_os = "macos", target_os = "android")))]
        assert!(NativeCalendarStoreBackend.create_event(&draft).is_err());
    }
}
