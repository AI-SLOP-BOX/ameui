package ui.ame

import android.Manifest
import android.app.Activity
import android.content.pm.PackageManager
import android.util.Log

/**
 * Reference Android QR / barcode scanner adapter for AmeUI (#2608).
 *
 * Pairs CameraX `ImageAnalysis` with ML Kit `BarcodeScanning` (add
 * `com.google.mlkit:barcode-scanning`). Requires `CAMERA` permission in the
 * manifest. Rust calls the static `start(Activity, String[])` / `stop()`
 * methods from `src/platform/barcode_scanner.rs`.
 *
 * Formats arrive as ML Kit `FORMAT_*` names ("FORMAT_QR_CODE", ...).
 */
object AmeBarcodeScanner {
    private const val TAG = "AmeBarcodeScanner"
    private const val REQUEST_CAMERA = 0x414D

    @Volatile
    private var active = false

    @JvmStatic
    fun start(activity: Activity, formats: Array<String>): Int {
        if (activity.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            activity.requestPermissions(arrayOf(Manifest.permission.CAMERA), REQUEST_CAMERA)
            return -1
        }
        return try {
            active = true
            BarcodeBridge.start(activity, formats.toList())
            1
        } catch (error: Throwable) {
            Log.w(TAG, "barcode start failed", error)
            active = false
            0
        }
    }

    @JvmStatic
    fun stop() {
        if (!active) return
        active = false
        runCatching { BarcodeBridge.stop() }
    }

    /** Called by the decoder callback with an ML Kit format name and value. */
    @JvmStatic
    fun onBarcode(format: String, value: String) {
        if (!active) return
        nativePushResult(mapFormat(format), value)
    }

    private fun mapFormat(name: String): Int = when (name) {
        "FORMAT_QR_CODE" -> 1
        "FORMAT_EAN_13" -> 2
        "FORMAT_EAN_8" -> 3
        "FORMAT_UPC_A" -> 4
        "FORMAT_CODE_128" -> 5
        "FORMAT_DATA_MATRIX" -> 6
        "FORMAT_PDF417" -> 7
        else -> 0
    }

    private external fun nativePushResult(format: Int, value: String)
}

/**
 * Thin seam over CameraX + ML Kit. Replace the TODO bodies with your
 * `ProcessCameraProvider` / `BarcodeScannerOptions` setup; keep `stop()`
 * releasing the camera session immediately so no battery or camera lock leaks.
 */
internal object BarcodeBridge {
    fun start(activity: Activity, formats: List<String>) {
        // val options = BarcodeScannerOptions.Builder().setBarcodeFormats(...).build()
        // val scanner = BarcodeScanning.getClient(options)
        // Bind Preview + ImageAnalysis to cameraProvider and forward results to
        // AmeBarcodeScanner.onBarcode(barcode.format.name, barcode.rawValue).
        Log.d("AmeBarcodeScanner", "start with $formats")
    }

    fun stop() {
        // analysisExecutor.shutdown(); cameraProvider.unbindAll()
    }
}
