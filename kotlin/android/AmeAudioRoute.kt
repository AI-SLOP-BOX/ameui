package ui.ame

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Build

/**
 * Reference Android audio output route adapter for AmeUI (#2611).
 *
 * Rust (`src/platform/audio_route.rs`) queries `AudioManager.getDevices` via
 * JNI; this helper shows the optional `ACTION_AUDIO_BECOMING_NOISY`
 * BroadcastReceiver so players can auto-pause on headphone disconnect.
 * Route codes: 0 = speaker, 1 = wired, 2 = bluetooth, 3 = external.
 */
class AmeAudioRouteReceiver(private val onRouteChanged: (Int) -> Unit) : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
            onRouteChanged(0)
        }
    }

    fun register(context: Context) {
        val filter = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            context.registerReceiver(this, filter, Context.RECEIVER_NOT_EXPORTED)
        } else {
            context.registerReceiver(this, filter)
        }
    }
}

object AmeAudioRoute {
    /** Maps an `AudioDeviceInfo.TYPE_*` constant into AmeUI's route code. */
    @JvmStatic
    fun routeForDeviceType(type: Int): Int = when (type) {
        AudioDeviceInfo.TYPE_WIRED_HEADSET,
        AudioDeviceInfo.TYPE_WIRED_HEADPHONES,
        AudioDeviceInfo.TYPE_USB_DEVICE,
        AudioDeviceInfo.TYPE_USB_HEADSET -> 1
        AudioDeviceInfo.TYPE_BLUETOOTH_SCO,
        AudioDeviceInfo.TYPE_BLUETOOTH_A2DP,
        AudioDeviceInfo.TYPE_BLE_HEADSET,
        AudioDeviceInfo.TYPE_BLE_SPEAKER -> 2
        AudioDeviceInfo.TYPE_HDMI,
        AudioDeviceInfo.TYPE_HDMI_ARC,
        AudioDeviceInfo.TYPE_AUX_LINE -> 3
        else -> 0
    }

    @JvmStatic
    fun currentRouteCode(context: Context): Int {
        val manager = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return 0
        val outputs = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
        for (device in outputs) {
            val route = routeForDeviceType(device.type)
            if (route != 0) return route
        }
        return 0
    }
}
