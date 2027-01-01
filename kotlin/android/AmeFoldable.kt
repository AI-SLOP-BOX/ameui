package ui.ame

import android.app.Activity
import android.content.res.Configuration
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import androidx.window.layout.WindowLayoutInfo

/**
 * Reference Android Jetpack WindowManager folding adapter for AmeUI (#2613).
 *
 * Collect `windowLayoutInfo` on the UI/lifecycle scope and forward each
 * `FoldingFeature` to `set_foldable_state` in Rust via the
 * `ame_foldable_report(posture, x, y, width, height)` C-ABI export
 * (0 = unknown, 1 = flat, 2 = half-opened). Bounds arrive in physical pixels
 * and are divided by the display density to get logical pixels.
 *
 * Split-pane layouts should avoid `FoldableState.first_blocking_hinge`
 * rects when the posture is HALF_OPENED, e.g.:
 *
 * ```kotlin
 * val hinge = foldableState.firstBlockingHinge(splitRect)
 * if (hinge == null) placeBothPanes(splitRect) else placePanesAround(hinge)
 * ```
 *
 * Add `androidx.window:window` to the host app's dependencies.
 */
class AmeFoldableObserver(private val activity: Activity) {
    fun observe(info: WindowLayoutInfo) {
        val feature = info.displayFeatures.filterIsInstance<FoldingFeature>().firstOrNull()
        if (feature == null) {
            report(0, 0f, 0f, 0f, 0f)
            return
        }
        val posture = when (feature.state) {
            FoldingFeature.State.HALF_OPENED -> 2
            FoldingFeature.State.FLAT -> 1
            else -> 0
        }
        // Only separating hinges/occlusions block layout.
        val bounds = if (feature.isSeparating) feature.bounds else android.graphics.Rect()
        val density = activity.resources.displayMetrics.density
        val scale = if (density > 0f) density else 1f
        report(
            posture,
            bounds.left / scale,
            bounds.top / scale,
            bounds.width() / scale,
            bounds.height() / scale,
        )
    }

    fun observeOrientation(configuration: Configuration) {
        if (configuration.orientation == Configuration.ORIENTATION_LANDSCAPE) {
            // WindowLayoutInfo updates on rotation via WindowInfoTracker; nothing extra needed.
        }
    }

    private fun report(posture: Int, x: Float, y: Float, w: Float, h: Float) {
        nativeReport(posture, x, y, w, h)
    }

    private external fun nativeReport(posture: Int, x: Float, y: Float, w: Float, h: Float)
}

/*
activity.lifecycleScope.launch {
    WindowInfoTracker.getOrCreate(activity).windowLayoutInfo(activity).collect { info ->
        observer.observe(info)
    }
}
*/
