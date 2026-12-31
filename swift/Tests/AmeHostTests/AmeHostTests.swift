import XCTest
@testable import AmeHost

/// Location of the built helper executable relative to this source file.
private func helperPath() -> String {
    URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent() // AmeHostTests
        .deletingLastPathComponent() // Tests
        .deletingLastPathComponent() // package root
        .appendingPathComponent(".build/debug/AmeHostTestHelper")
        .path
}

final class AmeHostTests: XCTestCase {
    private func makeTree() -> Data {
        Data(#"{"version":\#(AmeHost.treeVersion),"root":{"id":0,"identity":{"segments":[]},"kind":{"type":"text","value":"Swift host"},"children":[]}}"#.utf8)
    }

    func testClientRoundTrip() throws {
        let host = try AmeHost.start(command: [helperPath()], initialTree: makeTree())
        defer { try? host.close() }
        let frame = try host.next()
        XCTAssertEqual(frame["type"] as? String, "headless_frame")
        try host.sendTheme("dark")
        let dark = try host.next()
        XCTAssertEqual(dark["theme"] as? String, "dark")
        // Host protocol v10: the accent must reach the runtime verbatim.
        try host.sendTheme("dark", accent: "#E98245")
        let accented = try host.next()
        XCTAssertEqual(accented["theme"] as? String, "dark")
        XCTAssertEqual(accented["accent"] as? String, "#E98245")
        XCTAssertThrowsError(try host.sendTheme("dark", accent: "#ABC"))
    }

    func testProgramBindingRoundTrip() throws {
        let host = try AmeHost.startProgram(command: [helperPath(), "--program"])
        defer { try? host.close() }
        _ = try host.next() // initial frame
        try host.sendBinding(name: "query", value: "東京")
        let updated = try host.next()
        XCTAssertEqual(updated["type"] as? String, "binding_updated")
        XCTAssertEqual(updated["value"] as? String, "東京")
        _ = try host.next() // rendered frame after the update
    }

    func testRejectsUnsupportedTreeVersion() {
        XCTAssertThrowsError(
            try AmeHost.start(command: [helperPath()], initialTree: Data(#"{"version":999}"#.utf8))
        )
    }

    func testRejectsInvalidBindingName() throws {
        let host = try AmeHost.start(command: [helperPath()], initialTree: makeTree())
        defer { try? host.close() }
        _ = try host.next()
        XCTAssertThrowsError(try host.sendBinding(name: "not an identifier!", value: 1))
    }

    func testRejectsOversizedAsset() throws {
        let host = try AmeHost.start(command: [helperPath()], initialTree: makeTree())
        defer { try? host.close() }
        _ = try host.next()
        XCTAssertThrowsError(
            try host.sendAsset(
                assetID: "app.test",
                revision: 1,
                mime: "image/png",
                data: Data(repeating: 0x41, count: 4 * 1024 * 1024 + 1)
            )
        )
    }

    func testRejectsUnknownMime() throws {
        let host = try AmeHost.start(command: [helperPath()], initialTree: makeTree())
        defer { try? host.close() }
        _ = try host.next()
        XCTAssertThrowsError(
            try host.sendAsset(
                assetID: "app.test",
                revision: 1,
                mime: "image/bmp",
                data: Data([0x01])
            )
        )
    }

    func testValidateTreeRequiresExactIntegerVersion() throws {
        XCTAssertNoThrow(try AmeHost.validateTree(makeTree()))
        for raw in [
            #"{"version":true}"#,
            #"{"version":false}"#,
            #"{"version":80.5}"#,
            #"{"version":999}"#,
            #"{"version":"80"}"#,
            #"{"version":1e30}"#,
            #"{"version":null}"#,
        ] {
            XCTAssertThrowsError(try AmeHost.validateTree(Data(raw.utf8)), raw)
        }
    }

    func testCloseEscalatesFromSIGTERMToSIGKILL() throws {
        let host = try AmeHost.startProgram(command: [helperPath(), "--program", "--stubborn"])
        _ = try host.next()
        let started = Date()
        XCTAssertThrowsError(try host.close())
        let elapsed = Date().timeIntervalSince(started)
        XCTAssertTrue(host.isClosed)
        XCTAssertGreaterThanOrEqual(elapsed, 3.5)
        XCTAssertLessThan(elapsed, 10)
    }

    func testValidateBindingValueEnforcesSafeIntegersAndDepth() {
        XCTAssertNoThrow(try AmeHost.validateBindingValue(NSNumber(value: 9_007_199_254_740_991)))
        XCTAssertNoThrow(try AmeHost.validateBindingValue(NSNumber(value: -9_007_199_254_740_991)))
        XCTAssertNoThrow(try AmeHost.validateBindingValue(NSNumber(value: 1.5)))
        XCTAssertThrowsError(try AmeHost.validateBindingValue(NSNumber(value: 9_007_199_254_740_992)))
        XCTAssertThrowsError(try AmeHost.validateBindingValue(NSNumber(value: -9_007_199_254_740_992)))
        XCTAssertThrowsError(try AmeHost.validateBindingValue(NSNumber(value: Int64.min)))
        XCTAssertThrowsError(try AmeHost.validateBindingValue(NSNumber(value: UInt64.max)))
        XCTAssertThrowsError(try AmeHost.validateBindingValue(NSNumber(value: Double.infinity)))
        XCTAssertThrowsError(try AmeHost.validateBindingValue(NSNumber(value: Double.nan)))

        var shallow: Any = 1
        for _ in 0..<128 { shallow = [shallow] }
        XCTAssertNoThrow(try AmeHost.validateBindingValue(shallow))
        var deep: Any = 1
        for _ in 0..<130 { deep = [deep] }
        XCTAssertThrowsError(try AmeHost.validateBindingValue(deep))
    }
}

final class LiveActivityAdapterTests: XCTestCase {
    func testEnvelopeDecodesCanonicalPayload() throws {
        let envelope = try LiveActivityPayloadEnvelope.decode(
            #"{"activity_type":"Delivery","state":{"title":"Arriving","progress":0.5}}"#)
        XCTAssertEqual(envelope.activityType, "Delivery")
        if case .object(let state) = envelope.state {
            XCTAssertEqual(state["title"], .string("Arriving"))
            XCTAssertEqual(state["progress"], .number(0.5))
        } else {
            XCTFail("state must decode as an object")
        }
    }

    func testEnvelopeRejectsInvalidPayloads() {
        XCTAssertThrowsError(try LiveActivityPayloadEnvelope.decode(#"{"activity_type":"","state":{}}"#))
        XCTAssertThrowsError(try LiveActivityPayloadEnvelope.decode("not json"))
        XCTAssertThrowsError(try LiveActivityPayloadEnvelope.decode(#"{"state":{}}"#))
    }
}
