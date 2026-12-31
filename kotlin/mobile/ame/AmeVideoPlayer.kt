// Android Media3 ExoPlayer reference adapter for `VideoPlayerBackend` (#2604).
//
// Mirrors the expanded media_kit-style contract in
// `src/platform/video_player.rs`: playback state (including buffering/error),
// transport, volume/mute/rate/looping, audio/subtitle tracks, and a rendering
// surface handle (`SurfaceView` / `TextureView` / overlay rect). Supports
// HLS/DASH/MP4 through Media3.
//
//   implementation("androidx.media3:media3-exoplayer:1.4.1")
//   implementation("androidx.media3:media3-exoplayer-hls:1.4.1")
//   implementation("androidx.media3:media3-exoplayer-dash:1.4.1")
//   implementation("androidx.media3:media3-ui:1.4.1")

package ui.ame.mobile

import android.content.Context
import android.view.SurfaceView
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackGroup
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.exoplayer.ExoPlayer

sealed class AmePlaybackState {
    object Idle : AmePlaybackState()
    object Buffering : AmePlaybackState()
    object Playing : AmePlaybackState()
    object Paused : AmePlaybackState()
    object Ended : AmePlaybackState()
    data class Error(val message: String) : AmePlaybackState()
}

data class AmeMediaTrack(
    val id: String,
    val label: String,
    val language: String?,
    val selected: Boolean
)

sealed class AmeVideoSurfaceHandle {
    data class Texture(val id: Int, val width: Int, val height: Int) : AmeVideoSurfaceHandle()
    data class NativeView(val id: Long) : AmeVideoSurfaceHandle()
    data class OverlayRect(
        val x: Float,
        val y: Float,
        val width: Float,
        val height: Float
    ) : AmeVideoSurfaceHandle() {
        val isValid: Boolean
            get() = x.isFinite() && y.isFinite() && width.isFinite() && height.isFinite() &&
                width > 0f && height > 0f
    }
}

class AmeVideoPlayer(context: Context) {
    private var state: AmePlaybackState = AmePlaybackState.Idle
    private var surface: AmeVideoSurfaceHandle? = null
    private var audioTracks: List<AmeMediaTrack> = emptyList()
    private var subtitleTracks: List<AmeMediaTrack> = emptyList()
    private var audioOverrides: Map<String, Pair<TrackGroup, Int>> = emptyMap()
    private var subtitleOverrides: Map<String, Pair<TrackGroup, Int>> = emptyMap()
    private var volume: Float = 1f
    private var muted: Boolean = false

    val player: ExoPlayer = ExoPlayer.Builder(context).build().also { exo ->
        exo.addListener(object : Player.Listener {
            override fun onPlaybackStateChanged(playbackState: Int) {
                state = when (playbackState) {
                    Player.STATE_IDLE -> AmePlaybackState.Idle
                    Player.STATE_BUFFERING -> AmePlaybackState.Buffering
                    Player.STATE_READY -> if (exo.playWhenReady) AmePlaybackState.Playing else AmePlaybackState.Paused
                    Player.STATE_ENDED -> AmePlaybackState.Ended
                    else -> state
                }
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                if (state !is AmePlaybackState.Error) {
                    state = if (isPlaying) AmePlaybackState.Playing else AmePlaybackState.Paused
                }
            }

            override fun onPlayerError(error: PlaybackException) {
                state = AmePlaybackState.Error(error.localizedMessage ?: "decode failed")
            }

            override fun onTracksChanged(tracks: Tracks) {
                refreshTracks(tracks)
            }
        })
    }

    fun load(uri: String): AmePlaybackState {
        if (uri.isBlank()) return AmePlaybackState.Error("invalid source")
        state = AmePlaybackState.Buffering
        player.setMediaItem(MediaItem.fromUri(uri))
        player.prepare()
        return state
    }

    fun setPlaying(playing: Boolean): AmePlaybackState {
        player.playWhenReady = playing
        if (!playing) player.pause()
        return state
    }

    fun seekMs(positionMs: Long): Long {
        player.seekTo(positionMs)
        return positionMs
    }

    fun playbackState(): AmePlaybackState = state
    fun positionMs(): Long = player.currentPosition.coerceAtLeast(0)
    fun durationMs(): Long = player.duration.takeIf { it != C.TIME_UNSET && it > 0 } ?: 0

    fun setVolume(value: Float): Boolean {
        if (!value.isFinite() || value !in 0f..1f) return false
        volume = value
        player.volume = if (muted) 0f else volume
        return true
    }

    fun setMuted(value: Boolean) {
        muted = value
        player.volume = if (muted) 0f else volume
    }

    fun setPlaybackRate(rate: Float): Boolean {
        if (!rate.isFinite() || rate <= 0f) return false
        player.setPlaybackSpeed(rate)
        return true
    }

    fun setLooping(looping: Boolean) {
        player.repeatMode = if (looping) Player.REPEAT_MODE_ALL else Player.REPEAT_MODE_OFF
    }

    fun audioTracks(): List<AmeMediaTrack> = audioTracks
    fun subtitleTracks(): List<AmeMediaTrack> = subtitleTracks

    fun selectAudioTrack(id: String): Boolean {
        val (group, index) = audioOverrides[id] ?: return false
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
            .setOverrideForType(TrackSelectionOverride(group, index))
            .build()
        return true
    }

    fun selectSubtitleTrack(id: String?): Boolean {
        if (id == null) {
            player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
                .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, true)
                .build()
            return true
        }
        val (group, index) = subtitleOverrides[id] ?: return false
        player.trackSelectionParameters = player.trackSelectionParameters.buildUpon()
            .setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
            .setOverrideForType(TrackSelectionOverride(group, index))
            .build()
        return true
    }

    fun surface(): AmeVideoSurfaceHandle? = surface

    fun attachSurface(handle: AmeVideoSurfaceHandle): Boolean {
        when (handle) {
            is AmeVideoSurfaceHandle.OverlayRect -> if (!handle.isValid) return false
            is AmeVideoSurfaceHandle.Texture -> if (handle.width <= 0 || handle.height <= 0) return false
            is AmeVideoSurfaceHandle.NativeView -> if (handle.id == 0L) return false
        }
        surface = handle
        return true
    }

    fun detachSurface() {
        surface = null
        player.clearVideoSurface()
    }

    private fun refreshTracks(tracks: Tracks) {
        val audio = mutableListOf<AmeMediaTrack>()
        val subtitle = mutableListOf<AmeMediaTrack>()
        val nextAudio = mutableMapOf<String, Pair<TrackGroup, Int>>()
        val nextSubtitle = mutableMapOf<String, Pair<TrackGroup, Int>>()
        for (group in tracks.groups) {
            for (i in 0 until group.mediaTrackGroup.length) {
                val format = group.mediaTrackGroup.getFormat(i)
                when (group.type) {
                    C.TRACK_TYPE_AUDIO -> {
                        val id = "audio-${audio.size}"
                        nextAudio[id] = group.mediaTrackGroup to i
                        audio += AmeMediaTrack(
                            id = id,
                            label = format.label ?: format.language ?: "Track $i",
                            language = format.language,
                            selected = group.isTrackSelected(i)
                        )
                    }
                    C.TRACK_TYPE_TEXT -> {
                        val id = "subtitle-${subtitle.size}"
                        nextSubtitle[id] = group.mediaTrackGroup to i
                        subtitle += AmeMediaTrack(
                            id = id,
                            label = format.label ?: format.language ?: "Track $i",
                            language = format.language,
                            selected = group.isTrackSelected(i)
                        )
                    }
                }
            }
        }
        audioTracks = audio
        subtitleTracks = subtitle
        audioOverrides = nextAudio
        subtitleOverrides = nextSubtitle
    }
}
