# Mobile smoke-test checklist (Android and iOS)

Most mobile checks in CI are host-side: `cargo check` for
`aarch64-linux-android` and `aarch64-apple-ios`, unit tests for the
platform-wired contracts, and the starter build gates. Those do not exercise a
real IME, safe-area inset, or activity-result round trip. Use this checklist
before claiming release readiness for an Android or iOS build (#2567).

## Android (device or emulator)

Prerequisites: Android Studio with SDK Platform 36 and NDK
28.2.13676358, the Rust Android targets, `cargo-ndk`, and Gboard with a
Japanese layout installed on the device/emulator.

Build and install the starter:

```sh
cd examples/android_native_activity
./gradlew :app:installDebug
```

Run with the IME trace enabled to see the runtime's view of the keyboard:

```sh
adb shell am start -n dev.ameui.starter/.MainActivity
adb logcat -s AmeUI:V | grep -E 'AME_DEBUG_IME|AME_IME_ALLOW'
```

| Check | Steps | Pass condition |
| --- | --- | --- |
| Soft keyboard show/hide | Tap a `TextField`, then tap outside it. | Keyboard appears on focus and dismisses on blur; the focused field stays above the keyboard (`soft_keyboard_inset` matches `WindowInsets.Type.ime()`). |
| CJK composition | With Gboard Japanese, type `にほん` without committing. | The overlay forwards `setComposingText`; the composing text is underlined in the field and `AME_DEBUG_IME` shows `preedit` with the same text. |
| CJK commit | Tap a candidate (or space). | `commitText` replaces the preedit once; exactly one `commit` event carries `日本`. |
| Composition cancel | Clear the composition (backspace or tap the candidate bar's cancel). | The preedit disappears; no stray text is committed. |
| Backspace | Press the soft-keyboard delete key. | Deletes one character at the caret, or the pending preedit first. |
| Selection / cursor sync | Move the caret in a multi-line field. | The keyboard stays visible and the caret area follows the caret. |
| Rotation & safe-area insets | Rotate the device with a bottom sheet open. | Layout reflows, the sheet clears the navigation-bar/display-cutout insets, and no double inset appears. |
| File picker round trip | Open a `NativeFileDialog` and pick a file, then cancel one. | The chosen path arrives in the app; cancel reports no file; the app does not lose focus or IME state. |
| Background & resume | Press Home, then return to the app. | The app resumes without a black frame, the window is still mapped, and text focus/IME state is restored or cleanly cleared. |

Record the device model, Android version, keyboard (e.g. "Gboard 14,
Japanese"), and the `AME_DEBUG_IME` excerpt with any failure.

## iOS (simulator, then device)

Prerequisites: Xcode with an iOS SDK, the Rust iOS targets, and a simulator
runtime (check with `xcrun simctl list devices available`).

Build the static library and run the starter in the simulator (see
[`docs/ios.md`](ios.md) for the Xcode wiring):

```sh
cargo build --manifest-path examples/ios_app/rust/Cargo.toml \
  --target aarch64-apple-ios-sim --release
```

| Check | Steps | Pass condition |
| --- | --- | --- |
| Soft keyboard show/hide | Tap a `TextField`, then dismiss the keyboard. | Keyboard appears and the field stays above it (Ame feeds the keyboard frame into the bottom inset). |
| CJK composition | Switch to the Japanese kana keyboard and type `にほん`. | Preedit appears in the field; commit replaces it once with `日本`. |
| Composition cancel | Delete the composition or tap the dismiss key. | Preedit clears with no stray commit. |
| Status bar handling | Rotate and toggle the status bar via `AmeRootViewController`. | The status bar style/hidden state follows the host controller (`UIViewControllerBasedStatusBarAppearance = YES`). |
| Scene lifecycle | Background the app and return; also swipe it away. | `ame_ios_set_scene_phase` reports background/foreground transitions; rendering pauses in the background. |
| Safe areas | Rotate a notched simulator device. | Content clears the notch/Dynamic Island and home indicator without double insets. |
| Background task lease | Start a background task through the starter bridge and return to the app. | `UIApplication.beginBackgroundTask` is accepted and the lease ends cleanly (no "background task expired" crash). |
| Permissions | Request camera/photos/location from the bridge. | The system prompt appears once; the answer is reported back via `ame_ios_set_permission_status`. |
| VoiceOver announce | Enable VoiceOver (simulator: Accessibility Inspector) and trigger `announce`. | The announcement is spoken. |

Note that CI's `mobile-cross-check` job only verifies that the library
compiles for both targets and that `xcrun simctl list devices available`
succeeds; it does not boot a simulator or device. The
`android-emulator-smoke` job (`scripts/android_emulator_smoke.sh`) covers the
equivalent runtime check for Android: it builds the starter APK, boots a
headless emulator, launches `MainActivity`, and fails when the process crashes
or the activity never reaches the foreground. For iOS,
`ios-simulator-smoke` (`scripts/ios_simulator_smoke.sh`) builds the starter
static library for `aarch64-apple-ios-sim`, compiles a minimal Swift host
(`examples/ios_app/swift/AmeSmokeApp.swift`) into a simulator app bundle, boots
a simulator, launches `dev.ameui.starter`, and fails when the process crashes,
returns from the Ame runtime early, or stops heartbeating. It only runs on
macOS runners with Xcode installed. Record simulator/device runs in the
release notes with the simulator/device model and iOS version.
