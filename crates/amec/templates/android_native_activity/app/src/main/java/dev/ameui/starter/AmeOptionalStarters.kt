package dev.ameui.starter

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.ParcelUuid
import java.util.UUID
import java.util.concurrent.Executor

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
    var onScanResult: ((android.bluetooth.le.ScanResult) -> Unit)? = null

    private var scanCallback: android.bluetooth.le.ScanCallback? = null

    @Synchronized
    fun startScan(serviceUuids: Array<UUID> = emptyArray()): Boolean {
        if (Build.VERSION.SDK_INT >= 31 &&
            (context.checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) !=
                PackageManager.PERMISSION_GRANTED ||
                context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) !=
                PackageManager.PERMISSION_GRANTED)
        ) {
            return false
        }
        if (scanCallback != null) return true
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE)
            as? android.bluetooth.BluetoothManager ?: return false
        val adapter = manager.adapter ?: return false
        if (!adapter.isEnabled) return false
        val scanner = adapter.bluetoothLeScanner ?: return false
        val filters = serviceUuids.map { uuid ->
            android.bluetooth.le.ScanFilter.Builder()
                .setServiceUuid(ParcelUuid(uuid))
                .build()
        }
        val callback = object : android.bluetooth.le.ScanCallback() {
            override fun onScanResult(callbackType: Int, result: android.bluetooth.le.ScanResult) {
                onScanResult?.invoke(result)
            }
        }
        scanCallback = callback
        scanner.startScan(
            filters,
            android.bluetooth.le.ScanSettings.Builder().build(),
            callback,
        )
        return true
    }

    @Synchronized
    fun stopScan() {
        val callback = scanCallback ?: return
        scanCallback = null
        val manager = context.getSystemService(Context.BLUETOOTH_SERVICE)
            as? android.bluetooth.BluetoothManager ?: return
        manager.adapter?.bluetoothLeScanner?.stopScan(callback)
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
        val provider = when {
            manager.isProviderEnabled(LocationManager.NETWORK_PROVIDER) ->
                LocationManager.NETWORK_PROVIDER
            manager.isProviderEnabled(LocationManager.GPS_PROVIDER) ->
                LocationManager.GPS_PROVIDER
            else -> {
                onLocation?.invoke(null)
                return false
            }
        }
        manager.getLastKnownLocation(provider)?.let { onLocation?.invoke(it) }
        if (Build.VERSION.SDK_INT >= 30) {
            val mainHandler = Handler(Looper.getMainLooper())
            val executor = Executor { command -> mainHandler.post(command) }
            manager.getCurrentLocation(provider, null, executor) { location ->
                onLocation?.invoke(location)
            }
        } else {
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
            requestSingleUpdateLegacy(manager, provider, listener)
        }
        return true
    }

    @Suppress("DEPRECATION")
    private fun requestSingleUpdateLegacy(
        manager: LocationManager,
        provider: String,
        listener: LocationListener,
    ) {
        manager.requestSingleUpdate(provider, listener, Looper.getMainLooper())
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
