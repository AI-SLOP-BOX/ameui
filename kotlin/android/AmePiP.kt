package ui.ame

import android.app.Activity
import android.app.PictureInPictureParams
import android.content.pm.PackageManager
import android.os.Build
import android.util.Rational

/**
 * Reference Android Picture-in-Picture host adapter for AmeUI (#2605).
 *
 * Manifest requirements:
 * - `<activity android:supportsPictureInPicture="true" ...>`
 * - `android:configChanges="screenSize|smallestScreenSize|screenLayout|orientation"`
 *
 * Rust (`src/platform/picture_in_picture.rs`) calls `enterPictureInPictureMode`
 * directly through JNI; this helper shows the Kotlin-side setup and the
 * `onPictureInPictureModeChanged` callback wired back into `PipState`.
 */
object AmePiP {
    private const val FEATURE = PackageManager.FEATURE_PICTURE_IN_PICTURE

    fun isSupported(activity: Activity): Boolean =
        activity.packageManager.hasSystemFeature(FEATURE)

    /** Clamps the ratio into Android's valid range 1/2.39 ..= 2.39. */
    fun clamp(width: Int, height: Int): Rational {
        require(width > 0 && height > 0) { "aspect ratio must be positive" }
        val ratio = width.toDouble() / height.toDouble()
        return when {
            ratio > 2.39 -> Rational(239, 100)
            ratio < 1.0 / 2.39 -> Rational(100, 239)
            else -> Rational(width, height)
        }
    }

    fun enter(activity: Activity, width: Int, height: Int, autoEnter: Boolean): Boolean {
        val builder = PictureInPictureParams.Builder().setAspectRatio(clamp(width, height))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setAutoEnterEnabled(autoEnter)
        }
        return activity.enterPictureInPictureMode(builder.build())
    }

    fun exit(activity: Activity): Boolean {
        if (!activity.isInPictureInPictureMode) return false
        return runCatching { activity.moveTaskToBack(true) }.getOrDefault(false)
    }

    /** Call from `Activity.onPictureInPictureModeChanged`. */
    fun onModeChanged(isInPip: Boolean) {
        nativeReportState(when {
            isInPip -> 2
            else -> 0
        })
    }

    private external fun nativeReportState(state: Int)
}
