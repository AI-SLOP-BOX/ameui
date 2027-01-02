package dev.ameui.starter

import android.app.NativeActivity
import android.os.Bundle
import android.widget.FrameLayout

/**
 * NativeActivity entry point for the Ame UI starter.
 *
 * Adds the transparent [AmeImeOverlay] on top of the native surface so soft
 * keyboards (including CJK IMEs) can compose text into Ame text fields, and
 * forwards runtime-permission results to [AmeHostBridge].
 */
class MainActivity : NativeActivity() {
    private var overlay: AmeImeOverlay? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val view = AmeImeOverlay(this)
        addContentView(view, FrameLayout.LayoutParams(1, 1))
        overlay = view
        AmeImeBridge.attach(view)
    }

    override fun onDestroy() {
        overlay?.let { view ->
            AmeImeBridge.detach(view)
            view.releaseIme()
        }
        overlay = null
        super.onDestroy()
    }

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        AmeHostBridge.onRequestPermissionsResult(this, requestCode, permissions, grantResults)
    }
}
