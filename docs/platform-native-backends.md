# Platform native backends

## Mobile native backends (#2587–#2592)

- **Battery status (`battery_status.rs`)**: iOS reads `UIDevice.batteryLevel`
  / `batteryState` on the main thread; Android queries `BatteryManager`
  (`getIntProperty(BATTERY_PROPERTY_CAPACITY)` and `isCharging()`) via JNI.
  Pending Java exceptions are cleared and unavailable platforms return `None`.
- **Screen brightness (`screen_brightness.rs`)**: iOS reads/writes
  `UIScreen.mainScreen.brightness`; Android reads/writes
  `WindowManager.LayoutParams.screenBrightness` (`< 0` means system default
  and maps to `None`). Both clamp to `0.0..=1.0`.
- **Screen reader (`screen_reader_state.rs`)**: `NativeScreenReaderBackend`
  queries `UIAccessibilityIsVoiceOverRunning` on iOS and
  `AccessibilityManager` (`isEnabled && isTouchExplorationEnabled`) on Android.
  `is_native_screen_reader_active()` is the convenience helper.
- **App badge (`app_badge.rs`)**: iOS uses
  `UNUserNotificationCenter.setBadgeCount:` on iOS 16+ with a
  `UIApplication.setApplicationIconBadgeNumber:` fallback; the app must be
  granted badge authorization for the badge to display.
- **Text-to-speech (`text_to_speech.rs`)**: `NativeTextToSpeechBackend` uses
  `AVSpeechSynthesizer` on iOS (main-thread guarded) and
  `android.speech.tts.TextToSpeech` via JNI on Android.
- **Biometrics (`biometric.rs`)**: iOS `LAContext` implements both capability
  and authentication; Android queries `BiometricManager` capability natively,
  while prompting still requires a host adapter registered via
  `register_host_biometric_backend` (Java callback requirement).

This document summarizes the native/default backends wired for the platform
lifecycle and window contracts, including the limitations that are reported
honestly to callers instead of being silently no-op.

## Idle time (`idle_time.rs`)

| Platform | Backend | Notes |
| --- | --- | --- |
| macOS | `CGEventSourceSecondsSinceLastEventType` (combined session state) | Returns system-wide idle seconds; negative/non-finite values normalize to `None`. |
| Windows | `GetLastInputInfo` + `GetTickCount` | Handles tick wraparound with `wrapping_sub`. |
| Linux | `xprintidle` when `DISPLAY` is set | Wayland/compositor idle protocols must be host-wired. Returns `None` when unavailable. |
| Other | `None` | Use `system_idle_duration_with` with a host backend. |

Durations are normalized with `idle_duration_from_secs_f64` (rejects negative
and non-finite inputs, caps at one year).

## Screen capture state (`screen_capture_state.rs`)

- iOS queries `UIScreen.isCaptured` on the main thread.
- Mobile hosts report Android 15 `ScreenCaptureCallback` / iOS notifications
  through `report_screen_capture_state`; the native backend consumes the latest
  value.
- macOS, Windows, and Linux return privacy-safe `Unknown` because those
  platforms do not expose a supported public capture-state query to sandboxed
  apps.
- `ScreenCaptureTracker` and `ScreenCaptureNotifier` emit change events only on
  actual state transitions.

## Content protection (`content_protection.rs`)

- macOS sets `NSWindow.sharingType` to `NSWindowSharingNone` on the key/main
  window and restores `NSWindowSharingReadOnly` when cleared.
- Windows calls `SetWindowDisplayAffinity` with
  `WDA_EXCLUDEFROMCAPTURE` / `WDA_NONE`.
- Linux and mobile return an explicit error because no portable, reliable
  public API is available. `ContentProtectionTracker::clear_on_close` releases
  protection when a window closes.

## Live Activities (`live_activity.rs`)

ActivityKit is Swift-only, so the runtime exposes a host-wired bridge:

- Swift hosts register an `ActivityKitBridge` implementation with
  `register_live_activity_bridge`; payloads are validated and encoded by
  `LiveActivityPayload::encode` (`activity_type` + JSON state).
- `LiveActivityManager` enforces one active activity, updates, TTL-based
  expiration (`Expired`), and end cleanup.
- With no registered bridge (or `None`, for example when Live Activities are
  disabled in Settings), calls return `LiveActivityError::Unsupported`.

**Swift reference adapter**: `swift/Sources/AmeHost/LiveActivityAdapter.swift`
wraps `Activity.request`, `Activity.update`, and `Activity.end` behind
`LiveActivityAdapter` / `AnyLiveActivityAdapter`. It ships the
`AmeLiveActivityAttributes` template for Dynamic Island and Lock Screen
widgets (with optional `title`/`subtitle`/`progress` state fields and an
opaque `stateJSON`), decodes the canonical `LiveActivityPayload::encode()`
envelope (`schemas/live-activity-payload.v1.schema.json`), and returns
`unsupported` on iOS < 16.1, when `ActivityAuthorizationInfo` reports
activities disabled, or when the `NSSupportsLiveActivities` Info.plist key is
missing.

**Simulator verification**: in Xcode, run an iOS 16.1+ simulator with Live
Activities enabled, have the Swift shim register the bridge, start an activity
from the runtime, update it, wait past the TTL to observe expiry, then end it
and confirm the Dynamic Island / Lock Screen entry disappears.

## Mobile host-wired contracts (`biometric.rs`, `barcode_scanner.rs`, `home_widget.rs`, `camera.rs`, `video_player.rs`)

These Tier 3 capability contracts follow the same process-wide host
registration pattern as `live_activity.rs` and `haptics.rs`. Hosts (Swift or
Kotlin shims) register an adapter once at app startup; each contract's
`Native*` backend forwards to it and returns an explicit `Unsupported`
(or `Unavailable` for biometrics) when no adapter is registered. All five
traits require `Send + Sync` so the registered adapter can be shared behind
`Arc` from the `OnceLock` slot.

| Module | Contract | Registration hook | Native backend | Unregistered fallback |
| --- | --- | --- | --- | --- |
| `biometric.rs` | `BiometricBackend` | `register_host_biometric_backend` | `NativeBiometricBackend` | `BiometricCapability::Unavailable` / `BiometricOutcome::Unavailable` |
| `barcode_scanner.rs` | `BarcodeScannerBackend` | `register_host_barcode_scanner_backend` | `NativeBarcodeScannerBackend` | `BarcodeScannerError::Unsupported` / `None` |
| `home_widget.rs` | `HomeWidgetBridge` | `register_host_home_widget_bridge` | `NativeHomeWidgetBridge` | `HomeWidgetError::Unsupported` |
| `camera.rs` | `CameraBackend` | `register_host_camera_backend` | `NativeCameraBackend` | `CameraError::Unsupported` / `CameraState::Stopped` |
| `video_player.rs` | `VideoPlayerBackend` | `register_host_video_player_backend` | `NativeVideoPlayerBackend` | `VideoError::Unsupported` |

Each registration hook accepts `Option<Arc<dyn ...>>`; registering `None`
clears the host adapter and restores the explicit `Unsupported` fallback.

## Remaining Tier 3 host-wired contracts (`permissions.rs`, `background_task.rs`, `splash_screen.rs`, `android_talkback.rs`, `ios_scene_lifecycle.rs`, `webauthn.rs`, `picture_in_picture.rs`, `display_capture.rs`, `gamepad_nav.rs`)

The remaining Tier 3 modules follow the same process-wide `register_host_*`
pattern. Every trait now requires `Send + Sync`, each module exposes a
`Native*` forwarding backend, and the no-argument helpers
(`hold_splash_screen` / `hide_splash_screen`, `current_scene_phase`) go
through the native backend.

| Module | Contract | Registration hook | Native backend | Unregistered fallback |
| --- | --- | --- | --- | --- |
| `permissions.rs` | `PermissionBackend` | `register_host_permission_backend` | `NativePermissionBackend` | `NotDetermined` / `Denied` |
| `background_task.rs` | `BackgroundTaskBackend` | `register_host_background_task_backend` | `NativeBackgroundTaskBackend` | explicit error from `begin_task` / `end_task` |
| `splash_screen.rs` | `SplashScreenBackend` | `register_host_splash_screen_backend` | `NativeSplashScreenBackend` | no-op |
| `android_talkback.rs` | `TalkBackBridge` | `register_host_talkback_bridge` | `NativeTalkBackBridge` | `false` / `0` |
| `ios_scene_lifecycle.rs` | `SceneLifecycleBackend` | `register_host_scene_lifecycle_backend` | `NativeSceneLifecycleBackend` | `ScenePhase::DidBecomeActive` |
| `webauthn.rs` | `WebAuthnBackend` | `register_host_webauthn_backend` | `NativeWebAuthnBackend` | `PasskeyError::Unsupported` |
| `picture_in_picture.rs` | `PictureInPictureBackend` | `register_host_picture_in_picture_backend` | `NativePictureInPictureBackend` | unsupported / `PipState::Inactive` |
| `display_capture.rs` | `DisplayCaptureBackend` | `register_host_display_capture_backend` | `NativeDisplayCaptureBackend` | `CaptureError::Unsupported` |
| `gamepad_nav.rs` | `GamepadNavBackend` | `register_host_gamepad_nav_backend` | `NativeGamepadNavBackend` | `None` |

`GamepadNavBackend::poll_command` now takes `&self` so the adapter can live
behind the shared `Arc` slot; `GamepadNavQueue` uses an internal mutex for its
command buffer. Each hook accepts `Option<Arc<dyn ...>>`; registering `None`
clears the adapter and restores the fallback above.

## Android text-input overlay (`android_ime.rs`)

`android-native-activity` has no `InputConnection` for the soft keyboard, so
`android_ime.rs` bridges a host overlay view into the runtime instead of
migrating to GameActivity:

- Runtime to overlay: `report_platform_ime_allowed` and
  `report_platform_ime_cursor_area` mirror the focused field's IME demand into
  the `AndroidImeBridge` registered with `register_host_android_ime_bridge`.
- Overlay to runtime: `push_android_ime_event` replays `Enabled`, `Disabled`,
  `Preedit`, `Commit`, and `Backspace` through the event listener installed by
  the event loop, reusing the desktop IME pipeline.
- `ime_utf16_range_to_utf8` converts Android's UTF-16 composition cursors to the
  UTF-8 byte ranges Ame's preedit state expects.

The reference Kotlin overlay is in the Android starter
(`AmeImeOverlay.kt`); the smoke checklist is `docs/mobile-smoke-tests.md`.
With no bridge registered the module is inert and the unregistered behavior is
unchanged.

## State restoration (`state_restoration.rs`)

- Desktop apps configure `FileStateRestorationBackend` through
  `AMEUI_STATE_RESTORATION_PATH` or construct it directly; writes are atomic
  via a temporary sibling file.
- `load_restoration_state_checked_with` validates the size limit on restore and
  surfaces corruption errors instead of returning partial state.
- Mobile hosts wire lifecycle save/restore into the same
  `StateRestorationBackend` contract.
- **Platform smoke**: terminate and relaunch the app after saving state, then
  confirm `load_restoration_state_checked_with` returns the same bytes.

## Multi-monitor DPI and display validation (`fractional_scale.rs`)

- Pure helpers convert between logical/physical sizes and Wayland `1/120`
  scales; invalid scales sanitize to `1.0`.
- `MonitorScaleTracker` tracks per-monitor scales, emits `Entered`, `Left`, and
  `ScaleChanged` events for mixed 1x/2x setups, and bumps both
  `layout_generation` and `text_raster_generation` so layout and text raster
  caches are invalidated on monitor moves or runtime scale changes.
- Platform limitation: hosts must feed winit display events into the tracker;
  macOS/Windows/Wayland do not share identical scale-change timing, and a
  window spanning monitors uses the active monitor's scale for backing buffers.

## Auto-update (`auto_update.rs`)

- `UpdateManifest::from_json` parses release metadata; `UpdateController` drives
  check → download (with progress) → signature verification → install →
  restart/failure states.
- `UpdateInstaller` and `AutoUpdateBackend` are host contracts; use
  `HostAutoUpdateBackend` for explicit wiring. Unsupported platforms keep the
  no-op backend until an adapter is supplied.
- `UpdateDownloadProgress::fraction` clamps to `0.0..=1.0` and returns `None`
  when the total size is unknown.

## Window opacity, cursor hit-test, attention (`window_opacity.rs`, `cursor_hittest.rs`, `user_attention.rs`)

- macOS: `NSWindow.alphaValue`, `NSWindow.ignoresMouseEvents`, and
  `NSApplication.requestUserAttention` / `cancelUserAttentionRequest`.
- Windows: `SetLayeredWindowAttributes`, `WS_EX_TRANSPARENT | WS_EX_LAYERED`,
  and `FlashWindowEx`. Cursor hit-test updates clear `LastError` before
  `GetWindowLongPtrW` / `SetWindowLongPtrW` and check it afterwards, so a
  legitimate zero previous style is not treated as failure and a failed
  disable-click-through call is reported just like a failed enable.
- Linux: returns `Unsupported` for these effects (compositor/input-shape
  integration belongs to the host windowing adapter).
- Native backends accept `NativeWindowTarget::Main` or a raw platform handle;
  null handles and non-finite/out-of-range opacity are rejected. Each tracker
  has `clear_on_close` to restore OS state when a window closes.

## OS-level pointer capture (`pointer_capture.rs`)

- macOS installs a global `NSEvent` monitor. `start` rejects off-main-thread
  calls with `PointerCaptureError::Failed` instead of touching AppKit, and
  `release` only calls `removeMonitor` on the main thread; an off-thread
  release deactivates and clears queued samples, leaving the token for the next
  main-thread `start` or backend drop to reclaim.
- macOS buffers at most `MAX_PENDING_POINTER_SAMPLES` (256) samples between
  `poll` calls, dropping the oldest so a stalled consumer cannot grow memory
  without bound.
- Windows uses `SetCapture` / `ReleaseCapture` with `GetCursorPos` and
  `GetAsyncKeyState` polling.
- Linux/X11/Wayland, mobile, and wasm return `PointerCaptureError::Unsupported`.

## Haptics and gamepad navigation (`haptics.rs`, `gamepad_nav.rs`)

- iOS uses `UIImpactFeedbackGenerator`, `UINotificationFeedbackGenerator`, and
  `UISelectionFeedbackGenerator`; macOS uses `NSHapticFeedbackManager`.
- Android and other hosts can register a haptic handler through
  `register_host_haptic_handler` (no-op when absent).
- `GamepadNavQueue` maps button presses and dead-zoned analog sticks (with
  repeat throttling) into deterministic navigation commands for host adapters
  (evdev, XInput, Android/iOS controllers).

## Audio session, route, media controls, playback (`audio_session.rs`, `audio_route.rs`, `media_controls.rs`, `audio_media.rs`)

- iOS configures and activates `AVAudioSession`; desktop/Android forward audio
  focus to `register_host_audio_session_handler`, otherwise no-op.
- `AudioInterruptionTracker` handles begin/end interruptions and focus events.
- Routes are reported by hosts via `report_audio_output_route` and polled by
  `AudioRouteTracker::poll_native` (emitting change/noisy events).
- `MediaControlsController` applies remote play/pause/seek/next/previous
  commands to local state; `HostMediaControlsBackend` is the queue surfaced to
  native shims (MPRIS, SMTC, `MPNowPlayingInfoCenter`, `MediaSession`).
- `NativeAudioMediaBackend` plays files through the platform helper (`afplay`
  on macOS, `ffplay` elsewhere) and reports recording as unsupported until a
  host recorder hook is wired.

## Viewport safe-area and keyboard insets (`native_dialogs_and_safe_area.rs`, `keyboard_inset.rs`, `safe_area_events.rs`)

| Platform | Safe-area discovery | Soft-keyboard discovery |
| --- | --- | --- |
| iOS | `UIWindow.safeAreaInsets` on the key window each frame | `UIKeyboardWillChangeFrameNotification` observer installed at startup, converted from the keyboard end frame |
| Android | `AndroidApp.content_rect()` inset against the native window | `WindowInsets.Type.ime()` via JNI on API 30+; older APIs report hidden |
| macOS | `NSScreen.safeAreaInsets` on the main screen (0 on displays without a camera housing) | None (hardware keyboard); hosts can push overrides |
| Windows / Linux | Zero (no system safe area for standard windows) | None; hosts can push overrides |

`runtime_viewport_insets_for_window` composes host `App::viewport_insets`,
per-window safe-area overrides, and the soft keyboard so the keyboard replaces
the safe-area bottom band instead of stacking on it. Both render paths feed
the result into `WidgetRenderer::set_viewport_insets`, and inset changes wake
the event loop through `set_viewport_inset_wake_listener` so idle windows
re-layout immediately.

## System bars and orientation lock (`system_bars.rs`, `orientation_lock.rs`)

- iOS calls `UIApplication.setStatusBarHidden` / `setStatusBarStyle` and
  requests rotation through `UIWindowSceneGeometryPreferencesIOS`.
- Android forwards to host handlers registered via
  `register_host_system_bars_handler` / `register_host_orientation_handler`.
- Desktop returns an error for explicit styles/locks and accepts `Auto`.

## CLI-backed bridges and shared runner (`cli_runner.rs`, tracking #2418)

External CLI bridges run through `src/platform/cli_runner.rs`:
`CliCommand` applies `CREATE_NO_WINDOW` on Windows, bounds captured
stdout/stderr to `DEFAULT_MAX_OUTPUT_BYTES`, supports an optional timeout that
kills the child, inserts `--` before user-supplied positional values via
`push_positional_args`, and maps missing binaries / non-zero exits to the
structured `CliError` type. `powershell_command` and `osascript_command` own
the platform flag conventions (`-NoProfile -Sta -Command`, `-e`).

The following CLI-backed capabilities remain tracked for native API
replacements; follow-up PRs should reference #2418:

| Capability | Call sites | CLI tools | Native replacement target |
| --- | --- | --- | --- |
| Open/folder/save/multi file dialogs | `native_file_dialog_impl.rs`, `native_file_dialog_result.rs` | `osascript`, PowerShell WinForms, `zenity`, `kdialog` | `NSOpenPanel`/`NSSavePanel`, `IFileDialog`, `xdg-desktop-portal` |
| Message dialogs | `native_dialogs_and_safe_area.rs` | `osascript`, PowerShell WinForms, `zenity`, `kdialog` | `NSAlert`, `MessageBoxW`, `xdg-desktop-portal` |
| Color picker | `color_picker_dialog.rs` | `osascript`, PowerShell WinForms, `zenity`, `kdialog` | `NSColorPanel`, WinForms `ColorDialog`, `xdg-desktop-portal` |
| Media picker | `media_picker.rs` | `osascript`, PowerShell WinForms, `zenity`, `kdialog` | `NSOpenPanel`, `IFileDialog`, `xdg-desktop-portal` |
| Local notifications | `local_notification.rs` | `osascript`, PowerShell WinRT toast, `notify-send`, `dbus-send` | `UNUserNotificationCenter`, WinRT Toast, D-Bus notifications |
| PDF metadata/rasterization | `pdf_render.rs` | `pdfinfo`, `pdftoppm` | in-process PDF renderer |
| Printing | `print_dialog.rs` | `lp`, PowerShell print verb | `NSPrintOperation`, `ShellExecuteEx` print verb |
| Rich/primary clipboard | `rich_clipboard.rs`, `primary_selection.rs` | `wl-paste`, `xclip`, PowerShell | `NSPasteboard`, Win32 clipboard, Wayland/X11 selection APIs |
| Recent documents | `recent_docs.rs` | PowerShell | `SHAddToRecentDocs` |
| Taskbar progress | `taskbar_progress.rs` | `dbus-send`, PowerShell | `ITaskbarList3`, desktop launcher D-Bus |
| Audio playback | `audio_media.rs` | `afplay`, `ffplay` | `AVAudioPlayer`, host audio backend |
| Share sheet | `share_sheet.rs` | `osascript` (JXA) | `NSSharingServicePicker` |
| Idle time | `idle_time.rs` | `xprintidle` | `XScreenSaver`, ext-idle-notify |
| File drag | `file_drag.rs` | PowerShell | `DoDragDrop` |

## Native backend roadmap for Noop-only modules (#2448)

Status verified on `main` @ `86d6a0d8`: 71 files in `src/platform/` define a
`Noop*` type; 57 pair it with a native or host backend. The 14 Tier 1 / Tier 2
modules below still ship only the trait contract, validators, and `Noop*`
fallback (`media_controls.rs` and `auto_update.rs` gained host-wired backends,
`HostMediaControlsBackend` and `HostAutoUpdateBackend`; all 14 Tier 3
host-provided contracts — `biometric.rs`, `barcode_scanner.rs`,
`home_widget.rs`, `camera.rs`, `video_player.rs`, `permissions.rs`,
`background_task.rs`, `splash_screen.rs`, `android_talkback.rs`,
`ios_scene_lifecycle.rs`, `webauthn.rs`, `picture_in_picture.rs`,
`display_capture.rs`, and `gamepad_nav.rs` — gained `register_host_*` hooks
with `Native*` forwarding backends, and are no longer Noop-only). Tier 1 and
Tier 2 native backends should reuse
`src/platform/cli_runner.rs` (#2418) wherever they shell out to a system
helper, and must keep the `Noop*`/explicit-`Unsupported` fallback when the host
lacks the capability. Track each module's PR against #2448 (one small, focused
PR per module).

### Tier 1 — everyday desktop and accessibility impact

| Module | Capability | Native target |
| --- | --- | --- |
| `src/platform/external_url.rs` | Open validated URLs | `open` / `xdg-open` / `ShellExecuteW` |
| `src/platform/reveal_file.rs` | Reveal a file in the file manager | Finder / Explorer / FileManager1 |
| `src/platform/trash.rs` | Move paths to Trash / Recycle Bin | `NSFileManager` trash / `SHFileOperationW` / XDG Trash |
| `src/platform/screen_reader_state.rs` | Query active screen-reader state | VoiceOver / `SPI_GETSCREENREADER` / AT-SPI2 / Android `AccessibilityManager` |
| `src/platform/increased_contrast.rs` | Query increased-contrast preference | `NSWorkspace` / `SPI_GETHIGHCONTRAST` / XDG portal |
| `src/platform/keep_awake.rs` | Inhibit sleep/dimming | `IOPMAssertion` / `SetThreadExecutionState` / DBus `Inhibit` |

### Tier 2 — system integration and visual polish

| Module | Capability | Native target |
| --- | --- | --- |
| `src/platform/secure_store.rs` | Secure credential storage | Keychain / Credential Manager / Secret Service |
| `src/platform/text_to_speech.rs` | OS text-to-speech | `AVSpeechSynthesizer` / `SAPI` / Speech Dispatcher |
| `src/platform/wide_gamut.rs` | Wide-gamut capability query | Display P3 / ICC profile APIs |
| `src/platform/xdg_portal.rs` | Linux portal execution | `org.freedesktop.portal.*` D-Bus |
| `src/platform/frame_rate_hint.rs` | ProMotion / VRR hints | `CADisplayLink` / `Surface.setFrameRate` |
| `src/platform/system_accent.rs` | OS accent-color discovery | `NSColor.controlAccentColor` / `UISettings` / XDG portal |
| `src/platform/window_backdrop.rs` | Native window backdrop material | `NSVisualEffectView` / DWM Mica / compositor blur |
| `src/platform/window_shadow.rs` | Window drop-shadow toggle | `NSWindow.hasShadow` / `DwmExtendFrameIntoClientArea` |

### Tier 3 — host-provided contracts (now host-wired)

These modules remain host-provided contracts with no built-in OS backend
planned, but each now exposes a `register_host_*` hook and a `Native*`
forwarding backend (see the Tier 3 table above) so Swift/Kotlin shims can
install adapters at startup. The `Noop*` types remain available for tests and
hosts that deliberately want the fallback behavior.

| Module | Contract |
| --- | --- |
| `src/platform/android_talkback.rs` | Android TalkBack accessibility bridge |
| `src/platform/background_task.rs` | Bounded mobile background-task lease |
| `src/platform/display_capture.rs` | Permission-aware display capture |
| `src/platform/gamepad_nav.rs` | Gamepad focus navigation |
| `src/platform/ios_scene_lifecycle.rs` | iOS `UIScene` lifecycle bridge |
| `src/platform/permissions.rs` | Unified runtime permissions |
| `src/platform/picture_in_picture.rs` | Picture-in-Picture lifecycle |
| `src/platform/splash_screen.rs` | Mobile splash-screen hold/hide |
| `src/platform/webauthn.rs` | Platform WebAuthn / passkey hook |

## Plugin contracts (`smart_home.rs`, `car_platform.rs`, `wallet_pass.rs`, `tracking_transparency.rs`, `vpn.rs`)

These thin host-wired contracts follow the same process-wide registration
pattern as `ble.rs` and `live_activity.rs`. Each exposes a `Noop*` backend
returning `Unsupported`, a `Native*` backend that forwards to the registered
host bridge, and set/clear/get registration hooks. Concrete SDK integration
(HomeKit / Matter, CarPlay / Android Auto, PassKit / Google Wallet, ATT / GAID,
NetworkExtension / Android `VpnService`) lives in the official plugin crates
or the platform host shim.

| Module | Contract | Registration hooks | No-op fallback |
| --- | --- | --- | --- |
| `smart_home.rs` | `SmartHomeBackend` | `set_smart_home_host_backend` / `clear_smart_home_host_backend` | `NoopSmartHomeBackend` |
| `car_platform.rs` | `CarPlatformBackend` | `set_car_platform_host_backend` / `clear_car_platform_host_backend` | `NoopCarPlatformBackend` |
| `wallet_pass.rs` | `WalletPassBackend` | `set_wallet_pass_host_backend` / `clear_wallet_pass_host_backend` | `NoopWalletPassBackend` |
| `tracking_transparency.rs` | `TrackingTransparencyBackend` | `set_tracking_transparency_host_backend` / `clear_tracking_transparency_host_backend` | `NoopTrackingTransparencyBackend` |
| `vpn.rs` | `VpnBackend` | `set_vpn_host_backend` / `clear_vpn_host_backend` | `NoopVpnBackend` |

## Remote DevTools protocol (`devtools_protocol.rs`)

Opt-in local diagnostic channel (WebSocket JSON frames) for inspecting a
running app:

- `DevToolsConfig::default_for_build()` enables the endpoint on
  `127.0.0.1:9229` in debug builds only; release builds default to disabled.
- Non-loopback bind addresses and auth tokens shorter than 16 characters are
  rejected by `DevToolsConfig::validate`.
- The client must send `{"type":"auth","token":"..."}` first; subsequent
  requests expose `inspect_tree`, `layout_bounds`, `state`,
  `rebuild_counts`, `frame_timeline`, and `export_trace`.
- Frame samples (`layout_us` / `paint_us` / `raster_us`) export as Chrome
  Trace complete events compatible with `amec trace`.

## Mobile device APIs (`local_notification.rs`, `media_picker.rs`, `permissions.rs`, `ble.rs`, `geolocation.rs`, `camera.rs`)

| Module | iOS native path | Android native path | Host override |
| --- | --- | --- | --- |
| `local_notification.rs` | `UNUserNotificationCenter` permission, request, `UNMutableNotificationContent` + `UNNotificationRequest` delivery, pending/delivered removal | `NotificationManager` + `NotificationChannel` (API 26+), `Notification.Builder`, `POST_NOTIFICATIONS` check on API 33+ | `set_local_notification_backend` |
| `media_picker.rs` | `PHPickerViewController` presented on the main queue from the key window; selected item data copied into app temp storage | `MediaStore.ACTION_PICK_IMAGES` (API 33+) with `ACTION_GET_CONTENT` fallback; caller runs off the main thread and completes via `complete_android_media_picker` | `MediaPickerBackend` |
| `permissions.rs` | `AVCaptureDevice`, `PHPhotoLibrary`, `CLLocationManager`, and `UNUserNotificationCenter` status/request APIs | `checkSelfPermission` + `Activity.requestPermissions`; complete pending prompts with `complete_android_permission_request` | `register_host_permission_backend` |
| `ble.rs` | `CBCentralManager` state + `scanForPeripheralsWithServices:` with a `CBCentralManagerDelegate` event queue | `BluetoothManager`/`BluetoothAdapter` state with `BLUETOOTH_SCAN` (API 31+) or location permission; scanning uses a Kotlin `ScanCallback` host bridge | `set_ble_host_backend` |
| `geolocation.rs` | `CLLocationManager` authorization, accuracy mapping, and `location` fixes validated via `GeoPosition::is_valid` | `LocationManager.getLastKnownLocation` with `ACCESS_FINE_LOCATION`/`ACCESS_COARSE_LOCATION` permission checks | `set_geolocation_host_backend` |
| `camera.rs` | `AVCaptureSession` + `AVCapturePhotoOutput` JPEG capture with `AVCaptureDevice` authorization checks | `CAMERA` permission check; CameraX reference adapter in `kotlin/ui/ame/AmeCameraBridge.kt` wired through `register_host_camera_backend` | `register_host_camera_backend` |

Required platform declarations:

- **iOS `Info.plist`**: `NSCameraUsageDescription`, `NSMicrophoneUsageDescription`, `NSPhotoLibraryUsageDescription`, `NSLocationWhenInUseUsageDescription`, `NSBluetoothAlwaysUsageDescription`.
- **Android `AndroidManifest.xml`**: `CAMERA`, `RECORD_AUDIO`, `ACCESS_FINE_LOCATION`, `ACCESS_COARSE_LOCATION`, `POST_NOTIFICATIONS`, `BLUETOOTH_SCAN`, `BLUETOOTH_CONNECT` (API 31+), `BLUETOOTH`/`BLUETOOTH_ADMIN` (with `maxSdkVersion="30"`), and `READ_MEDIA_IMAGES` (API 33+) or `READ_EXTERNAL_STORAGE` (with `maxSdkVersion="32"`).

## Opt-in plugin contracts (#2631–#2639)

These capability contracts follow the same process-wide `register_host_*`
pattern as the Tier 3 host-wired modules. Each ships a `Native*` forwarding
backend and a `Noop*` fallback that returns an explicit `Unsupported` (or
fails closed on a missing permission), so hosts can wire an opt-in plugin crate
without adding native dependencies to the core runtime.

| Module | Contract | Registration hook | Native backend | Platform notes |
| --- | --- | --- | --- | --- |
| `text_recognition.rs` | `TextRecognitionBackend` | `register_host_text_recognition_backend` | `NativeTextRecognitionBackend` | iOS/macOS `Vision` (`VNRecognizeTextRequest`), Android ML Kit on-device |
| `screen_recording.rs` | `ScreenRecordingBackend` | `register_host_screen_recording_backend` | `NativeScreenRecordingBackend` | iOS `ReplayKit`, Android `MediaProjection` + foreground service |
| `image_cropper.rs` | `ImageCropperBackend` | `register_host_image_cropper_backend` | `NativeImageCropperBackend` | Native crop/rotate UI; cancellation returns `Ok(None)` |
| `geofence.rs` | `BackgroundLocationBackend` | `register_host_background_location_backend` | `NativeBackgroundLocationBackend` | iOS `CLLocationManager` region monitoring, Android `GeofencingClient` |
| `voip.rs` | `VoipCallBackend` | `register_host_voip_call_backend` | `NativeVoipCallBackend` | iOS `CallKit` + `PushKit`, Android `ConnectionService` |
| `usb_serial.rs` | `UsbSerialBackend` | `register_host_usb_serial_backend` | `NativeUsbSerialBackend` | Android USB Host API, desktop `/dev/tty*` / `COM*` |
| `wifi.rs` | `WifiControlBackend` | `register_host_wifi_control_backend` | `NativeWifiControlBackend` | Android `WifiNetworkSpecifier`; iOS scan is `Unsupported` |
| `android_system.rs` | `OverlayWindowBackend`, `AndroidAccessibilityBackend` | `register_host_overlay_window_backend`, `register_host_android_accessibility_backend` | `NativeOverlayWindowBackend`, `NativeAndroidAccessibilityBackend` | Opt-in `ameui-android-system`: overlay, `CATEGORY_HOME` launcher template, `AccessibilityService`; fails closed without permission |
| `sqlite.rs` | `SqliteBackend` | `register_host_sqlite_backend` | `NativeSqliteBackend` | Companion SQLite contract; databases live under `os_dirs::app_data_dir()/ameui/`, migrations/transactions/prepared statements, Web policy `Unsupported` |
