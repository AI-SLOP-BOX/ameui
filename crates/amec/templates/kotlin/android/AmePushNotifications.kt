package ui.ame

import android.Manifest
import android.app.Activity
import android.content.pm.PackageManager
import android.os.Build
import java.lang.ref.WeakReference

/**
 * Reference Android FCM push adapter for AmeUI (#2609).
 *
 * Requirements:
 * - Add `google-services.json` and the Firebase Messaging dependency in the
 *   host app (Firebase is intentionally kept out of AmeUI's Rust deps).
 * - Declare `POST_NOTIFICATIONS` in the manifest (API 33+).
 * - Create a notification channel before posting notifications.
 *
 * Rust (`src/platform/push_notifications.rs`) calls the static
 * `requestPermission()` via JNI; token and tap payloads are forwarded through
 * the `ame_push_report_token`, `ame_push_report_registration_failed`, and
 * `ame_push_deliver_payload` C-ABI exports.
 */
object AmePushNotifications {
    @Volatile
    private var currentActivity: WeakReference<Activity>? = null

    fun attach(activity: Activity) {
        currentActivity = WeakReference(activity)
    }

    fun detach(activity: Activity) {
        if (currentActivity?.get() === activity) {
            currentActivity = null
        }
    }

    /** 0 = not determined, 1 = granted, 2 = denied, 3 = unsupported. */
    @JvmStatic
    fun requestPermission(): Int {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return 1
        val activity = currentActivity?.get() ?: return 0
        val granted = activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
        if (granted) return 1
        activity.runOnUiThread {
            if (!activity.isFinishing && !activity.isDestroyed) {
                activity.requestPermissions(
                    arrayOf(Manifest.permission.POST_NOTIFICATIONS),
                    REQUEST_NOTIFICATIONS
                )
            }
        }
        return 0
    }

    const val REQUEST_NOTIFICATIONS = 0x5055

    /** Send this token to your backend for FCM fan-out. */
    @JvmStatic
    fun onNewToken(token: String) {
        nativeReportToken(token)
    }

    @JvmStatic
    fun onTokenError(message: String) {
        nativeReportRegistrationFailed(message)
    }

    /** Route notification tap extras (id / route) into Rust NotificationPayload. */
    @JvmStatic
    fun onNotificationOpened(id: String, route: String?, coldStart: Boolean) {
        nativeDeliverPayload(id, route, coldStart)
    }

    private external fun nativeReportToken(token: String)
    private external fun nativeReportRegistrationFailed(message: String)
    private external fun nativeDeliverPayload(id: String, route: String?, coldStart: Boolean)
}

/*
class AmeFirebaseMessagingService : FirebaseMessagingService() {
    override fun onNewToken(token: String) = AmePushNotifications.onNewToken(token)

    override fun onMessageReceived(message: RemoteMessage) {
        // Build and post a notification on the "ame_default" channel; include
        // data["id"] and data["route"] extras for notification taps.
    }
}
*/
