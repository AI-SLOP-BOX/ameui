// Android SensorManager reference adapter for `DeviceSensorBackend` (#2599).
//
// Mirrors `src/platform/device_sensors.rs`. Register this adapter with
// `set_device_sensor_host_backend` from the host activity. Uses
// `android.hardware.SensorManager` (`activity.getSystemService("sensor")`),
// maps `SensorKind` to `TYPE_ACCELEROMETER` / `TYPE_GYROSCOPE` /
// `TYPE_MAGNETIC_FIELD` / `TYPE_LIGHT`, and unregisters listeners on pause to
// avoid battery drain. `getDefaultSensor` returning null maps to `Unsupported`.

package ui.ame.mobile

import android.app.Activity
import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import java.util.concurrent.ConcurrentHashMap

enum class AmeSensorKind(val id: String) {
    ACCELEROMETER("accelerometer"),
    GYROSCOPE("gyroscope"),
    MAGNETOMETER("magnetometer"),
    AMBIENT_LIGHT("ambient_light")
}

sealed class AmeSensorReading {
    data class Vec3(val x: Float, val y: Float, val z: Float) : AmeSensorReading() {
        val isFinite: Boolean get() = x.isFinite() && y.isFinite() && z.isFinite()
    }
    data class Lux(val lux: Float) : AmeSensorReading() {
        val isFinite: Boolean get() = lux.isFinite()
    }
}

class AmeDeviceSensors(activity: Activity) : SensorEventListener {
    private val sensorManager =
        activity.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
    private val listeners = ConcurrentHashMap<AmeSensorKind, Sensor>()
    private val samplingPeriods = ConcurrentHashMap<AmeSensorKind, Int>()
    private val paused = ConcurrentHashMap.newKeySet<AmeSensorKind>()
    private val latest = ConcurrentHashMap<AmeSensorKind, AmeSensorReading>()

    private fun androidType(kind: AmeSensorKind): Int = when (kind) {
        AmeSensorKind.ACCELEROMETER -> Sensor.TYPE_ACCELEROMETER
        AmeSensorKind.GYROSCOPE -> Sensor.TYPE_GYROSCOPE
        AmeSensorKind.MAGNETOMETER -> Sensor.TYPE_MAGNETIC_FIELD
        AmeSensorKind.AMBIENT_LIGHT -> Sensor.TYPE_LIGHT
    }

    /** Returns true when the device exposes the sensor. */
    fun isSupported(kind: AmeSensorKind): Boolean =
        sensorManager?.getDefaultSensor(androidType(kind)) != null

    /** Returns null when `getDefaultSensor(type)` is null (maps to `Unsupported`). */
    fun subscribe(kind: AmeSensorKind, samplingPeriodUs: Int = SensorManager.SENSOR_DELAY_UI): Boolean {
        if (listeners.containsKey(kind)) return true
        val manager = sensorManager ?: return false
        val sensor = manager.getDefaultSensor(androidType(kind)) ?: return false
        val registered = manager.registerListener(this, sensor, samplingPeriodUs)
        if (registered) {
            listeners[kind] = sensor
            samplingPeriods[kind] = samplingPeriodUs
            paused.remove(kind)
        }
        return registered
    }

    fun pause(kind: AmeSensorKind) {
        val sensor = listeners[kind] ?: return
        if (paused.add(kind)) sensorManager?.unregisterListener(this, sensor)
    }

    fun resume(kind: AmeSensorKind) {
        val sensor = listeners[kind] ?: return
        if (paused.contains(kind)) {
            val period = samplingPeriods[kind] ?: SensorManager.SENSOR_DELAY_UI
            if (sensorManager?.registerListener(this, sensor, period) == true) {
                paused.remove(kind)
            }
        }
    }

    fun unsubscribe(kind: AmeSensorKind) {
        listeners.remove(kind)?.let { sensorManager?.unregisterListener(this, it) }
        samplingPeriods.remove(kind)
        paused.remove(kind)
        latest.remove(kind)
    }

    fun pauseAll() = listeners.keys.forEach(::pause)
    fun resumeAll() = listeners.keys.forEach(::resume)
    fun unsubscribeAll() = listeners.keys.toList().forEach(::unsubscribe)

    fun latest(kind: AmeSensorKind): AmeSensorReading? =
        latest[kind]?.takeIf {
            when (it) {
                is AmeSensorReading.Vec3 -> it.isFinite
                is AmeSensorReading.Lux -> it.isFinite
            }
        }

    override fun onSensorChanged(event: SensorEvent) {
        val kind = listeners.entries.firstOrNull { it.value.type == event.sensor.type }?.key ?: return
        val reading = if (kind == AmeSensorKind.AMBIENT_LIGHT) {
            val lux = event.values.firstOrNull() ?: return
            AmeSensorReading.Lux(lux)
        } else {
            if (event.values.size < 3) return
            AmeSensorReading.Vec3(event.values[0], event.values[1], event.values[2])
        }
        val finite = when (reading) {
            is AmeSensorReading.Vec3 -> reading.isFinite
            is AmeSensorReading.Lux -> reading.isFinite
        }
        if (finite) latest[kind] = reading
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
}
