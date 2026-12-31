package ui.ame

import android.app.Activity
import android.content.Intent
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

    fun handle(activity: Activity) {
        val intent = activity.intent ?: return
        when (intent.action) {
            Intent.ACTION_SEND -> handleSingle(activity, intent)
            Intent.ACTION_SEND_MULTIPLE -> {
                val uris = intent.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM) ?: emptyList()
                for (uri in uris) copyAndPush(activity, uri, intent.type)
            }
        }
    }

    private fun handleSingle(activity: Activity, intent: Intent) {
        intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString()?.takeIf { it.isNotBlank() }?.let {
            nativePushText(it)
        }
        @Suppress("DEPRECATION")
        val uri = intent.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)
        if (uri != null) copyAndPush(activity, uri, intent.type)
    }

    private fun copyAndPush(activity: Activity, uri: Uri, mimeType: String?) {
        val dir = File(activity.filesDir, "shared").apply { mkdirs() }
        val target = File(dir, UUID.randomUUID().toString())
        var copied = 0L
        activity.contentResolver.openInputStream(uri)?.use { input ->
            target.outputStream().use { output ->
                val buffer = ByteArray(64 * 1024)
                while (true) {
                    val read = input.read(buffer)
                    if (read < 0) break
                    copied += read
                    if (copied > MAX_SHARED_FILE_BYTES) {
                        target.delete()
                        return
                    }
                    output.write(buffer, 0, read)
                }
            }
        }
        nativePushFile(target.absolutePath, mimeType ?: "application/octet-stream")
    }

    private fun displayName(activity: Activity, uri: Uri): String? =
        activity.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { cursor -> if (cursor.moveToFirst()) cursor.getString(0) else null }

    private external fun nativePushText(text: String)
    private external fun nativePushFile(path: String, mimeType: String)
}
