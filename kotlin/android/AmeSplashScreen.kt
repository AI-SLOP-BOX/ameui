package ui.ame

import android.app.Activity
import android.os.Bundle
import androidx.core.splashscreen.SplashScreen
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen

/**
 * Reference Android SplashScreen (API 31+ / androidx.core:core-splashscreen)
 * adapter for AmeUI (#2615).
 *
 * Install the splash screen before `super.onCreate()` using the default
 * activity's `installSplashScreen()`, then hold it with
 * `setKeepOnScreenCondition { isHeld }` until the first AmeUI frame is ready.
 * `hide()` is idempotent and main-thread safe.
 */
class AmeSplashActivity : Activity() {
    @Volatile
    private var held = true

    private lateinit var splash: SplashScreen

    override fun onCreate(savedInstanceState: Bundle?) {
        splash = installSplashScreen()
        super.onCreate(savedInstanceState)
        splash.setKeepOnScreenCondition { held }
    }

    fun hold() {
        held = true
    }

    fun hide() {
        if (held) {
            held = false
            runOnUiThread { splash.setKeepOnScreenCondition { false } }
        }
    }
}
