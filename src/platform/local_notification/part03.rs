#[cfg(target_os = "android")]
pub(crate) mod android {
    use super::super::{
        LocalNotification, LocalNotificationPermission, android_notification_channel_id,
    };
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    struct JniError(String);

    impl std::fmt::Display for JniError {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(&self.0)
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
        let vm = unsafe { JavaVM::from_raw(vm_ptr) };
        vm.attach_current_thread(|env: &mut Env<'_>| -> Result<R, JniError> {
            let result = (|| {
                let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
                work(env, &activity)
            })();
            if result.is_err() {
                env.exception_clear();
            }
            result
        })
        .map_err(|error| error.to_string())
    }

    fn sdk_int(env: &mut Env<'_>) -> Result<i32, JniError> {
        Ok(env
            .get_static_field(
                jni_str!("android/os/Build$VERSION"),
                jni_str!("SDK_INT"),
                jni_sig!("I"),
            )?
            .i()?)
    }

    fn notification_manager(
        env: &mut Env<'_>,
        activity: &JObject,
    ) -> Result<jni::sys::jobject, JniError> {
        let service = env.new_string("notification")?;
        let manager = env
            .call_method(
                activity,
                jni_str!("getSystemService"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"),
                &[JValue::Object(&service)],
            )?
            .l()?;
        Ok(manager.as_raw())
    }

    fn has_post_notifications(env: &mut Env<'_>, activity: &JObject) -> Result<bool, JniError> {
        let sdk = sdk_int(env)?;
        if sdk < 33 {
            return Ok(true);
        }
        let permission = env.new_string("android.permission.POST_NOTIFICATIONS")?;
        let result: i32 = env
            .call_method(
                activity,
                jni_str!("checkSelfPermission"),
                jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission)],
            )?
            .i()?;
        Ok(result == 0)
    }

    pub(super) fn permission() -> LocalNotificationPermission {
        match attach(|env, activity| has_post_notifications(env, activity)) {
            Ok(true) => LocalNotificationPermission::Granted,
            Ok(false) => LocalNotificationPermission::Denied,
            Err(_) => LocalNotificationPermission::NotDetermined,
        }
    }

    pub(super) fn request_permission() -> LocalNotificationPermission {
        let result = attach(|env, activity| {
            if has_post_notifications(env, activity)? {
                return Ok(LocalNotificationPermission::Granted);
            }
            let permission = env.new_string("android.permission.POST_NOTIFICATIONS")?;
            let args = env.new_object_array(1, jni_str!("java/lang/String"), JObject::null())?;
            args.set_element(env, 0, &permission)?;
            env.call_method(
                activity,
                jni_str!("requestPermissions"),
                jni_sig!("([Ljava/lang/String;I)V"),
                &[JValue::Object(&args), JValue::Int(0x4201)],
            )?;
            Ok(LocalNotificationPermission::NotDetermined)
        });
        match result {
            Ok(status) => status,
            Err(_) => LocalNotificationPermission::Denied,
        }
    }

    pub(super) fn send(notification: &LocalNotification) -> Result<(), String> {
        let channel_id =
            android_notification_channel_id(notification.channel.as_deref()).to_string();
        attach(|env, activity| {
            let manager_raw = notification_manager(env, activity)?;
            if manager_raw.is_null() {
                return Err(JniError("NotificationManager is unavailable".to_string()));
            }
            let manager = ManuallyDrop::new(unsafe { JObject::from_raw(env, manager_raw) });
            let sdk = sdk_int(env)?;
            let channel = env.new_string(&channel_id)?;
            if sdk >= 26 {
                let importance = env
                    .get_static_field(
                        jni_str!("android/app/NotificationManager"),
                        jni_str!("IMPORTANCE_DEFAULT"),
                        jni_sig!("I"),
                    )
                    .ok()
                    .and_then(|value| value.i().ok())
                    .unwrap_or(3);
                let name = env.new_string(&channel_id)?;
                let native_channel = env.new_object(
                    jni_str!("android/app/NotificationChannel"),
                    jni_sig!("(Ljava/lang/String;Ljava/lang/CharSequence;I)V"),
                    &[
                        JValue::Object(&channel),
                        JValue::Object(&name),
                        JValue::Int(importance),
                    ],
                )?;
                env.call_method(
                    &*manager,
                    jni_str!("createNotificationChannel"),
                    jni_sig!("(Landroid/app/NotificationChannel;)V"),
                    &[JValue::Object(&native_channel)],
                )?;
            }
            let builder = if sdk >= 26 {
                env.new_object(
                    jni_str!("android/app/Notification$Builder"),
                    jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
                    &[JValue::Object(activity), JValue::Object(&channel)],
                )?
            } else {
                env.new_object(
                    jni_str!("android/app/Notification$Builder"),
                    jni_sig!("(Landroid/content/Context;)V"),
                    &[JValue::Object(activity)],
                )?
            };
            let title = env.new_string(&notification.title)?;
            let body = env.new_string(&notification.body)?;
            env.call_method(
                &builder,
                jni_str!("setContentTitle"),
                jni_sig!("(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;"),
                &[JValue::Object(&title)],
            )?;
            env.call_method(
                &builder,
                jni_str!("setContentText"),
                jni_sig!("(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;"),
                &[JValue::Object(&body)],
            )?;
            let mut icon = 0;
            if let Ok(app_info) = env
                .call_method(
                    activity,
                    jni_str!("getApplicationInfo"),
                    jni_sig!("()Landroid/content/pm/ApplicationInfo;"),
                    &[],
                )
                .and_then(|value| value.l())
            {
                if !app_info.is_null() {
                    icon = env
                        .get_field(&app_info, jni_str!("icon"), jni_sig!("I"))
                        .ok()
                        .and_then(|value| value.i().ok())
                        .unwrap_or(0);
                }
            }
            if icon == 0 {
                icon = env
                    .get_static_field(
                        jni_str!("android/R$drawable"),
                        jni_str!("ic_dialog_info"),
                        jni_sig!("I"),
                    )
                    .ok()
                    .and_then(|value| value.i().ok())
                    .unwrap_or(0);
            }
            env.call_method(
                &builder,
                jni_str!("setSmallIcon"),
                jni_sig!("(I)Landroid/app/Notification$Builder;"),
                &[JValue::Int(icon)],
            )?;
            let built = env
                .call_method(
                    &builder,
                    jni_str!("build"),
                    jni_sig!("()Landroid/app/Notification;"),
                    &[],
                )?
                .l()?;
            let tag = env.new_string(&notification.id)?;
            env.call_method(
                &*manager,
                jni_str!("notify"),
                jni_sig!("(Ljava/lang/String;ILandroid/app/Notification;)V"),
                &[JValue::Object(&tag), JValue::Int(0), JValue::Object(&built)],
            )?;
            Ok(())
        })
        .map_err(|error| error)
    }

    pub(super) fn cancel(id: &str) -> Result<(), String> {
        attach(|env, activity| {
            let manager_raw = notification_manager(env, activity)?;
            if manager_raw.is_null() {
                return Err(JniError("NotificationManager is unavailable".to_string()));
            }
            let manager = ManuallyDrop::new(unsafe { JObject::from_raw(env, manager_raw) });
            let tag = env.new_string(id)?;
            env.call_method(
                &*manager,
                jni_str!("cancel"),
                jni_sig!("(Ljava/lang/String;I)V"),
                &[JValue::Object(&tag), JValue::Int(0)],
            )?;
            Ok(())
        })
        .map_err(|error| error)
    }
}
