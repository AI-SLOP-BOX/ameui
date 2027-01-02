// Reference iOS host bridge for the Ame UI starter (#2566 / #2567 follow-up).
//
// The Rust starter in `../rust/src/lib.rs` exports three C entry points
// (`ame_ios_main`, `ame_ios_set_scene_phase`, `ame_ios_set_permission_status`)
// and imports four Swift-supplied ones (`ame_ios_request_permission`,
// `ame_ios_begin_background_task`, `ame_ios_end_background_task`,
// `ame_ios_accessibility_announce`). This file supplies the Swift half:
// scene lifecycle, status bar appearance, runtime permissions, background
// task leases, and VoiceOver announcements.
//
// Link it into the Xcode app target next to `libame_ios_starter.a`. The
// expected Info.plist keys (`UIViewControllerBasedStatusBarAppearance`,
// `UIApplicationSceneManifest`, usage descriptions) are listed in
// `../../docs/ios.md`.

import AVFoundation
import CoreLocation
import Photos
import UIKit
import UserNotifications

// Entry points exported by the Rust static library.

@_silgen_name("ame_ios_main")
private func ameIosMainEntry() -> Int32

@_silgen_name("ame_ios_set_scene_phase")
private func ameIosSetScenePhase(_ phase: Int32)

@_silgen_name("ame_ios_set_permission_status")
private func ameIosSetPermissionStatus(_ permission: Int32, _ status: Int32)

/// Layout must match `ScenePhase` in `src/platform/ios_scene_lifecycle.rs`.
public enum AmeScenePhase: Int32 {
    case willConnect = 0
    case didBecomeActive = 1
    case willResignActive = 2
    case didEnterBackground = 3
    case willEnterForeground = 4
    case didDisconnect = 5
}

/// Layout must match `permission_code` in the starter's `lib.rs`.
public enum AmePermission: Int32 {
    case camera = 0
    case microphone = 1
    case photos = 2
    case location = 3
    case notifications = 4
}

/// Layout must match `status_from_code` in the starter's `lib.rs`.
public enum AmePermissionStatus: Int32 {
    case granted = 0
    case denied = 1
    case permanentlyDenied = 2
    case notDetermined = 3
}

/// UIKit-side bridge shared by the app target and the C entry points below.
public final class AmeHostBridge: NSObject, CLLocationManagerDelegate {
    public static let shared = AmeHostBridge()

    private let locationManager = CLLocationManager()
    private var notificationStatus: AmePermissionStatus = .notDetermined
    private var backgroundTasks: [UInt32: UIBackgroundTaskIdentifier] = [:]
    private var nextBackgroundHandle: UInt32 = 1

    private override init() {
        super.init()
        locationManager.delegate = self
    }

    /// Runs the embedded Ame program; returns 0 on success.
    @discardableResult
    public func runStarter() -> Int32 {
        return ameIosMainEntry()
    }

    // MARK: Scene lifecycle

    /// Call from the `UISceneDelegate` transitions.
    public func reportScenePhase(_ phase: AmeScenePhase) {
        ameIosSetScenePhase(phase.rawValue)
    }

    // MARK: Permissions

    /// Reads the current authorization without prompting.
    public func permissionStatus(_ permission: AmePermission) -> AmePermissionStatus {
        switch permission {
        case .camera:
            return AmeHostBridge.mapCapture(AVCaptureDevice.authorizationStatus(for: .video))
        case .microphone:
            return AmeHostBridge.mapCapture(AVCaptureDevice.authorizationStatus(for: .audio))
        case .photos:
            return AmeHostBridge.mapPhotos(PHPhotoLibrary.authorizationStatus(for: .readWrite))
        case .location:
            return AmeHostBridge.mapLocation(locationManager.authorizationStatus)
        case .notifications:
            return notificationStatus
        }
    }

    /// Prompts for the permission when the OS still allows it. The prompt is
    /// asynchronous; completion reports back through
    /// `ame_ios_set_permission_status`.
    public func requestPermission(_ permission: AmePermission) {
        switch permission {
        case .camera:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                self?.report(permission, granted ? .granted : .denied)
            }
        case .microphone:
            AVCaptureDevice.requestAccess(for: .audio) { [weak self] granted in
                self?.report(permission, granted ? .granted : .denied)
            }
        case .photos:
            PHPhotoLibrary.requestAuthorization(for: .readWrite) { [weak self] status in
                self?.report(permission, AmeHostBridge.mapPhotos(status))
            }
        case .location:
            onMain { [weak self] in
                self?.locationManager.requestWhenInUseAuthorization()
            }
        case .notifications:
            UNUserNotificationCenter.current().requestAuthorization(
                options: [.alert, .sound, .badge]
            ) { [weak self] granted, _ in
                self?.report(permission, granted ? .granted : .denied)
            }
        }
    }

    /// Refreshes the cached notification status; call after app launch and
    /// when returning from Settings.
    public func refreshNotificationStatus() {
        UNUserNotificationCenter.current().getNotificationSettings { [weak self] settings in
            let mapped: AmePermissionStatus
            switch settings.authorizationStatus {
            case .authorized, .provisional, .ephemeral:
                mapped = .granted
            case .denied:
                mapped = .denied
            case .notDetermined:
                mapped = .notDetermined
            @unknown default:
                mapped = .notDetermined
            }
            self?.report(.notifications, mapped)
        }
    }

    private func report(_ permission: AmePermission, _ status: AmePermissionStatus) {
        if permission == .notifications {
            notificationStatus = status
        }
        ameIosSetPermissionStatus(permission.rawValue, status.rawValue)
    }

    private static func mapCapture(_ status: AVAuthorizationStatus) -> AmePermissionStatus {
        switch status {
        case .authorized:
            return .granted
        case .denied:
            return .denied
        case .restricted:
            return .permanentlyDenied
        case .notDetermined:
            return .notDetermined
        @unknown default:
            return .notDetermined
        }
    }

    private static func mapPhotos(_ status: PHAuthorizationStatus) -> AmePermissionStatus {
        switch status {
        case .authorized, .limited:
            return .granted
        case .denied:
            return .denied
        case .restricted:
            return .permanentlyDenied
        case .notDetermined:
            return .notDetermined
        @unknown default:
            return .notDetermined
        }
    }

    private static func mapLocation(_ status: CLAuthorizationStatus) -> AmePermissionStatus {
        switch status {
        case .authorizedAlways, .authorizedWhenInUse:
            return .granted
        case .denied:
            return .denied
        case .restricted:
            return .permanentlyDenied
        case .notDetermined:
            return .notDetermined
        @unknown default:
            return .notDetermined
        }
    }

    public func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        report(.location, AmeHostBridge.mapLocation(manager.authorizationStatus))
    }

    // MARK: Background tasks

    /// Wraps `UIApplication.beginBackgroundTask`; returns 0 on failure.
    public func beginBackgroundTask(named name: String) -> UInt32 {
        var handle: UInt32 = 0
        onMainSync {
            let identifier = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in
                if handle != 0 {
                    self?.endBackgroundTask(handle)
                }
            }
            if identifier != .invalid {
                handle = nextBackgroundHandle
                nextBackgroundHandle &+= 1
                backgroundTasks[handle] = identifier
                if nextBackgroundHandle == 0 {
                    nextBackgroundHandle = 1
                }
            }
        }
        return handle
    }

    /// Wraps `UIApplication.endBackgroundTask` and forgets the lease.
    public func endBackgroundTask(_ handle: UInt32) {
        onMainSync {
            guard let identifier = backgroundTasks.removeValue(forKey: handle) else {
                return
            }
            UIApplication.shared.endBackgroundTask(identifier)
        }
    }

    // MARK: VoiceOver / accessibility

    /// Posts a VoiceOver announcement; returns true when posted.
    @discardableResult
    public func announce(_ text: String) -> Bool {
        guard !text.isEmpty else { return false }
        onMain {
            UIAccessibility.post(notification: .announcement, argument: text)
        }
        return true
    }

    // MARK: Main-thread helpers

    private func onMain(_ work: @escaping () -> Void) {
        if Thread.isMainThread {
            work()
        } else {
            DispatchQueue.main.async(execute: work)
        }
    }

    private func onMainSync(_ work: () -> Void) {
        if Thread.isMainThread {
            work()
        } else {
            DispatchQueue.main.sync(execute: work)
        }
    }
}

/// `UIViewControllerBasedStatusBarAppearance = YES` host controller.
///
/// Keep this as the window's root view controller; winit hosts its view
/// underneath it, and the app updates the status bar style through these
/// properties instead of calling the deprecated
/// `UIApplication.setStatusBarStyle`.
public final class AmeRootViewController: UIViewController {
    public var statusBarStyle: UIStatusBarStyle = .lightContent {
        didSet { setNeedsStatusBarAppearanceUpdate() }
    }

    public var statusBarHidden = false {
        didSet { setNeedsStatusBarAppearanceUpdate() }
    }

    public override var preferredStatusBarStyle: UIStatusBarStyle {
        return statusBarStyle
    }

    public override var prefersStatusBarHidden: Bool {
        return statusBarHidden
    }

    public override var preferredStatusBarUpdateAnimation: UIStatusBarAnimation {
        return .fade
    }
}

/// Minimal `UISceneDelegate` that forwards phase transitions to the bridge.
public final class AmeSceneDelegate: NSObject, UISceneDelegate {
    public override init() {
        super.init()
    }

    public func sceneWillConnect(_ scene: UIScene) {
        AmeHostBridge.shared.reportScenePhase(.willConnect)
    }

    public func sceneDidBecomeActive(_ scene: UIScene) {
        AmeHostBridge.shared.reportScenePhase(.didBecomeActive)
    }

    public func sceneWillResignActive(_ scene: UIScene) {
        AmeHostBridge.shared.reportScenePhase(.willResignActive)
    }

    public func sceneDidEnterBackground(_ scene: UIScene) {
        AmeHostBridge.shared.reportScenePhase(.didEnterBackground)
    }

    public func sceneWillEnterForeground(_ scene: UIScene) {
        AmeHostBridge.shared.reportScenePhase(.willEnterForeground)
    }

    public func sceneDidDisconnect(_ scene: UIScene) {
        AmeHostBridge.shared.reportScenePhase(.didDisconnect)
    }
}

// MARK: C entry points imported by the Rust starter.

@_cdecl("ame_ios_request_permission")
public func ameIosRequestPermission(_ permission: Int32) {
    guard let mapped = AmePermission(rawValue: permission) else { return }
    AmeHostBridge.shared.requestPermission(mapped)
}

@_cdecl("ame_ios_begin_background_task")
public func ameIosBeginBackgroundTask(_ name: UnsafePointer<CChar>?) -> UInt32 {
    let taskName = name.map { String(cString: $0) } ?? "ame.background"
    return AmeHostBridge.shared.beginBackgroundTask(named: taskName)
}

@_cdecl("ame_ios_end_background_task")
public func ameIosEndBackgroundTask(_ handle: UInt32) {
    AmeHostBridge.shared.endBackgroundTask(handle)
}

@_cdecl("ame_ios_accessibility_announce")
public func ameIosAccessibilityAnnounce(_ text: UnsafePointer<CChar>?) -> Int32 {
    guard let text, text.pointee != 0 else { return 0 }
    return AmeHostBridge.shared.announce(String(cString: text)) ? 1 : 0
}
