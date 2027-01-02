#if os(iOS)
// Reference iOS APNs adapter for AmeUI (#2609).
//
// Requirements:
// - Enable the "Push Notifications" capability and `aps-environment`
//   entitlement (`development` / `production`).
// - Forward `AppDelegate` callbacks to `AmePushNotifications.shared`.
// - Cold/warm notification taps are routed into `NotificationPayload` through
//   the Rust `ame_push_*` C-ABI exports.

import UIKit
import UserNotifications

@_silgen_name("ame_push_report_permission")
func ame_push_report_permission(_ raw: Int32)

@_silgen_name("ame_push_report_token")
func ame_push_report_token(_ token: UnsafePointer<CChar>?)

@_silgen_name("ame_push_report_registration_failed")
func ame_push_report_registration_failed(_ reason: UnsafePointer<CChar>?)

@_silgen_name("ame_push_deliver_payload")
func ame_push_deliver_payload(_ id: UnsafePointer<CChar>?, _ route: UnsafePointer<CChar>?, _ launchKind: Int32)

@_cdecl("ame_ios_push_request_permission")
public func ame_ios_push_request_permission() -> Int32 {
    AmePushNotifications.shared.requestPermissionSynchronously()
}

public final class AmePushNotifications: NSObject, UNUserNotificationCenterDelegate {
    public static let shared = AmePushNotifications()

    private var pending: ((Int32) -> Void)?
    private let lock = NSLock()

    public func install() {
        UNUserNotificationCenter.current().delegate = self
    }

    private final class PermissionProbe {
        private let lock = NSLock()
        private let completion = DispatchSemaphore(value: 0)
        private var result: Int32 = 0
        private var finished = false

        func complete(_ code: Int32) {
            lock.lock()
            if !finished {
                result = code
                finished = true
                lock.unlock()
                completion.signal()
            } else {
                lock.unlock()
            }
        }

        var value: Int32 {
            lock.lock()
            defer { lock.unlock() }
            return result
        }

        var isFinished: Bool {
            lock.lock()
            defer { lock.unlock() }
            return finished
        }

        func wait(_ timeout: TimeInterval) {
            if Thread.isMainThread {
                let deadline = Date().addingTimeInterval(timeout)
                while !isFinished && Date() < deadline {
                    RunLoop.current.run(until: Date().addingTimeInterval(0.01))
                }
            } else {
                _ = completion.wait(timeout: .now() + timeout)
            }
        }
    }

    /// Bridges the synchronous Rust call onto `UNUserNotificationCenter`.
    /// Returns 0 while the OS prompt is still pending (the callback later
    /// reports the final permission through `ame_push_report_permission`).
    public func requestPermissionSynchronously() -> Int32 {
        let center = UNUserNotificationCenter.current()
        let probe = PermissionProbe()
        center.getNotificationSettings { settings in
            switch settings.authorizationStatus {
            case .authorized, .provisional, .ephemeral:
                probe.complete(1)
                ame_push_report_permission(1)
            case .denied:
                probe.complete(2)
                ame_push_report_permission(2)
            default:
                center.requestAuthorization(options: [.alert, .badge, .sound]) { granted, _ in
                    DispatchQueue.main.async {
                        let code: Int32 = granted ? 1 : 2
                        ame_push_report_permission(code)
                        if granted {
                            UIApplication.shared.registerForRemoteNotifications()
                        }
                    }
                }
                probe.complete(0)
            }
        }
        // Give an already-resolved settings callback a brief chance to finish.
        probe.wait(0.1)
        return probe.value
    }

    public func didRegisterForRemoteNotifications(deviceToken: Data) {
        let hex = deviceToken.map { String(format: "%02x", $0) }.joined()
        hex.withCString { ame_push_report_token($0) }
        ame_push_report_permission(1)
    }

    public func didFailToRegisterForRemoteNotifications(error: Error) {
        error.localizedDescription.withCString { ame_push_report_registration_failed($0) }
    }

    public func handleNotificationTap(userInfo: [AnyHashable: Any], coldStart: Bool) {
        let id = (userInfo["id"] as? String) ?? (userInfo["gcm.message_id"] as? String) ?? ""
        let route = userInfo["route"] as? String
        id.withCString { idPtr in
            if let route {
                route.withCString { routePtr in
                    ame_push_deliver_payload(idPtr, routePtr, coldStart ? 0 : 1)
                }
            } else {
                ame_push_deliver_payload(idPtr, nil, coldStart ? 0 : 1)
            }
        }
    }

    public func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        handleNotificationTap(userInfo: response.notification.request.content.userInfo, coldStart: false)
        completionHandler()
    }
}
#endif
