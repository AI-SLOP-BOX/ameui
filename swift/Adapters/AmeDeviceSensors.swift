// CoreMotion reference adapter for `DeviceSensorBackend` (#2599).
//
// Mirrors `src/platform/device_sensors.rs`. The Rust side already implements
// `CMMotionManager` natively on iOS; this file documents the same contract for
// Swift hosts that prefer to own the sensor queue themselves and register a
// host bridge via `set_device_sensor_host_backend`.
//
// Ambient light has no public iOS lux API, so it reports `.unsupported`.
// Call `pause()` from `scenePhase == .background` / `applicationDidEnterBackground`
// and `resume()` when foregrounded to stop battery-draining updates.

import CoreMotion
import Foundation

public enum AmeSensorKind: String, CaseIterable {
    case accelerometer
    case gyroscope
    case magnetometer
    case ambientLight = "ambient_light"
}

public enum AmeSensorReading {
    case vec3(x: Float, y: Float, z: Float)
    case lux(Float)

    var isFinite: Bool {
        switch self {
        case .vec3(let x, let y, let z): return x.isFinite && y.isFinite && z.isFinite
        case .lux(let lux): return lux.isFinite
        }
    }
}

public final class AmeDeviceSensors {
    public enum SensorError: Error { case unsupported, permissionDenied, backend(String) }

    private let manager = CMMotionManager()
    private let updateInterval: TimeInterval
    private var subscriptions = Set<AmeSensorKind>()
    private var paused = Set<AmeSensorKind>()
    private var latest: [AmeSensorKind: AmeSensorReading] = [:]
    private let lock = NSLock()

    public init(updateInterval: TimeInterval = 1.0 / 60.0) {
        self.updateInterval = updateInterval
    }

    public func canHandle(_ kind: AmeSensorKind) -> Bool {
        switch kind {
        case .ambientLight:
            return false
        case .accelerometer:
            return manager.isAccelerometerAvailable
        case .gyroscope:
            return manager.isGyroAvailable
        case .magnetometer:
            return manager.isMagnetometerAvailable
        }
    }

    public func subscribe(_ kind: AmeSensorKind) throws {
        guard kind != .ambientLight else { throw SensorError.unsupported }
        guard canHandle(kind) else { throw SensorError.unsupported }
        lock.lock()
        defer { lock.unlock() }
        guard !subscriptions.contains(kind) else { return }
        subscriptions.insert(kind)
        startUpdates(kind)
    }

    public func pause(_ kind: AmeSensorKind) throws {
        lock.lock()
        defer { lock.unlock() }
        guard subscriptions.contains(kind), !paused.contains(kind) else { return }
        paused.insert(kind)
        stopUpdates(kind)
    }

    public func resume(_ kind: AmeSensorKind) throws {
        lock.lock()
        defer { lock.unlock() }
        guard subscriptions.contains(kind), paused.contains(kind) else { return }
        paused.remove(kind)
        startUpdates(kind)
    }

    public func unsubscribe(_ kind: AmeSensorKind) throws {
        lock.lock()
        defer { lock.unlock() }
        stopUpdates(kind)
        subscriptions.remove(kind)
        paused.remove(kind)
        latest.removeValue(forKey: kind)
        if kind == .ambientLight {
            throw SensorError.unsupported
        }
    }

    public func latestReading(_ kind: AmeSensorKind) -> AmeSensorReading? {
        lock.lock()
        defer { lock.unlock() }
        guard let reading = latest[kind], reading.isFinite else { return nil }
        return reading
    }

    private func store(_ kind: AmeSensorKind, _ reading: AmeSensorReading) {
        guard reading.isFinite else { return }
        lock.lock()
        latest[kind] = reading
        lock.unlock()
    }

    private func startUpdates(_ kind: AmeSensorKind) {
        switch kind {
        case .accelerometer:
            manager.accelerometerUpdateInterval = updateInterval
            manager.startAccelerometerUpdates(to: .main) { [weak self] data, _ in
                guard let a = data?.acceleration else { return }
                self?.store(.accelerometer, .vec3(x: Float(a.x), y: Float(a.y), z: Float(a.z)))
            }
        case .gyroscope:
            manager.gyroUpdateInterval = updateInterval
            manager.startGyroUpdates(to: .main) { [weak self] data, _ in
                guard let r = data?.rotationRate else { return }
                self?.store(.gyroscope, .vec3(x: Float(r.x), y: Float(r.y), z: Float(r.z)))
            }
        case .magnetometer:
            manager.magnetometerUpdateInterval = updateInterval
            manager.startMagnetometerUpdates(to: .main) { [weak self] data, _ in
                guard let m = data?.magneticField else { return }
                self?.store(.magnetometer, .vec3(x: Float(m.x), y: Float(m.y), z: Float(m.z)))
            }
        case .ambientLight:
            break
        }
    }

    private func stopUpdates(_ kind: AmeSensorKind) {
        switch kind {
        case .accelerometer: manager.stopAccelerometerUpdates()
        case .gyroscope: manager.stopGyroUpdates()
        case .magnetometer: manager.stopMagnetometerUpdates()
        case .ambientLight: break
        }
    }
}
