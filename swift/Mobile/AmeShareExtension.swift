#if os(iOS)
// Reference iOS Share Extension handoff for AmeUI (#2612).
//
// The Share Extension writes pending items into the shared App Group
// container. The host app reads them on launch/foreground and forwards them
// into `IncomingShareQueue` through the Rust `ame_share_push_*` C-ABI exports.
//
// Both the app and the extension need the same App Group entitlement.

import Foundation
import UniformTypeIdentifiers

@_silgen_name("ame_share_push_text")
func ame_share_push_text(_ text: UnsafePointer<CChar>?)

@_silgen_name("ame_share_push_file")
func ame_share_push_file(_ path: UnsafePointer<CChar>?, _ mimeType: UnsafePointer<CChar>?)

public enum AmeShareHandoff {
    public static let appGroup = "group.com.example.ameui"
    public static let pendingKey = "ame.pendingShares"

    /// Called from the Share Extension's `NSExtensionRequestHandling`.
    public static func enqueueShare(text: String?, url: URL?, fileURL: URL?) {
        var items: [[String: String]] = []
        if let text, !text.isEmpty {
            items.append(["kind": "text", "value": text])
        }
        if let url {
            items.append(["kind": "link", "value": url.absoluteString])
        }
        if let fileURL {
            items.append(["kind": "file", "value": fileURL.path])
        }
        guard let defaults = UserDefaults(suiteName: appGroup) else { return }
        let existing = defaults.array(forKey: pendingKey) as? [[String: String]] ?? []
        defaults.set(existing + items, forKey: pendingKey)
    }

    /// Called from the host app on launch / `onOpenURL`.
    public static func drainIntoRuntime() {
        guard let defaults = UserDefaults(suiteName: appGroup),
              let items = defaults.array(forKey: pendingKey) as? [[String: String]] else { return }
        defaults.removeObject(forKey: pendingKey)
        for item in items {
            guard let kind = item["kind"], let value = item["value"] else { continue }
            switch kind {
            case "text", "link":
                value.withCString { ame_share_push_text($0) }
            case "file":
                let mime = mimeType(for: value)
                value.withCString { path in
                    mime.withCString { ame_share_push_file(path, $0) }
                }
            default:
                continue
            }
        }
    }

    private static func mimeType(for path: String) -> String {
        let url = URL(fileURLWithPath: path)
        if let type = UTType(filenameExtension: url.pathExtension), let mime = type.preferredMIMEType {
            return mime
        }
        return "application/octet-stream"
    }
}
#endif
