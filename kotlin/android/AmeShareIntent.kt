package ui.ame

import android.app.Activity
import android.content.Intent
import android.os.Build
import android.net.Uri
import android.provider.OpenableColumns
import java.io.File
import java.util.UUID

/**
 * Reference Android incoming share (ACTION_SEND / ACTION_SEND_MULTIPLE)
 * adapter for AmeUI (#2612).
 *
 * Manifest intent filter on the host activity:
 *
 * ```xml
 * <intent-filter>
 *   <action android:name="android.intent.action.SEND" />
 *   <action android:name="android.intent.action.SEND_MULTIPLE" />
 *   <category android:name="android.intent.category.DEFAULT" />
 *   <data android:mimeType="text/*" />
 *   <data android:mimeType="image/*" />
 *   <data android:mimeType="application/*" />
 * </intent-filter>
 * ```
 *
 * `content://` streams are copied into app-private `filesDir/shared` temp
 * storage with a 16 MiB cap, then forwarded to `IncomingShareQueue` through
 * the Rust `ame_share_push_text` / `ame_share_push_file` C-ABI exports.
 */
object AmeShareIntent {
    const val MAX_SHARED_FILE_BYTES = 16 * 1024 * 1024
    const val MAX_SHARED_FILES = 32
    const val MAX_TOTAL_SHARED_BYTES = 64 * 1024 * 1024

    fun handle(activity: Activity) {
        val intent = activity.intent ?: return
        when (intent.action) {
            Intent.ACTION_SEND -> handleSingle(activity, intent)
            Intent.ACTION_SEND_MULTIPLE -> {
                val uris: List<Uri> = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM, Uri::class.java) ?: emptyList()
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM) ?: emptyList()
                }
                var total = 0L
                for (uri in uris.take(MAX_SHARED_FILES)) {
                    val copied = copyAndPush(activity, uri, intent.type, MAX_TOTAL_SHARED_BYTES - total) ?: continue
                    total += copied
                    if (total >= MAX_TOTAL_SHARED_BYTES) break
                }
            }
        }
    }

    private fun handleSingle(activity: Activity, intent: Intent) {
        intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.takeIf { it.isNotBlank() }?.let {
            nativePushText(it)
        }
        val uri: Uri? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra(Intent.EXTRA_STREAM)
        }
        if (uri != null) copyAndPush(activity, uri, intent.type, MAX_SHARED_FILE_BYTES)
    }

    private fun copyAndPush(activity: Activity, uri: Uri, mimeType: String?, available: Long): Long? {
        if (available <= 0) return null
        val dir = File(activity.filesDir, "shared").apply { mkdirs() }
        val target = File(dir, UUID.randomUUID().toString())
        val limit = minOf(MAX_SHARED_FILE_BYTES.toLong(), available)
        var copied = 0L
        try {
            val input = activity.contentResolver.openInputStream(uri) ?: return null
            input.use { stream ->
                target.outputStream().use { output ->
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        val read = stream.read(buffer)
                        if (read < 0) break
                        copied += read
                        if (copied > limit) {
                            throw java.io.IOException("shared file exceeds size limit")
                        }
                        output.write(buffer, 0, read)
                    }
                }
            }
        } catch (_: Throwable) {
            target.delete()
            return null
        }
        nativePushFile(target.absolutePath, mimeType ?: "application/octet-stream")
        return copied
    }

    private fun displayName(activity: Activity, uri: Uri): String? =
        activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }

    private external fun nativePushText(text: String)
    private external fun nativePushFile(path: String, mimeType: String)
}
