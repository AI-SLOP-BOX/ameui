// SKStoreReviewController reference adapter (#2601).
//
// Mirrors `src/platform/in_app_review.rs`. The Rust side invokes StoreKit
// natively on iOS; this adapter lets a Swift host route the request through a
// host bridge (`set_in_app_review_host_backend`).
//
// The OS controls whether a prompt is actually displayed (at most a few times
// per year), so a successful dispatch always returns `.requested`.

import StoreKit
import UIKit

public enum AmeInAppReviewOutcome {
    case requested
    case unsupported
}

public final class AmeInAppReview {
    private let gate: AmeReviewPromptGate

    public init(minimumEvents: UInt32 = 3) {
        self.gate = AmeReviewPromptGate(minimumEvents: minimumEvents)
    }

    /// Call from the main thread only.
    public func requestReview() -> AmeInAppReviewOutcome {
        guard Thread.isMainThread else { return .unsupported }
        if #available(iOS 14.0, *), let scene = Self.foregroundWindowScene() {
            SKStoreReviewController.requestReview(in: scene)
            return .requested
        }
        SKStoreReviewController.requestReview()
        return .requested
    }

    public func recordEventAndMaybeRequestReview() -> AmeInAppReviewOutcome? {
        gate.record { requestReview() }
    }

    private static func foregroundWindowScene() -> UIWindowScene? {
        UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .first { $0.activationState == .foregroundActive }
    }
}

/// Once-per-threshold review prompt gate matching `ReviewPromptGate`.
public struct AmeReviewPromptGate {
    private let minimumEvents: UInt32
    private var eventCount: UInt32 = 0
    private var requested = false

    public init(minimumEvents: UInt32) {
        self.minimumEvents = minimumEvents
    }

    public mutating func record(
        _ request: () -> AmeInAppReviewOutcome
    ) -> AmeInAppReviewOutcome? {
        eventCount = eventCount &+ 1
        guard !requested, eventCount >= minimumEvents else { return nil }
        requested = true
        return request()
    }

    public var hasRequested: Bool { requested }
}
