// Minimal simulator host used by `scripts/ios_simulator_smoke.sh`.
//
// winit installs its own `UIApplicationDelegate` and calls `UIApplicationMain`
// from the event loop, so this host only needs to invoke the starter entry
// point on the main thread. A background thread keeps refreshing a heartbeat
// marker inside the app's Documents directory so the smoke script can tell
// that the process survived the settle window, and the runtime's exit status
// is recorded when `runStarter()` returns.

import Foundation
import UIKit

private let documents = FileManager.default.urls(
    for: .documentDirectory, in: .userDomainMask
).first ?? URL(fileURLWithPath: NSTemporaryDirectory())

private func writeMarker(_ name: String, _ text: String) {
    let url = documents.appendingPathComponent("ame-smoke-\(name)")
    try? text.write(to: url, atomically: true, encoding: .utf8)
}

@main
enum AmeSmokeApp {
    static func main() {
        writeMarker("phase", "launching")
        let heartbeat = Thread {
            var tick = 0
            while true {
                tick += 1
                writeMarker("heartbeat", "\(tick)")
                Thread.sleep(forTimeInterval: 1.0)
            }
        }
        heartbeat.start()

        let status = AmeHostBridge.shared.runStarter()
        writeMarker("exit", "\(status)")
        exit(status == 0 ? 0 : 1)
    }
}
