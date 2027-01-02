# iOS starter

Minimal starting point for an Ame UI app on iOS, mirroring
[`examples/android_native_activity`](../android_native_activity). Ame UI drives
the iOS window through winit's UIKit backend and renders with wgpu's Metal
backend, so the same `App` / Ame program runs on desktop, Android, and iOS.

## Files

- `ame.toml` + `rust/src/main.ame` — the embedded Ame program.
- `rust/src/lib.rs` — registers the host adapters and exports the C entry
  point `ame_ios_main()` that the Xcode app target calls from Swift.
- `rust/Cargo.toml.template` — crate manifest kept as a template because the
  Ame UI crate excludes nested package roots when published. Copy it to
  `rust/Cargo.toml` before building (just like the Android starter).
- `swift/AmeHostBridge.swift` — reference Swift bridge implementing the UIKit
  side of the starter's C ABI: `UIScene` phases, status bar appearance,
  runtime permissions, `UIApplication.beginBackgroundTask`, and VoiceOver
  announcements.
- `swift/AmeOptionalStarters.swift` — minimal StoreKit, CoreBluetooth,
  CoreLocation, and AuthenticationServices references for the optional
  contracts.

## Build and run

Prerequisites: Xcode with an iOS SDK and the Rust targets:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
```

Copy `rust/Cargo.toml.template` to `rust/Cargo.toml` (the path dependency
points at `../../..`, i.e. this repository; switch it to a published `ame-ui`
version before moving the project elsewhere), then build a static library:

```sh
cargo build --manifest-path rust/Cargo.toml --target aarch64-apple-ios --release
```

Link the produced `libame_ios_starter.a` from an Xcode app target (or scaffold
the project with [`cargo-mobile2`](https://github.com/taiki-e/cargo-mobile2)
`cargo mobile init` and point its Rust library at this crate). Declare a launch
screen (`UILaunchScreen`) and the supported orientations in `Info.plist`. See
[`docs/ios.md`](../../docs/ios.md) for the full host integration notes and the
minimal Xcode wiring steps.

## Entry point

The crate is a `staticlib`, so it has no `main`. Call the exported C entry
point from Swift once the window exists:

```swift
@_silgen_name("ame_ios_main")
private func ameIosMain() -> Int32

let status = AmeHostBridge.shared.runStarter() // returns 0 on success
```

Add `swift/AmeHostBridge.swift` to the target so the Swift half of the ABI
(`ame_ios_request_permission`) is present, and wire `AmeSceneDelegate` /
`AmeRootViewController` as described in
[`docs/ios.md`](../../docs/ios.md). Background task leases and VoiceOver
announcements are implemented directly in Rust (objc2), so they do not need
Swift host stubs.

## Safe area and keyboard inset

Ame UI already tracks both on iOS, so the host must not manage them itself:

- **Safe areas** — the key window's `safeAreaInsets` is read every frame and
  added to `App::viewport_insets()`. Do not include the safe area in the host's
  own insets.
- **Software keyboard** — Ame installs a
  `UIKeyboardWillChangeFrameNotification` observer on the main thread and feeds
  the frame overlap into the bottom viewport inset (taking the larger of the
  keyboard and home-indicator bands). Hosts can still override it via
  `set_soft_keyboard_inset`.

## Host hook wiring

Mobile capability contracts follow the process-wide `register_host_*` pattern
documented in
[`docs/platform-native-backends.md`](../../docs/platform-native-backends.md).
`rust/src/lib.rs` registers placeholder adapters for the hooks an iOS app
usually needs at startup and shows the exact call sequence:

| Capability | Hook | iOS shim target |
| --- | --- | --- |
| Scene lifecycle | `register_host_scene_lifecycle_backend` | `UISceneDelegate` phase callbacks |
| Splash screen | `register_host_splash_screen_backend` | Launch storyboard splash view |
| Runtime permissions | `register_host_permission_backend` | `AVCaptureDevice` / `PHPhotoLibrary` / `CLLocationManager` / `UNUserNotificationCenter` |
| Background tasks | `register_host_background_task_backend` | Native Rust `objc2` (`UIApplication.beginBackgroundTask`) |
| VoiceOver | `register_host_talkback_bridge` | Native Rust `objc2` (`UIAccessibility.post(.announcement)`) |

`rust/src/lib.rs` already forwards these hooks to the Swift reference bridge
through the C ABI described above; replace the placeholder splash adapter with
your launch storyboard handling. Other Tier 3 contracts
— `register_host_webauthn_backend`, `register_host_picture_in_picture_backend`,
`register_host_display_capture_backend`, `register_host_gamepad_nav_backend` —
use the same `Some(Arc::new(adapter))` / `None` registration shape.

## Device permission Info.plist keys

Add the usage descriptions for the mobile device APIs your app uses:

- `NSCameraUsageDescription` — camera preview and photo capture.
- `NSMicrophoneUsageDescription` — microphone recording.
- `NSPhotoLibraryUsageDescription` — media picker and photo library access.
- `NSLocationWhenInUseUsageDescription` — geolocation while the app is active.
- `NSBluetoothAlwaysUsageDescription` — BLE scanning.

Android apps declare the matching permissions in `AndroidManifest.xml`
(`CAMERA`, `RECORD_AUDIO`, `ACCESS_FINE_LOCATION`, `ACCESS_COARSE_LOCATION`,
`POST_NOTIFICATIONS`, `BLUETOOTH_SCAN`, `BLUETOOTH_CONNECT`,
`READ_MEDIA_IMAGES`).
