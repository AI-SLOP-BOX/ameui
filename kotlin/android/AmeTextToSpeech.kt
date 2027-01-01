package ui.ame

import android.content.Context
import android.os.Bundle
import android.speech.tts.TextToSpeech
import java.util.ArrayDeque
import java.util.Locale

/**
 * Android TextToSpeech adapter for AmeUI (#3055).
 *
 * `TextToSpeech` binds to its engine asynchronously. Requests made before
 * `OnInitListener.onInit(SUCCESS)` are queued and spoken once the engine is
 * ready. Output volume is passed through `TextToSpeech.Engine.KEY_PARAM_VOLUME`.
 */
class AmeTextToSpeech(context: Context) : TextToSpeech.OnInitListener {
    private data class Request(
        val text: String,
        val language: String?,
        val rate: Float,
        val pitch: Float,
        val volume: Float,
    )

    private val tts = TextToSpeech(context.applicationContext, this)
    private val pending = ArrayDeque<Request>()

    @Volatile
    private var ready = false

    @Volatile
    private var failed = false

    @Volatile
    private var shutDown = false

    override fun onInit(status: Int) {
        if (shutDown) {
            synchronized(pending) { pending.clear() }
            return
        }
        if (status != TextToSpeech.SUCCESS) {
            failed = true
            synchronized(pending) { pending.clear() }
            return
        }
        synchronized(pending) {
            if (shutDown || failed) {
                pending.clear()
                return
            }
            ready = true
            while (pending.isNotEmpty()) {
                speakNow(pending.removeFirst())
            }
        }
    }

    private fun speakNow(request: Request) {
        request.language?.let { tag ->
            if (tag.isNotBlank()) {
                tts.language = Locale.forLanguageTag(tag)
            }
        }
        tts.setSpeechRate(request.rate)
        tts.setPitch(request.pitch)
        val params = Bundle().apply {
            putFloat(TextToSpeech.Engine.KEY_PARAM_VOLUME, request.volume)
        }
        tts.speak(request.text, TextToSpeech.QUEUE_FLUSH, params, "ame-ui")
    }

    /** Returns 0 (SUCCESS) when queued/spoken, -1 (ERROR) when init failed. */
    fun enqueue(
        text: String,
        language: String?,
        rate: Float,
        pitch: Float,
        volume: Float,
    ): Int {
        if (failed || shutDown) return TextToSpeech.ERROR
        val request = Request(text, language, rate, pitch, volume)
        synchronized(pending) {
            if (!ready) {
                pending.addLast(request)
                return TextToSpeech.SUCCESS
            }
            speakNow(request)
        }
        return TextToSpeech.SUCCESS
    }

    fun stop() {
        synchronized(pending) { pending.clear() }
        tts.stop()
    }

    fun shutdown() {
        shutDown = true
        ready = false
        synchronized(pending) { pending.clear() }
        tts.shutdown()
    }
}
