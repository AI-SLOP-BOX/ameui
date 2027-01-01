import Foundation

#if canImport(ActivityKit)
import ActivityKit
#endif

/// Errors mirroring `ame_ui::platform::LiveActivityError`.
public enum LiveActivityAdapterError: Error, Equatable, CustomStringConvertible {
    case unsupported
    case notFound
    case expired
    case backend(String)
    case invalidPayload(String)

    public var description: String {
        switch self {
        case .unsupported: return "Live Activities are unsupported or disabled on this device"
        case .notFound: return "Live Activity not found"
        case .expired: return "Live Activity has expired"
        case .backend(let message): return message
        case .invalidPayload(let message): return message
        }
    }
}

/// JSON envelope emitted by `LiveActivityPayload::encode` in the Rust runtime:
/// `{"activity_type": "Delivery", "state": {...}}`.
public struct LiveActivityPayloadEnvelope: Codable, Equatable, Sendable {
    public let activityType: String
    public let state: JSONValue

    enum CodingKeys: String, CodingKey {
        case activityType = "activity_type"
        case state
    }

    /// Decodes and validates the canonical envelope produced by the runtime.
    public static func decode(_ json: String) throws -> LiveActivityPayloadEnvelope {
        guard let data = json.data(using: .utf8) else {
            throw LiveActivityAdapterError.invalidPayload("payload is not UTF-8")
        }
        let envelope: LiveActivityPayloadEnvelope
        do {
            envelope = try JSONDecoder().decode(LiveActivityPayloadEnvelope.self, from: data)
        } catch {
            throw LiveActivityAdapterError.invalidPayload("invalid payload JSON: \(error)")
        }
        guard !envelope.activityType.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw LiveActivityAdapterError.invalidPayload("activity_type must not be empty")
        }
        return envelope
    }
}

/// Minimal dynamic JSON value used for the opaque activity content state.
public enum JSONValue: Codable, Equatable, Sendable {
    case string(String)
    case number(Double)
    case bool(Bool)
    case object([String: JSONValue])
    case array([JSONValue])
    case null

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let value = try? container.decode(Bool.self) {
            self = .bool(value)
        } else if let value = try? container.decode(Double.self) {
            self = .number(value)
        } else if let value = try? container.decode(String.self) {
            self = .string(value)
        } else if let value = try? container.decode([JSONValue].self) {
            self = .array(value)
        } else if let value = try? container.decode([String: JSONValue].self) {
            self = .object(value)
        } else {
            throw DecodingError.dataCorruptedError(in: container, debugDescription: "unsupported JSON value")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .string(let value): try container.encode(value)
        case .number(let value): try container.encode(value)
        case .bool(let value): try container.encode(value)
        case .object(let value): try container.encode(value)
        case .array(let value): try container.encode(value)
        case .null: try container.encodeNil()
        }
    }
}

#if os(iOS) && canImport(ActivityKit)

/// Reference `ActivityAttributes` template matching the documented JSON schema.
///
/// The Dynamic Island and Lock Screen widgets render from these properties; the
/// opaque `stateJSON` carries arbitrary runtime state so a single template can
/// be reused across activity types.
public struct AmeLiveActivityAttributes: ActivityAttributes {
    public struct ContentState: Codable, Hashable, Sendable {
        public var title: String
        public var subtitle: String?
        public var progress: Double?
        public var stateJSON: String?

        public init(title: String, subtitle: String? = nil, progress: Double? = nil, stateJSON: String? = nil) {
            self.title = title
            self.subtitle = subtitle
            self.progress = progress
            self.stateJSON = stateJSON
        }
    }

    public var activityType: String
    public var appBundleID: String

    public init(activityType: String, appBundleID: String = Bundle.main.bundleIdentifier ?? "app") {
        self.activityType = activityType
        self.appBundleID = appBundleID
    }
}

/// Swift reference implementation of the Rust `LiveActivityBridge` contract.
///
/// Wraps `Activity.request`, `Activity.update`, and `Activity.end`. On iOS
/// versions older than 16.1, when Live Activities are disabled by the user, or
/// when the Info.plist `NSSupportsLiveActivities` key is missing, every
/// operation returns `.unsupported` so the Rust side can fall back safely.
@available(iOS 16.1, *)
public final class LiveActivityAdapter {
    private var activities: [String: Activity<AmeLiveActivityAttributes>] = [:]
    private var pendingTasks: [String: Task<Void, Never>] = [:]
    private let lock = NSLock()

    public init() {}

    /// Starts a new activity from a canonical `{"activity_type", "state"}` payload.
    public func start(payloadJSON: String) throws -> String {
        let envelope = try LiveActivityPayloadEnvelope.decode(payloadJSON)
        return try start(envelope: envelope)
    }

    /// Starts a new activity and returns its identifier.
    public func start(envelope: LiveActivityPayloadEnvelope) throws -> String {
        guard ActivityAuthorizationInfo().areActivitiesEnabled else {
            throw LiveActivityAdapterError.unsupported
        }
        let attributes = AmeLiveActivityAttributes(activityType: envelope.activityType)
        let content = ActivityContent(
            state: contentState(for: envelope),
            staleDate: nil
        )
        do {
            let activity = try Activity<AmeLiveActivityAttributes>.request(
                attributes: attributes,
                content: content,
                pushType: nil
            )
            lock.lock()
            activities[activity.id] = activity
            lock.unlock()
            return activity.id
        } catch {
            throw LiveActivityAdapterError.backend("Activity.request failed: \(error)")
        }
    }

    /// Updates an existing activity with a new JSON state payload.
    public func update(id: String, stateJSON: String) throws {
        let state = try decodeState(stateJSON)
        lock.lock()
        guard let activity = activities[id] else {
            lock.unlock()
            if Activity<AmeLiveActivityAttributes>.activities.contains(where: { $0.id == id }) {
                throw LiveActivityAdapterError.expired
            }
            throw LiveActivityAdapterError.notFound
        }
        let content = ActivityContent(
            state: contentState(from: state, fallbackTitle: activity.attributes.activityType),
            staleDate: nil
        )
        enqueueLocked(id: id) {
            await activity.update(content)
        }
        lock.unlock()
    }

    /// Ends an activity, optionally applying a final state payload.
    public func end(id: String, finalStateJSON: String? = nil) throws {
        let finalState = try finalStateJSON.map { try decodeState($0) }
        lock.lock()
        guard let activity = activities.removeValue(forKey: id) else {
            lock.unlock()
            throw LiveActivityAdapterError.notFound
        }
        let finalContent: ActivityContent<AmeLiveActivityAttributes.ContentState>
        if let finalState {
            finalContent = ActivityContent(
                state: contentState(from: finalState, fallbackTitle: activity.attributes.activityType),
                staleDate: nil
            )
        } else {
            finalContent = activity.content
        }
        enqueueLocked(id: id) {
            await activity.end(finalContent, dismissalPolicy: .default)
            self.clearPendingTask(id: id)
        }
        lock.unlock()
    }

    private func enqueueLocked(id: String, operation: @escaping () async -> Void) {
        let previous = pendingTasks[id]
        let task = Task {
            await previous?.value
            await operation()
        }
        pendingTasks[id] = task
    }

    private func clearPendingTask(id: String) {
        lock.lock()
        pendingTasks.removeValue(forKey: id)
        lock.unlock()
    }

    private func decodeState(_ stateJSON: String) throws -> JSONValue {
        guard let data = stateJSON.data(using: .utf8) else {
            throw LiveActivityAdapterError.invalidPayload("state JSON is not UTF-8")
        }
        do {
            return try JSONDecoder().decode(JSONValue.self, from: data)
        } catch {
            throw LiveActivityAdapterError.invalidPayload("invalid state JSON: \(error)")
        }
    }

    private func contentState(for envelope: LiveActivityPayloadEnvelope) -> AmeLiveActivityAttributes.ContentState {
        contentState(from: envelope.state, fallbackTitle: envelope.activityType)
    }

    private func contentState(
        from state: JSONValue,
        fallbackTitle: String
    ) -> AmeLiveActivityAttributes.ContentState {
        var title = fallbackTitle
        var subtitle: String?
        var progress: Double?
        if case .object(let object) = state {
            if case .string(let value)? = object["title"] { title = value }
            if case .string(let value)? = object["subtitle"] { subtitle = value }
            if case .number(let value)? = object["progress"] { progress = value }
        }
        let encodedState = (try? JSONEncoder().encode(state))
            .flatMap { String(data: $0, encoding: .utf8) }
        return AmeLiveActivityAttributes.ContentState(
            title: title,
            subtitle: subtitle,
            progress: progress,
            stateJSON: encodedState
        )
    }
}

/// Safe fallback for iOS < 16.1: reports `unsupported` for every operation.
public struct LiveActivityUnsupportedAdapter {
    public init() {}
    public func start(payloadJSON _: String) -> Result<String, LiveActivityAdapterError> { .failure(.unsupported) }
    public func update(id _: String, stateJSON _: String) -> Result<Void, LiveActivityAdapterError> { .failure(.unsupported) }
    public func end(id _: String, finalStateJSON _: String?) -> Result<Void, LiveActivityAdapterError> { .failure(.unsupported) }
}

/// Creates the appropriate adapter for the running OS version.
public enum LiveActivityAdapterFactory {
    public static func make() -> AnyLiveActivityAdapter {
        if #available(iOS 16.1, *) {
            return .available(LiveActivityAdapter())
        }
        return .unsupported
    }
}

public enum AnyLiveActivityAdapter {
    case available(LiveActivityAdapter)
    case unsupported

    public func start(payloadJSON: String) -> Result<String, LiveActivityAdapterError> {
        switch self {
        case .available(let adapter):
            do { return .success(try adapter.start(payloadJSON: payloadJSON)) }
            catch let error as LiveActivityAdapterError { return .failure(error) }
            catch { return .failure(.backend("\(error)")) }
        case .unsupported:
            return .failure(.unsupported)
        }
    }

    public func update(id: String, stateJSON: String) -> Result<Void, LiveActivityAdapterError> {
        switch self {
        case .available(let adapter):
            do { try adapter.update(id: id, stateJSON: stateJSON); return .success(()) }
            catch let error as LiveActivityAdapterError { return .failure(error) }
            catch { return .failure(.backend("\(error)")) }
        case .unsupported:
            return .failure(.unsupported)
        }
    }

    public func end(id: String, finalStateJSON: String? = nil) -> Result<Void, LiveActivityAdapterError> {
        switch self {
        case .available(let adapter):
            do { try adapter.end(id: id, finalStateJSON: finalStateJSON); return .success(()) }
            catch let error as LiveActivityAdapterError { return .failure(error) }
            catch { return .failure(.backend("\(error)")) }
        case .unsupported:
            return .failure(.unsupported)
        }
    }
}

#endif
