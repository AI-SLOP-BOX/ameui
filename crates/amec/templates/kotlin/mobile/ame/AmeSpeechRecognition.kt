// Android SpeechRecognizer reference adapter for `SpeechRecognitionBackend` (#2600).
//
// Mirrors `src/platform/speech_recognition.rs`. Register this adapter with
// `set_speech_recognition_host_backend` from the host activity.
//
// Requirements:
// - `<uses-permission android:name="android.permission.RECORD_AUDIO" />`
// - `createSpeechRecognizer` / `startListening` MUST run on the UI thread.
// - Missing RECORD_AUDIO maps to `SpeechError.PermissionDenied`.

package ui.ame.mobile

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.content.Intent
import java.util.ArrayDeque

sealed class AmeSpeechEvent {
    data class PartialTranscript(val text: String) : AmeSpeechEvent()
    data class FinalTranscript(val text: String) : AmeSpeechEvent()
    data class Error(val message: String) : AmeSpeechEvent()
}

enum class AmePermissionStatus { GRANTED, DENIED, PERMANENTLY_DENIED, NOT_DETERMINED }

class AmeSpeechRecognition(private val activity: Activity) {
    private val mainHandler = Handler(Looper.getMainLooper())
    private val events = ArrayDeque<AmeSpeechEvent>()
    private var recognizer: SpeechRecognizer? = null
    private var active = false

    private fun hasRecordAudioPermission(): Boolean =
        activity.checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED

    fun permissionStatus(): AmePermissionStatus =
        if (hasRecordAudioPermission()) AmePermissionStatus.GRANTED
        else AmePermissionStatus.NOT_DETERMINED

    fun start(locale: String? = null): Boolean {
        if (!hasRecordAudioPermission()) return false
        mainHandler.post {
            if (recognizer == null) {
                recognizer = SpeechRecognizer.createSpeechRecognizer(activity).also {
                    it.setRecognitionListener(listener)
                }
            }
            val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
                putExtra(
                    RecognizerIntent.EXTRA_LANGUAGE_MODEL,
                    RecognizerIntent.LANGUAGE_MODEL_FREE_FORM
                )
                putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
                if (!locale.isNullOrBlank()) putExtra(RecognizerIntent.EXTRA_LANGUAGE, locale)
            }
            recognizer?.startListening(intent)
            active = true
        }
        return true
    }

    fun stop() {
        if (!active) return
        mainHandler.post {
            recognizer?.stopListening()
            active = false
        }
    }

    fun destroy() {
        mainHandler.post {
            recognizer?.destroy()
            recognizer = null
            active = false
        }
    }

    fun pollEvent(): AmeSpeechEvent? = synchronized(events) {
        if (events.isEmpty()) null else events.removeFirst()
    }

    private fun push(event: AmeSpeechEvent) = synchronized(events) { events.addLast(event) }

    private val listener = object : RecognitionListener {
        override fun onReadyForSpeech(params: Bundle?) {}
        override fun onBeginningOfSpeech() {}
        override fun onRmsChanged(rmsdB: Float) {}
        override fun onBufferReceived(buffer: ByteArray?) {}
        override fun onEndOfSpeech() {}

        override fun onError(error: Int) {
            active = false
            push(AmeSpeechEvent.Error("SpeechRecognizer error $error"))
        }

        override fun onResults(results: Bundle?) {
            active = false
            val text = results
                ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                ?.firstOrNull()
                .orEmpty()
            push(AmeSpeechEvent.FinalTranscript(text))
        }

        override fun onPartialResults(partialResults: Bundle?) {
            val text = partialResults
                ?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                ?.firstOrNull()
                .orEmpty()
            if (text.isNotEmpty()) push(AmeSpeechEvent.PartialTranscript(text))
        }

        override fun onEvent(eventType: Int, params: Bundle?) {}
    }
}
