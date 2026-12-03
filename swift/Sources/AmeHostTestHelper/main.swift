import Foundation
import AmeHost

let out = FileHandle.standardOutput
func send(_ line: String) {
    out.write(Data((line + "\n").utf8))
}

let programMode = CommandLine.arguments.contains("--program")
if !programMode {
    guard readLine(strippingNewline: true) != nil else { exit(3) }
}
send("{\"type\":\"ready\",\"protocol_version\":\(AmeHost.protocolVersion),\"tree_version\":\(AmeHost.treeVersion)}")
send("{\"type\":\"headless_frame\",\"theme\":\"light\"}")
while let line = readLine(strippingNewline: true) {
    if line.contains("\"set_binding\"") {
        send("{\"type\":\"binding_updated\",\"name\":\"query\",\"value\":\"東京\"}")
        send("{\"type\":\"headless_frame\",\"theme\":\"light\"}")
    } else if line.contains("\"set_theme\"") && line.contains("\"theme\":\"dark\"") {
        let accent = line.range(of: "\"accent\":\"([^\"]+)\"", options: .regularExpression)
            .map { String(line[$0]).replacingOccurrences(of: "\"accent\":\"", with: "").replacingOccurrences(of: "\"", with: "") }
            ?? ""
        send("{\"type\":\"headless_frame\",\"theme\":\"dark\",\"accent\":\"\(accent)\"}")
    }
}
