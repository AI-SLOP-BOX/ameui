/*
 * Reference Android CameraX adapter for the AmeUI camera contract.
 *
 * Hosts register this adapter with the Rust CameraBackend hook
 * (`register_host_camera_backend`) and forward its results over JNI. The
 * implementation intentionally keeps CameraX types out of the shared Kotlin
 * AmeHost client (which has no dependencies) so apps can opt in to CameraX.
 */
package ui.ame

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.util.Base64
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageCapture
import androidx.camera.core.ImageCaptureException
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.lifecycle.LifecycleOwner
import java.io.ByteArrayOutputStream

/** Result of a camera operation, safe to pass across the JNI boundary. */
sealed class AmeCameraResult {
    data class PreviewReady(val state: String) : AmeCameraResult()
    data class Captured(val jpegBase64: String) : AmeCameraResult()
    data class Error(val kind: String, val message: String) : AmeCameraResult()
}

/**
 * Minimal CameraX bridge implementing preview + single JPEG capture.
 *
 * `kind` values match the Rust `CameraError` variants: `PermissionDenied`,
 * `DeviceUnavailable`, and `Unsupported`.
 */
class AmeCameraBridge(
    private val context: Context,
    private val lifecycleOwner: LifecycleOwner,
    private val previewView: PreviewView,
) {
    private var provider: ProcessCameraProvider? = null
    private var imageCapture: ImageCapture? = null

    private fun hasCameraPermission(): Boolean =
        ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
            PackageManager.PERMISSION_GRANTED

    fun startPreview(front: Boolean, onResult: (AmeCameraResult) -> Unit) {
        if (!hasCameraPermission()) {
            onResult(AmeCameraResult.Error("PermissionDenied", "CAMERA permission is not granted"))
            return
        }
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({
            try {
                val cameraProvider = future.get()
                provider = cameraProvider
                val selector = if (front) {
                    CameraSelector.DEFAULT_FRONT_CAMERA
                } else {
                    CameraSelector.DEFAULT_BACK_CAMERA
                }
                if (!cameraProvider.hasCamera(selector)) {
                    onResult(AmeCameraResult.Error("DeviceUnavailable", "no matching camera lens"))
                    return@addListener
                }
                val preview = Preview.Builder().build().also {
                    it.setSurfaceProvider(previewView.surfaceProvider)
                }
                val capture = ImageCapture.Builder()
                    .setCaptureMode(ImageCapture.CAPTURE_MODE_MINIMIZE_LATENCY)
                    .build()
                cameraProvider.unbindAll()
                cameraProvider.bindToLifecycle(lifecycleOwner, selector, preview, capture)
                imageCapture = capture
                onResult(AmeCameraResult.PreviewReady("Previewing"))
            } catch (error: Exception) {
                onResult(AmeCameraResult.Error("DeviceUnavailable", error.message ?: "camera bind failed"))
            }
        }, ContextCompat.getMainExecutor(context))
    }

    fun capturePhoto(onResult: (AmeCameraResult) -> Unit) {
        val capture = imageCapture
        if (capture == null) {
            onResult(AmeCameraResult.Error("DeviceUnavailable", "camera preview is not running"))
            return
        }
        capture.takePicture(
            ContextCompat.getMainExecutor(context),
            object : ImageCapture.OnImageCapturedCallback() {
                override fun onCaptureSuccess(image: androidx.camera.core.ImageProxy) {
                    try {
                        val bitmap = image.toBitmap()
                        val out = ByteArrayOutputStream()
                        bitmap.compress(Bitmap.CompressFormat.JPEG, 92, out)
                        val encoded = Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)
                        onResult(AmeCameraResult.Captured(encoded))
                    } catch (error: Exception) {
                        onResult(AmeCameraResult.Error("DeviceUnavailable", error.message ?: "encode failed"))
                    } finally {
                        image.close()
                    }
                }

                override fun onError(exception: ImageCaptureException) {
                    onResult(AmeCameraResult.Error("DeviceUnavailable", exception.message ?: "capture failed"))
                }
            },
        )
    }

    fun stop() {
        provider?.unbindAll()
        provider = null
        imageCapture = null
    }

    companion object {
        /** Decodes the base64 payload returned by [AmeCameraResult.Captured]. */
        @JvmStatic
        fun decodeJpeg(base64: String): ByteArray = Base64.decode(base64, Base64.NO_WRAP)
    }
}
