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
        var newIdentifier: UIBackgroundTaskIdentifier = .invalid
        var newId = 0
        let handler = { [weak self] in
            guard let self, newId != 0 else { return }
            self.end(id: newId)
        }
        newIdentifier = UIApplication.shared.beginBackgroundTask(withName: name, expirationHandler: handler)
        guard newIdentifier != .invalid else { return nil }
        newId = nextId
        nextId += 1
        let lease = Lease(id: newId, name: name, identifier: newIdentifier)
        leases[newId] = lease
        return lease
    }

    public func end(id: Int) {
        guard let lease = leases.removeValue(forKey: id) else { return }
        UIApplication.shared.endBackgroundTask(lease.identifier)
    }
}
