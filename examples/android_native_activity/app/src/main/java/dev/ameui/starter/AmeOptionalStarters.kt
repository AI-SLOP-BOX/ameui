package dev.ameui.starter

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Looper

/**
 * Optional Android starter templates for the Tier 3 mobile contracts listed
 * in #2566: in-app purchase, BLE, geolocation, and WebAuthn.
 *
 * These are minimal frameworks-only references that compile against the
 * Android SDK. Wire them into the Rust `register_host_*` adapters the same way
 * [AmeHostBridge] is wired; Play Billing and AndroidX Credential Manager need
 * their own Gradle dependencies before they can be used for real purchases or
 * passkeys.
 */
class AmeInAppPurchaseStarter {
    /**
     * Placeholder for a Play Billing `BillingClient` purchase flow. Add the
     * `com.android.billingclient:billing` dependency, connect a
     * `BillingClient`, and query `ProductDetails` for [productId] here.
     */
    @Suppress("UNUSED_PARAMETER")
    fun purchase(activity: Activity, productId: String): Boolean = false
}

/** CoreBluetooth-equivalent BLE reference using the framework Bluetooth stack. */
class AmeBleStarter(private val context: Context) {
    @Suppress("UNUSED_PARAMETER")
    fun startScan(serviceUuids: Array<java.util.UUID> = emptyArray()): Boolean {
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE)
            as? android.bluetooth.BluetoothManager ?: return false
        val adapter = manager.adapter ?: return false
        if (!adapter.isEnabled) return false
        val scanner = adapter.bluetoothLeScanner ?: return false
        scanner.startScan(null)
        return true
    }

    fun stopScan() {
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE)
            as? android.bluetooth.BluetoothManager ?: return
        manager.adapter?.bluetoothLeScanner?.stopScan(null)
    }
}

/** CoreLocation-equivalent geolocation reference using LocationManager. */
class AmeGeolocationStarter(private val context: Context) {
    var onLocation: ((Location?) -> Unit)? = null

    fun requestLocation(): Boolean {
        if (context.checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        val manager = context.getSystemService(Context.LOCATION_SERVICE) as? LocationManager
            ?: return false
        val provider = manager.getLastKnownLocation(LocationManager.NETWORK_PROVIDER)
        onLocation?.invoke(provider)
        val listener = object : LocationListener {
            override fun onLocationChanged(location: Location) {
                onLocation?.invoke(location)
            }

            @Deprecated("Deprecated in Java")
            override fun onStatusChanged(provider: String?, status: Int, extras: android.os.Bundle?) {}

            override fun onProviderEnabled(provider: String) {}

            override fun onProviderDisabled(provider: String) {
                onLocation?.invoke(null)
            }
        }
        manager.requestSingleUpdate(LocationManager.NETWORK_PROVIDER, listener, Looper.getMainLooper())
        return true
    }
}

/** AuthenticationServices-equivalent WebAuthn placeholder. */
class AmeWebAuthnStarter {
    /**
     * Placeholder for a Credential Manager `CreatePublicKeyCredentialRequest`.
     * Add `androidx.credentials:credentials` and
     * `androidx.credentials:credentials-play-services-auth` to the app module
     * before requesting platform passkeys.
     */
    @Suppress("UNUSED_PARAMETER")
    fun beginRegistration(relyingParty: String, challenge: ByteArray): Boolean = false
}
