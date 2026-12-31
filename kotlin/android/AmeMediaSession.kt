package ui.ame

import android.app.Activity
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState

/**
 * Reference Android MediaSession / Now Playing adapter for AmeUI (#2606).
 *
 * Rust (`src/platform/media_controls.rs`) publishes MediaMetadata and
 * PlaybackState through JNI. This helper shows the callback side: register a
 * `MediaSession.Callback` and forward transport controls to Rust through the
 * `ame_media_controls_push_command` C-ABI export (code 1=play, 2=pause,
 * 3=toggle, 4=next, 5=previous, 6=seek).
 */
class AmeMediaSession(activity: Activity) {
    private val session = MediaSession(activity, "ame-ui").apply {
        setCallback(object : MediaSession.Callback() {
            override fun onPlay() = push(1, -1)
            override fun onPause() = push(2, -1)
            override fun onSkipToNext() = push(4, -1)
            override fun onSkipToPrevious() = push(5, -1)
            override fun onSeekTo(pos: Long) = push(6, pos)
            override fun onStop() = push(2, -1)
        })
        isActive = true
    }

    fun publishMetadata(title: String, artist: String?, album: String?, durationMs: Long?) {
        val builder = MediaMetadata.Builder().putString(MediaMetadata.METADATA_KEY_TITLE, title)
        artist?.let { builder.putString(MediaMetadata.METADATA_KEY_ARTIST, it) }
        album?.let { builder.putString(MediaMetadata.METADATA_KEY_ALBUM, it) }
        durationMs?.let { builder.putLong(MediaMetadata.METADATA_KEY_DURATION, it) }
        session.setMetadata(builder.build())
    }

    fun publishState(state: Int, positionMs: Long) {
        val playback = PlaybackState.Builder()
            .setState(state, positionMs.coerceAtLeast(0), if (state == PlaybackState.STATE_PLAYING) 1f else 0f)
            .setActions(
                PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                    PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                    PlaybackState.ACTION_SEEK_TO
            )
            .build()
        session.setPlaybackState(playback)
    }

    fun release() {
        session.isActive = false
        session.release()
    }

    private fun push(code: Int, seekMs: Long) {
        nativePushCommand(code, seekMs)
    }

    private external fun nativePushCommand(code: Int, seekMs: Long)
}
