#if os(iOS)
// Reference iOS WidgetKit home-screen widget bridge for AmeUI (#2614).
//
// Backs `HomeWidgetBridge` with App Group `UserDefaults` and reloads widget
// timelines via `WidgetCenter`. Register this object with
// `register_host_home_widget_bridge` (or route your host bridge to it).

import Foundation
import WidgetKit

public final class AmeHomeWidgetBridge {
    public static let shared = AmeHomeWidgetBridge(appGroup: "group.com.example.ameui")
    private let defaults: UserDefaults?
    private let suiteName: String

    public init(appGroup: String) {
        self.suiteName = appGroup
        self.defaults = UserDefaults(suiteName: appGroup)
    }

    public func setValue(_ value: String, forKey key: String) -> Bool {
        guard let defaults else { return false }
        defaults.set(value, forKey: "widget.\(key)")
        return true
    }

    public func getValue(forKey key: String) -> String? {
        defaults?.string(forKey: "widget.\(key)")
    }

    public func removeValue(forKey key: String) {
        defaults?.removeObject(forKey: "widget.\(key)")
    }

    public func reload(widgetKind: String?) {
        if let widgetKind {
            WidgetCenter.shared.reloadTimelines(ofKind: widgetKind)
        } else {
            WidgetCenter.shared.reloadAllTimelines()
        }
    }
}
#endif
