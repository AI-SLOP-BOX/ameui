# Ame host SDK for Swift

A small, dependency-free Swift package — a JSON Lines client for the native
Ame runtime. Mirror of the Go, Java, JavaScript, and Kotlin adapters:

- Ready handshake validation (`protocol_version` / `tree_version`)
- `AmeHost.start(command:initialTree:)` / `AmeHost.startProgram(command:)`
- `sendTree` / `sendTheme` / `sendBinding`
- `sendAsset` / `failAsset` with bounded assets and a MIME allowlist
- `AmeHostTestHelper` as a test process for self-tests
- `AmeMobile` library product exposing the iOS reference adapters under
  `swift/Mobile/` (audio route observation, background task coordinator,
  barcode scanning, home widget bridge, Now Playing, PiP controller, push
  notifications, share extension handoff, and splash screen) so apps can add
  the package instead of copying Swift files

## Usage

```swift
let host = try AmeHost.startProgram(
    command: ["./json_host", "--program", "deck.ame", "--headless"])
let frame = try host.next()
try host.sendBinding(name: "query", value: "東京")
try host.sendTheme("dark")
try host.sendTheme("dark", accent: "#E98245") // optional host protocol v10 brand colour
try? host.close()
```

Build and run the tests:

```sh
swift build
swift test
```

The C ABI in `include/ame_ui.h` is also directly callable from Swift through
a module map; the JSON Lines protocol is the recommended cross-language path
for hosts that own their own event loop. See [`docs/ios.md`](../docs/ios.md)
for the iOS embedding story.
