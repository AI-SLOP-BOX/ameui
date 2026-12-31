// Google Play In-App Review reference adapter for `InAppReviewBackend` (#2601).
//
// Mirrors `src/platform/in_app_review.rs`. Register with
// `set_in_app_review_host_backend` from the host activity.
//
// Play Core is an optional host Gradle dependency (keep Rust free of a hard
// Play Services requirement):
//   implementation("com.google.android.play:review:2.0.2")
//   implementation("com.google.android.play:review-ktx:2.0.2")
//
// The OS controls whether the dialog actually appears, so a completed flow
// reports `Requested` regardless of whether UI was displayed.

package ui.ame.mobile

import android.app.Activity
import com.google.android.play.core.review.ReviewManagerFactory

class AmeInAppReview(private val activity: Activity) {
    private val manager by lazy { ReviewManagerFactory.create(activity) }

    /**
     * Launches the Play In-App Review flow. Calls [onResult] with true when
     * the flow completes and was forwarded to Play (maps to `Requested`).
     */
    fun requestReview(onResult: (Boolean) -> Unit = {}) {
        manager.requestReviewFlow().addOnCompleteListener { task ->
            if (!task.isSuccessful) {
                onResult(false)
                return@addOnCompleteListener
            }
            val info = task.result
            manager.launchReviewFlow(activity, info).addOnCompleteListener {
                onResult(true)
            }
        }
    }
}

/** Once-per-threshold gate matching `ReviewPromptGate`. */
class AmeReviewPromptGate(private val minimumEvents: Int = 3) {
    private var eventCount = 0
    var hasRequested: Boolean = false
        private set

    fun recordEventAndMaybeRequest(backend: AmeInAppReview): Boolean {
        eventCount += 1
        if (hasRequested || eventCount < minimumEvents) return false
        hasRequested = true
        backend.requestReview()
        return true
    }
}
