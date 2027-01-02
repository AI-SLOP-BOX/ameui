package dev.ameui.starter

import android.content.Context
import android.os.Looper
import android.text.InputType
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager

/**
 * Lightweight soft-keyboard text-input overlay for `NativeActivity` hosts
 * (#2567).
 *
 * winit's `android-native-activity` backend shows the system keyboard, but a
 * `NativeActivity` owns no `View`, so there is no `InputConnection` and no
 * preedit/commit text ever reaches Ame's IME pipeline. This 1x1 transparent
 * view is added on top of the NativeActivity surface by [MainActivity]; when
 * a text field takes focus the Rust runtime asks [AmeImeBridge] to focus it,
 * and its [AmeInputConnection] forwards composition, commit, cancel, and
 * backspace back to Rust (`rust/src/lib.rs`), which replays them as IME
 * events. CJK keyboards (Gboard Japanese and others) compose through
 * `setComposingText` and `commitText` exactly as they do for an `EditText`.
 */
class AmeImeOverlay(context: Context) : View(context) {
    init {
        isFocusable = true
        isFocusableInTouchMode = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        alpha = 0f
    }

    override fun onCheckIsTextEditor(): Boolean = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = InputType.TYPE_CLASS_TEXT or
            InputType.TYPE_TEXT_FLAG_MULTI_LINE or
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        outAttrs.imeOptions = EditorInfo.IME_ACTION_NONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI
        return AmeInputConnection(this)
    }

    /** Focuses the overlay and raises the soft keyboard. */
    fun requestIme(cursorArea: FloatArray?) {
        if (!hasFocus()) {
            requestFocus()
        }
        if (cursorArea != null && cursorArea.size >= 4) {
            // Keep the overlay anchored at the focused field's caret so the
            // IME candidate window follows the text caret.
            translationX = cursorArea[0]
            translationY = cursorArea[1]
        }
        val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
        imm?.showSoftInput(this, InputMethodManager.SHOW_IMPLICIT)
    }

    /** Clears focus and hides the soft keyboard. */
    fun releaseIme() {
        if (hasFocus()) {
            clearFocus()
        }
        val imm = context.getSystemService(Context.INPUT_METHOD_SERVICE) as? InputMethodManager
        imm?.hideSoftInputFromWindow(windowToken, 0)
    }

    private class AmeInputConnection(
        private val owner: AmeImeOverlay,
    ) : BaseInputConnection(owner, true) {
        private var pendingPreedit: String = ""

        override fun setComposingText(text: CharSequence?, newCursorPosition: Int): Boolean {
            val value = text?.toString().orEmpty()
            pendingPreedit = value
            if (value.isEmpty()) {
                nativeCancel()
            } else {
                nativePreedit(value, 0, value.length)
            }
            return true
        }

        override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
            val value = text?.toString().orEmpty()
            pendingPreedit = ""
            if (value.isEmpty()) {
                nativeCancel()
            } else {
                nativeCommit(value)
            }
            return true
        }

        override fun finishComposingText(): Boolean {
            if (pendingPreedit.isNotEmpty()) {
                nativeCommit(pendingPreedit)
                pendingPreedit = ""
            }
            return true
        }

        override fun setComposingRegion(start: Int, end: Int): Boolean = true

        override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
            if (beforeLength > 0) {
                pendingPreedit = ""
                nativeBackspace(beforeLength)
            }
            return true
        }

        override fun sendKeyEvent(event: KeyEvent): Boolean {
            if (event.action == KeyEvent.ACTION_DOWN && event.keyCode == KeyEvent.KEYCODE_DEL) {
                pendingPreedit = ""
                nativeBackspace(1)
                return true
            }
            return super.sendKeyEvent(event)
        }
    }

    companion object {
        init {
            System.loadLibrary("ame_android_starter")
        }

        @JvmStatic
        external fun nativePreedit(text: String, cursorStart: Int, cursorEnd: Int)
        @JvmStatic
        external fun nativeCommit(text: String)
        @JvmStatic
        external fun nativeCancel()
        @JvmStatic
        external fun nativeBackspace(count: Int)
    }
}

/**
 * Runtime-to-overlay direction of the IME bridge: the Rust host adapter calls
 * [onRequestChanged] whenever the focused text field starts or stops wanting
 * input and whenever its cursor rectangle moves.
 */
object AmeImeBridge {
    @Volatile
    private var overlay: AmeImeOverlay? = null

    fun attach(view: AmeImeOverlay) {
        overlay = view
    }

    fun detach(view: AmeImeOverlay) {
        if (overlay === view) {
            overlay = null
        }
    }

    @JvmStatic
    fun onRequestChanged(
        allowed: Boolean,
        x: Float,
        y: Float,
        width: Float,
        height: Float,
        hasArea: Boolean,
    ) {
        val view = overlay ?: return
        val apply = Runnable {
            if (allowed) {
                view.requestIme(if (hasArea) floatArrayOf(x, y, width, height) else null)
            } else {
                view.releaseIme()
            }
        }
        if (Looper.myLooper() == Looper.getMainLooper()) {
            apply.run()
        } else {
            view.post(apply)
        }
    }
}
