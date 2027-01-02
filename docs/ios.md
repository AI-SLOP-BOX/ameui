# iOS host integration

Ame UI targets iOS through winit's iOS backend and renders with wgpu's Metal
backend. The same `App` implementation and view tree that run on desktop and
Android drive the iOS window; input arrives as the shared touch-to-pointer
stream plus native gesture recognizers.

## Swift host adapter

A small, dependency-free Swift package is available in `swift/` — a JSON
Lines client for the native Ame runtime (see `AmeHost.protocolVersion` /
`AmeHost.treeVersion` for the pinned wire versions). It mirrors the Go, Java,
JavaScript, and Kotlin adapters: ready
handshake validation, `sendTree`/`sendTheme` (optional v10 `#RRGGBB` accent)/
`sendBinding`/`sendAsset`/`failAsset`, bounded assets, and
`AmeHostTestHelper` for self-tests. Build
and run its tests with `swift test`. See [`swift/README.md`](../swift/README.md).

## Building

Prerequisites: Xcode with an iOS SDK, and the Rust toolchain targets:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
```

The Ame library already publishes the crate types an iOS app needs:

- `staticlib` — link `libame_ui.a` from an Xcode app target.
- `cdylib` — for tooling that loads the library dynamically.
- `rlib` — for a Rust binary shipped inside the bundle.

A static library has no `main`; export a C-ABI entry point with
`#[unsafe(no_mangle)] pub extern "C"` and call it from Swift. The call must run
on the main thread, where winit binds the `UIApplication` lifecycle:

```rust,ignore
#[unsafe(no_mangle)]
pub extern "C" fn ame_ios_main() -> i32 {
    std::panic::catch_unwind(|| {
        let program = ame_ui::lang::compile("embedded.ame", include_str!("embedded.ame"))
            .expect("embedded Ame program should compile");
        program.run().expect("Ame iOS runtime failed");
    })
    .map(|_| 0)
    .unwrap_or(1)
}
```

```swift
@_silgen_name("ame_ios_main")
private func ameLaunch(_: Void) -> Int32

@main
struct AmeApp: App {
    var body: some Scene {
        WindowGroup {
            AmeHostView().onAppear { _ = ameLaunch(()) }
        }
    }
}
```

[`examples/ios_app/rust/src/lib.rs`](../examples/ios_app/rust/src/lib.rs) shows
the full starter entry plus the C ABI (`ame_ios_set_scene_phase`,
`ame_ios_set_permission_status`, and the Swift-provided
`ame_ios_request_permission`) that the reference Swift bridge in
[`examples/ios_app/swift`](../examples/ios_app/swift) implements. Background
task leases and VoiceOver announcements are handled directly by the Rust
runtime via `objc2`, so they no longer require Swift `@_cdecl` stubs.

`amec new --ios` now scaffolds `ios/AmeHostBridge.swift` alongside the Rust
crate. The Swift package in [`swift/`](../swift) also exposes an `AmeMobile`
library product for the iOS-only reference adapters under `swift/Mobile/`.

### Minimal Xcode wiring

1. Create an iOS app target. Add `examples/ios_app/swift/AmeHostBridge.swift`
   (and optionally `AmeOptionalStarters.swift`) to the target, plus a copied
   `rust/Cargo.toml` from `Cargo.toml.template`.
2. Add a Run Script build phase that builds the static library for the target
   architecture:
   `cargo build --manifest-path "$SRCROOT/rust/Cargo.toml" --target aarch64-apple-ios --release`
   and link the produced `libame_ios_starter.a` (plus `libame_ui.a`'s
   transitive frameworks: `Metal`, `UIKit`, `CoreVideo`, `QuartzCore`).
3. Add `Info.plist` keys:
   - `UILaunchScreen` — a launch screen dictionary (required by iOS 14+).
   - `UIApplicationSceneManifest` with `AmeSceneDelegate` as the scene
     delegate so `UIScene` phase changes reach `ame_ios_set_scene_phase`.
   - `UIViewControllerBasedStatusBarAppearance` = `YES`, with
     `AmeRootViewController` as the window's root view controller and its
     `preferredStatusBarStyle` / `prefersStatusBarHidden` driving the bar.
   - `NSCameraUsageDescription`, `NSMicrophoneUsageDescription`,
     `NSPhotoLibraryUsageDescription`, `NSLocationWhenInUseUsageDescription`
     for any permission the app requests.
4. In the app's Swift entry (`@main` `App` or `AppDelegate`), call
   `AmeHostBridge.shared.runStarter()` on the main thread once the window
   exists.

The recommended project scaffolding is [`cargo-mobile2`](https://github.com/taiki-e/cargo-mobile2)
(`cargo mobile init` with the `ios` platform), which generates the Xcode
project, Info.plist, and build phases that invoke cargo per architecture.
A manual Xcode setup works too: add a build phase running
`cargo build --target aarch64-apple-ios --release`, link the produced
`libame_ui.a`, and link the `Metal`, `MetalKit`-free core frameworks
(`UIKit` is pulled in by the SDK automatically). The app must declare a
launch screen (`UILaunchScreen`) and request the portrait/landscape
orientations it supports.

[`examples/ios_app`](../examples/ios_app) is a minimal iOS starter mirroring
the Android NativeActivity example. It embeds an Ame program, registers the
`register_host_*` hooks an iOS app typically needs (scene lifecycle, splash
screen, permissions), and documents
how Ame already handles safe areas and the software keyboard inset. The
dependency-free Swift reference bridge in
[`examples/ios_app/swift/AmeHostBridge.swift`](../examples/ios_app/swift/AmeHostBridge.swift)
implements the UIKit side (scene phases, status bar, and `AVCaptureDevice` /
`PHPhotoLibrary` / `CLLocationManager` / `UNUserNotificationCenter`
permissions); `AmeOptionalStarters.swift` carries
minimal StoreKit, CoreBluetooth, CoreLocation, and AuthenticationServices
references for the optional contracts. Type-check both files against the iOS
simulator SDK with:

```sh
swiftc -typecheck -sdk "$(xcrun --sdk iphonesimulator --show-sdk-path)" \
  -target arm64-apple-ios17.0-simulator examples/ios_app/swift/*.swift
```

## Input contract

- Touches are delivered through the same `Touch` → pointer pipeline as
  Android: the first finger drives the widget pointer path (taps, scrolling,
  text selection).
- Native gesture recognizers are enabled at window creation
  (`recognize_pinch_gesture`, `recognize_rotation_gesture`, `recognize_pan_gesture`).
  They surface as `AmeEvent::Pinch` / `AmeEvent::Rotate` / `AmeEvent::Pan`
  in `App::on_event` once the canvas dispatch layer has declined them, and
  they are delivered to canvases through `App::on_canvas_gesture` at the
  last touch position.
- Scroll-wheel style deltas do not exist on iOS; a canvas that wants to pan
  consumes the pointer Down (pointer capture) and treats subsequent `Moved`
  events as pan input.
- The software keyboard reaches apps through the standard IME events;
  text fields work as on desktop.
- `CanvasPointerEvent::click_count` reports double taps (two quick taps
  within the shared 500ms/2px cadence).

## Platform gaps (current)

- **Safe areas:** automatically detected. Ame reads the key window's
  `safeAreaInsets` each frame (notch/Dynamic Island and home indicator) and
  adds them to the host's `App::viewport_insets()` — hosts must NOT include
  the safe area in their own insets on iOS.
- **Software keyboard:** Ame installs a `UIKeyboardWillChangeFrameNotification`
  observer on the main thread and feeds the frame overlap into the bottom
  viewport inset (taking the larger of the keyboard and home-indicator bands).
  Hosts can still override it via `set_soft_keyboard_inset`.
- **Clipboard:** backed by `UIPasteboard`. Text round-trips; images encode
  to PNG under the `public.png` UTI. Requires main-thread access, which the
  event loop guarantees.
- **Native file dialogs:** `NativeFileDialog` returns `None` on iOS. Hosts
  must bridge `UIDocumentPickerViewController` themselves.
- **Native menus / system tray:** desktop-only; calls are inert on iOS.
- **Message dialogs:** `NativeMessageDialog::show` returns `false` on iOS.

## Verification status

CI cross-checks that the library compiles for `aarch64-apple-ios` (the same
gate Android gets) in the `mobile-cross-check` job on a GitHub-hosted
`macos-latest` runner, and judges host readiness with
`xcrun simctl list devices available`. That only verifies the iOS target and
Xcode tooling; it does not boot a simulator or device. Device and simulator
runs, Metal frame capture, and UIKit lifecycle behavior still need on-device
verification before claiming release readiness.

## Native mobile framework adapters

The platform modules in `src/platform/` link iOS frameworks directly for
capabilities that have no host bridge:

- `device_sensors.rs` (`#2599`): `CoreMotion` (`CMMotionManager`) for
  accelerometer, gyroscope, and magnetometer. `AmbientLight` reports
  `SensorError::Unsupported` because iOS exposes no public lux API. Pause on
  background and resume on foreground through `SensorSubscriptionManager`.
- `speech_recognition.rs` (`#2600`): `SFSpeechRecognizer` + `AVAudioEngine`
  streaming (`PartialTranscript` / `FinalTranscript` / `Error`). Add
  `NSSpeechRecognitionUsageDescription` and `NSMicrophoneUsageDescription` to
  `Info.plist`.
- `in_app_review.rs` (`#2601`): `StoreKit` `SKStoreReviewController` on the
  main thread (`requestReviewInScene:` on iOS 14+, `requestReview` fallback).
- `billing.rs` / `in_app_purchase.rs` (`#2602`): Swift reference adapter in
  `swift/Adapters/AmeStoreKitBilling.swift` using StoreKit 2 (`Product.products(for:)`,
  `product.purchase()`, `Transaction.currentEntitlements`, `transaction.finish()`).
  Verify transactions server-side before `confirm_pending(transaction_id:)`.
- `webauthn.rs` (`#2603`): Swift reference adapter in
  `swift/Adapters/AmePasskeys.swift` using `ASAuthorizationController` and
  `ASAuthorizationPlatformPublicKeyCredentialProvider` (iOS 16+). Requires the
  Associated Domains entitlement `webcredentials:<rp_id>`.
- `video_player.rs` (`#2604`): Swift reference adapter in
  `swift/Adapters/AmeVideoPlayer.swift` using `AVPlayer` / `AVPlayerLayer`
  with HLS (`.m3u8`), MP4, audio/subtitle media selection groups, and a
  `VideoSurfaceHandle` overlay rect for PiP layout.

See `swift/Adapters/` for the full Swift reference host adapters.
