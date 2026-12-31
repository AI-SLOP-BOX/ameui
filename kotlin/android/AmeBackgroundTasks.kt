package ui.ame

import android.content.Context
import android.os.PowerManager

/**
 * Reference Android background task lease adapter for AmeUI (#2607).
 *
 * Rust (`src/platform/background_task.rs`) acquires a bounded
 * `PARTIAL_WAKE_LOCK` through JNI. This helper documents the same contract and
 * shows the WorkManager mapping for longer-lived work:
 *
 * - Short leases (<= 30s): `PARTIAL_WAKE_LOCK` with an explicit timeout.
 * - Deferred / longer work: enqueue a `OneTimeWorkRequest`, using
 *   `setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)` on
 *   API 31+ (`ExpeditedWorkRequest`).
 */
object AmeBackgroundTasks {
    private const val TIMEOUT_MS = 30_000L

    fun acquireWakeLock(context: Context, name: String): PowerManager.WakeLock? {
        val manager = context.getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return null
        return manager.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "ame-ui:$name").apply {
            setReferenceCounted(false)
            acquire(TIMEOUT_MS)
        }
    }

    fun release(lock: PowerManager.WakeLock?) {
        if (lock != null && lock.isHeld) lock.release()
    }

    /* WorkManager alternative:
    val request = OneTimeWorkRequestBuilder<SyncWorker>()
        .setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST) // API 31+
        .setInitialDelay(0, TimeUnit.MILLISECONDS)
        .build()
    WorkManager.getInstance(context).enqueueUniqueWork(name, ExistingWorkPolicy.REPLACE, request)
    */
}
