#if os(iOS)
// Reference iOS background task lease adapter for AmeUI (#2607).
//
// Note: the Rust runtime also implements `beginBackgroundTaskWithName:` via
// objc2-ui-kit (`src/platform/background_task.rs`). This Swift helper shows
// the equivalent host-side coordinator including the expiration handler that
// ends the task so iOS never terminates the app for a leaked assertion.

import Foundation
import UIKit

public final class AmeBackgroundTaskCoordinator {
    public struct Lease {
        public let id: Int
        public let name: String
        let identifier: UIBackgroundTaskIdentifier
    }

    public static let shared = AmeBackgroundTaskCoordinator()
    private var nextId = 1
    private var leases: [Int: Lease] = [:]

    public func begin(name: String) -> Lease? {
        var lease: Lease?
        let work = {
            let newId = self.nextId
            self.nextId += 1
            var expiredEarly = false
            let handler = { [weak self] in
                guard let self else { return }
                if let created = self.leases.removeValue(forKey: newId) {
                    UIApplication.shared.endBackgroundTask(created.identifier)
                } else {
                    expiredEarly = true
                }
            }
            let identifier = UIApplication.shared.beginBackgroundTask(
                withName: name,
                expirationHandler: handler
            )
            guard identifier != .invalid else { return }
            if expiredEarly {
                UIApplication.shared.endBackgroundTask(identifier)
                return
            }
            let created = Lease(id: newId, name: name, identifier: identifier)
            self.leases[newId] = created
            lease = created
        }
        if Thread.isMainThread {
            work()
        } else {
            DispatchQueue.main.sync(execute: work)
        }
        return lease
    }

    public func end(id: Int) {
        let work = {
            guard let lease = self.leases.removeValue(forKey: id) else { return }
            UIApplication.shared.endBackgroundTask(lease.identifier)
        }
        if Thread.isMainThread {
            work()
        } else {
            DispatchQueue.main.sync(execute: work)
        }
    }
}
#endif
