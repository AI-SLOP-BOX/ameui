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

    /// Bridges the synchronous Rust call onto `UNUserNotificationCenter`.
    /// Returns 0 while the OS prompt is still pending (the callback later
    /// reports the final permission through `ame_push_report_permission`).
    public func requestPermissionSynchronously() -> Int32 {
        let center = UNUserNotificationCenter.current()
        var finished = false
        var result: Int32 = 0
        center.getNotificationSettings { settings in
            switch settings.authorizationStatus {
            case .authorized, .provisional, .ephemeral:
                result = 1
                finished = true
                ame_push_report_permission(1)
            case .denied:
                result = 2
                finished = true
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
            }
        }
        // Give the settings callback a brief chance to complete synchronously.
        let deadline = Date().addingTimeInterval(0.1)
        while !finished && Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.01))
        }
        return result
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
