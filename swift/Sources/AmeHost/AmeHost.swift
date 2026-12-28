import Foundation

/// JSON Lines host adapter for the native Ame runtime.
///
/// Layout, input dispatch, and rendering live in the Ame runtime; this library
/// only owns the process and the line-based protocol. The handshake, asset
/// policy, and binding validation mirror the Go, Java, JavaScript, and Python
/// host bindings (same host protocol and shared ViewTree version).
public enum AmeHostError: Error, CustomStringConvertible {
    case hostMustNotBeEmpty
    case incompatibleHandshake(String)
    case invalidTree(String)
    case invalidTheme(String)
    case invalidAccent(String)
    case invalidBindingName(String)
    case invalidBindingValue(String)
    case invalidAssetIdentity(String)
    case invalidAssetData(String)
    case invalidJSON(String)
    case hostClosed
    case hostExited(String)

    public var description: String {
        switch self {
        case .hostMustNotBeEmpty: return "Ame host command must not be empty"
        case .incompatibleHandshake(let line): return "incompatible Ame host handshake: \(line)"
        case .invalidTree(let message): return message
        case .invalidTheme(let theme): return "unknown Ame theme \(theme)"
        case .invalidAccent(let accent): return "accent must be '#RRGGBB', got \(accent)"
        case .invalidBindingName(let name): return "binding name must be an Ame identifier: \(name)"
        case .invalidBindingValue(let message): return message
        case .invalidAssetIdentity(let message): return message
        case .invalidAssetData(let message): return message
        case .invalidJSON(let message): return message
        case .hostClosed: return "Ame host is closed"
        case .hostExited(let message): return message
        }
    }
}

public final class AmeHost {
    public static let protocolVersion = 10
    public static let treeVersion = 80

    private let process: Process
    private let stdinHandle: FileHandle
    private let stdoutHandle: FileHandle
    private let writeLock = NSLock()
    private var lineBuffer = Data()
    public private(set) var isClosed = false

    private init(process: Process, stdinHandle: FileHandle, stdoutHandle: FileHandle) {
        self.process = process
        self.stdinHandle = stdinHandle
        self.stdoutHandle = stdoutHandle
    }

    /// Launch the native runtime with an initial shared tree replacement.
    public static func start(command: [String], initialTree: Data) throws -> AmeHost {
        try validateTree(initialTree)
        let host = try launch(command: command)
        do {
            try host.write(initialTree)
            try host.waitReady()
            return host
        } catch {
            host.closeQuietly()
            throw error
        }
    }

    /// Launch the native runtime in program mode (e.g. `--program deck.ame`).
    public static func startProgram(command: [String]) throws -> AmeHost {
        let host = try launch(command: command)
        do {
            try host.waitReady()
            return host
        } catch {
            host.closeQuietly()
            throw error
        }
    }

    private static func launch(command: [String]) throws -> AmeHost {
        guard !command.isEmpty else { throw AmeHostError.hostMustNotBeEmpty }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: command[0])
        process.arguments = Array(command.dropFirst())
        process.standardError = FileHandle.standardError
        let stdoutPipe = Pipe()
        let stdinPipe = Pipe()
        process.standardOutput = stdoutPipe
        process.standardInput = stdinPipe
        try process.run()
        return AmeHost(process: process, stdinHandle: stdinPipe.fileHandleForWriting, stdoutHandle: stdoutPipe.fileHandleForReading)
    }

    private func waitReady() throws {
        let ready = try next()
        let exactInt = { (value: Any?, expected: Int) -> Bool in
            guard let number = value as? NSNumber else { return false }
            let t = String(cString: number.objCType)
            if t == "c" || t == "B" || t == "b" { return false }
            let d = number.doubleValue
            return d.isFinite && d == d.rounded() && d == Double(expected)
        }
        guard ready["type"] as? String == "ready",
              exactInt(ready["protocol_version"], AmeHost.protocolVersion),
              exactInt(ready["tree_version"], AmeHost.treeVersion) else {
            let line = (try? JSONSerialization.data(
                withJSONObject: ready, options: [.fragmentsAllowed]
            )).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
            throw AmeHostError.incompatibleHandshake(line)
        }
    }

    /// Read one validated protocol event. Events must be JSON objects.
    public func next() throws -> [String: Any] {
        while true {
            if let range = lineBuffer.firstRange(of: Data([0x0A])) {
                let line = lineBuffer.subdata(in: lineBuffer.startIndex..<range.lowerBound)
                lineBuffer.removeSubrange(lineBuffer.startIndex..<range.upperBound)
                return try decodeLine(line)
            }
            let chunk = stdoutHandle.availableData
            if chunk.isEmpty {
                if lineBuffer.isEmpty {
                    throw AmeHostError.invalidJSON("Ame host closed stdout")
                }
                throw AmeHostError.invalidJSON("Ame host closed stdout mid-event")
            }
            lineBuffer.append(chunk)
            if lineBuffer.count > 8 * 1024 * 1024 {
                throw AmeHostError.invalidJSON("Ame host event exceeded 8 MiB")
            }
        }
    }

    /// Send a complete shared tree replacement.
    public func sendTree(_ tree: Data) throws {
        try AmeHost.validateTree(tree)
        let object = try JSONSerialization.jsonObject(with: tree, options: [])
        let compact = try JSONSerialization.data(withJSONObject: object, options: [])
        try write(compact)
    }

    /// Switch the semantic palette used by the native runtime. A non-nil
    /// accent is the optional host protocol v10 #RRGGBB brand colour; nil
    /// keeps the v9 wire shape and the runtime theme palette.
    public func sendTheme(_ theme: String, accent: String? = nil) throws {
        guard theme == "light" || theme == "dark" else {
            throw AmeHostError.invalidTheme(theme)
        }
        var record: [String: Any] = ["type": "set_theme", "theme": theme]
        if let accent = accent {
            guard accent.range(of: "^#[0-9a-fA-F]{6}$", options: .regularExpression) != nil else {
                throw AmeHostError.invalidAccent(accent)
            }
            record["accent"] = accent
        }
        try writeJSON(record)
    }

    /// Submit a JSON value for a binding declared in .ame.
    public func sendBinding(name: String, value: Any) throws {
        guard AmeHost.isValidBindingName(name) else {
            throw AmeHostError.invalidBindingName(name)
        }
        try AmeHost.validateBindingValue(value)
        try writeJSON(["type": "set_binding", "name": name, "value": value])
    }

    /// Return bounded app-owned image bytes requested by the runtime.
    public func sendAsset(assetID: String, revision: UInt64, mime: String, data: Data) throws {
        try AmeHost.validateAssetIdentity(assetID: assetID, revision: revision)
        guard !data.isEmpty, data.count <= 4 * 1024 * 1024 else {
            throw AmeHostError.invalidAssetData("Ame asset data must contain 1-4 MiB of bytes")
        }
        switch mime {
        case "image/png", "image/jpeg", "image/webp", "image/gif":
            break
        case "image/svg+xml":
            guard String(data: data, encoding: .utf8) != nil else {
                throw AmeHostError.invalidAssetData("SVG asset data must be valid UTF-8")
            }
        default:
            throw AmeHostError.invalidAssetData("unsupported Ame asset MIME type \(mime)")
        }
        try writeJSON([
            "type": "asset_response",
            "asset_id": assetID,
            "revision": revision,
            "mime": mime,
            "data": data.base64EncodedString(),
        ])
    }

    /// Return a recoverable lookup/decode failure for one requested asset.
    public func failAsset(assetID: String, revision: UInt64, message: String) throws {
        try AmeHost.validateAssetIdentity(assetID: assetID, revision: revision)
        guard !message.isEmpty else {
            throw AmeHostError.invalidAssetData("Ame asset error message must not be empty")
        }
        try writeJSON([
            "type": "asset_response",
            "asset_id": assetID,
            "revision": revision,
            "error": String(String.UnicodeScalarView(message.unicodeScalars.prefix(1024))),
        ])
    }

    private static let maxSafeInteger: Int64 = 9_007_199_254_740_991

    static func isValidBindingName(_ name: String) -> Bool {
        let scalars = Array(name.unicodeScalars)
        guard let first = scalars.first else { return false }
        let isLetter = { (c: UnicodeScalar) in
            ("a"..."z").contains(Character(c)) || ("A"..."Z").contains(Character(c)) || c == "_"
        }
        guard isLetter(first) else { return false }
        return scalars.dropFirst().allSatisfy { scalar in
            let character = Character(scalar)
            return character == "_" || (character.isASCII && (character.isLetter || character.isNumber))
        }
    }

    static func validateBindingValue(_ value: Any) throws {
        switch value {
        case is NSNull:
            return
        case is Bool, is String:
            return
        case let number as NSNumber:
            let objCType = String(cString: number.objCType)
            if objCType == "c" || objCType == "B" || objCType == "b" {
                return
            }
            let double = number.doubleValue
            guard double.isFinite else {
                throw AmeHostError.invalidBindingValue("Ame host binding floats must be finite")
            }
            if double == double.rounded() {
                guard abs(double) <= Double(maxSafeInteger) else {
                    throw AmeHostError.invalidBindingValue("Ame host binding integers must be cross-language safe")
                }
                guard abs(number.int64Value) <= maxSafeInteger else {
                    throw AmeHostError.invalidBindingValue("Ame host binding integers must be cross-language safe")
                }
            }
            return
        case let array as [Any]:
            for item in array { try validateBindingValue(item) }
        case let dictionary as [String: Any]:
            for item in dictionary.values { try validateBindingValue(item) }
        default:
            throw AmeHostError.invalidBindingValue("unsupported Ame host binding value \(type(of: value))")
        }
    }

    static func validateAssetIdentity(assetID: String, revision: UInt64) throws {
        guard !assetID.isEmpty, assetID.unicodeScalars.count <= 1024 else {
            throw AmeHostError.invalidAssetIdentity("Ame asset ID must contain 1-1024 characters")
        }
        guard revision <= UInt64(maxSafeInteger) else {
            throw AmeHostError.invalidAssetIdentity("Ame asset revision must be a safe non-negative integer")
        }
    }

    static func validateTree(_ tree: Data) throws {
        guard let object = try? JSONSerialization.jsonObject(with: tree, options: .fragmentsAllowed),
              let dictionary = object as? [String: Any],
              let version = (dictionary["version"] as? NSNumber)?.intValue else {
            throw AmeHostError.invalidTree("invalid ViewTree JSON")
        }
        guard version == AmeHost.treeVersion else {
            throw AmeHostError.invalidTree(
                "unsupported ViewTree version \(version) (supported \(AmeHost.treeVersion))"
            )
        }
    }

    private func decodeLine(_ line: Data) throws -> [String: Any] {
        guard let object = try? JSONSerialization.jsonObject(with: line, options: .fragmentsAllowed),
              let event = object as? [String: Any] else {
            throw AmeHostError.invalidJSON("Ame host event must be a JSON object")
        }
        return event
    }

    private func writeJSON(_ object: [String: Any]) throws {
        let line = try JSONSerialization.data(withJSONObject: object, options: [])
        try write(line)
    }

    private func write(_ data: Data) throws {
        writeLock.lock()
        defer { writeLock.unlock() }
        if isClosed { throw AmeHostError.hostClosed }
        stdinHandle.write(data)
        stdinHandle.write(Data([0x0A]))
    }

    /// Close stdin and wait briefly for the runtime to exit, mirroring the Go adapter.
    public func close() throws {
        writeLock.lock()
        if isClosed {
            writeLock.unlock()
            return
        }
        isClosed = true
        try? stdinHandle.close()
        writeLock.unlock()
        let deadline = Date().addingTimeInterval(2)
        while process.isRunning && Date() < deadline {
            Thread.sleep(forTimeInterval: 0.01)
        }
        if process.isRunning {
            process.terminate()
        }
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw AmeHostError.hostExited("Ame host exited with status \(process.terminationStatus)")
        }
    }

    private func closeQuietly() {
        writeLock.lock()
        if !isClosed {
            isClosed = true
            try? stdinHandle.close()
        }
        writeLock.unlock()
        if process.isRunning {
            process.terminate()
        }
        process.waitUntilExit()
    }
}
