package dev.ameui.starter

import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.os.Handler
import android.os.Looper
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

/**
 * Reference Android host bridge for the Ame UI starter (#2566).
 *
 * The Rust starter (`rust/src/lib.rs`) registers host adapters that call the
 * static methods below through JNI, and the callbacks at the bottom report
 * results back into the Rust host-hook slots:
 *
 *  - runtime permissions: `requestPermissions` / `onRequestPermissionsResult`
 *  - TalkBack announcements: `announce`
 *  - background task leases: `beginBackgroundTask` / `endBackgroundTask`
 *
 * Optional starter templates for billing, BLE, geolocation and WebAuthn live
 * in `AmeOptionalStarters.kt`.
 */
object AmeHostBridge {
    // Must match `permission_code` in `rust/src/lib.rs`.
    const val PERMISSION_CAMERA = 0
    const val PERMISSION_MICROPHONE = 1
    const val PERMISSION_PHOTOS = 2
    const val PERMISSION_LOCATION = 3
    const val PERMISSION_NOTIFICATIONS = 4
    const val PERMISSION_CONTACTS = 5
    const val PERMISSION_CALENDAR = 6

    private const val REQUEST_BASE = 0x414d

    init {
        System.loadLibrary("ame_android_starter")
    }

    /**
     * Starts an Android runtime-permission prompt for the Ame `Permission`
     * code. The result arrives in [onRequestPermissionsResult].
     */
    @JvmStatic
    fun requestPermission(activity: Activity, permission: Int) {
        val manifest = manifestPermission(permission) ?: return
        if (activity.checkSelfPermission(manifest) == PackageManager.PERMISSION_GRANTED) {
            nativePermissionResult(permission, 0)
            return
        }
        activity.requestPermissions(arrayOf(manifest), REQUEST_BASE + permission)
    }

    /**
     * Forward `Activity.onRequestPermissionsResult` here from your activity
     * subclass. Grant results map to Ame `PermissionStatus`: 0 granted,
     * 1 denied, 2 permanently denied.
     */
    @JvmStatic
    fun onRequestPermissionsResult(
        activity: Activity,
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        val permission = requestCode - REQUEST_BASE
        if (permission !in PERMISSION_CAMERA..PERMISSION_CALENDAR) return
        val granted = grantResults.isNotEmpty() && grantResults[0] == PackageManager.PERMISSION_GRANTED
        val status = when {
            granted -> 0
            permissions.isNotEmpty() && activity.shouldShowRequestPermissionRationale(permissions[0]) -> 1
            else -> 2
        }
        nativePermissionResult(permission, status)
    }

    /** Posts a TalkBack announcement when an accessibility service is running. */
    @JvmStatic
    fun announce(activity: Activity, text: String): Boolean {
        if (text.isEmpty()) return false
        val manager = activity.getSystemService(Context.ACCESSIBILITY_SERVICE) as? AccessibilityManager
            ?: return false
        if (!manager.isEnabled) return false
        val event = AccessibilityEvent.obtain(AccessibilityEvent.TYPE_ANNOUNCEMENT)
        event.text.add(text)
        event.className = AmeHostBridge::class.java.name
        event.packageName = activity.packageName
        manager.sendAccessibilityEvent(event)
        return true
    }

    private val mainHandler = Handler(Looper.getMainLooper())
    private val leases = ConcurrentHashMap<Int, Runnable>()
    private val nextLease = AtomicInteger(1)

    /**
     * Android has no direct equivalent of `UIApplication.beginBackgroundTask`.
     * This reference lease keeps a bounded 30-second timer that mirrors the iOS
     * ceiling; replace it with a foreground service or WorkManager for real
     * background work.
     */
    @JvmStatic
    fun beginBackgroundTask(activity: Activity, name: String): Int {
        val handle = nextLease.getAndIncrement()
        val timeout = Runnable { endBackgroundTask(handle) }
        leases[handle] = timeout
        mainHandler.postDelayed(timeout, 30_000L)
        if (leases[handle] !== timeout) {
            mainHandler.removeCallbacks(timeout)
        }
        return handle
    }

    @JvmStatic
    fun endBackgroundTask(handle: Int) {
        val timeout = leases.remove(handle) ?: return
        mainHandler.removeCallbacks(timeout)
    }

    private fun manifestPermission(permission: Int): String? = when (permission) {
        PERMISSION_CAMERA -> android.Manifest.permission.CAMERA
        PERMISSION_MICROPHONE -> android.Manifest.permission.RECORD_AUDIO
        PERMISSION_PHOTOS -> if (android.os.Build.VERSION.SDK_INT >= 33) {
            android.Manifest.permission.READ_MEDIA_IMAGES
        } else {
            android.Manifest.permission.READ_EXTERNAL_STORAGE
        }
        PERMISSION_LOCATION -> android.Manifest.permission.ACCESS_FINE_LOCATION
        PERMISSION_NOTIFICATIONS -> android.Manifest.permission.POST_NOTIFICATIONS
        PERMISSION_CONTACTS -> android.Manifest.permission.READ_CONTACTS
        PERMISSION_CALENDAR -> android.Manifest.permission.READ_CALENDAR
        else -> null
    }

    @JvmStatic
    external fun nativePermissionResult(permission: Int, status: Int)
}
