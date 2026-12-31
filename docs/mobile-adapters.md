# Mobile reference adapters

Cross-platform contracts in `src/platform/` stay platform-independent; the
native mobile implementations are either compiled into the Rust crate for iOS
or shipped as reference host adapters in `swift/Adapters/` and
`kotlin/mobile/ame/`. Hosts wire the reference adapters into the Rust host
bridges (`set_device_sensor_host_backend`, `set_speech_recognition_host_backend`,
`set_in_app_review_host_backend`, `set_in_app_purchase_host_plugin`,
`set_billing_host_backend`, `register_host_webauthn_backend`,
`register_host_video_player_backend`).

| Contract | iOS | Android |
| --- | --- | --- |
| `device_sensors.rs` (#2599) | Native `CoreMotion` in crate + `AmeDeviceSensors.swift` | `AmeDeviceSensors.kt` (`SensorManager`) |
| `speech_recognition.rs` (#2600) | Native `SFSpeechRecognizer`/`AVAudioEngine` + `AmeSpeechRecognition.swift` | `AmeSpeechRecognition.kt` (`SpeechRecognizer`) |
| `in_app_review.rs` (#2601) | Native `SKStoreReviewController` + `AmeInAppReview.swift` | `AmeInAppReview.kt` (Play In-App Review) |
| `billing.rs` / `in_app_purchase.rs` (#2602) | `AmeStoreKitBilling.swift` (StoreKit 2) | `AmePlayBilling.kt` (Play Billing) |
| `webauthn.rs` (#2603) | `AmePasskeys.swift` (`ASAuthorizationController`) | `AmePasskeys.kt` (Credential Manager) |
| `video_player.rs` (#2604) | `AmeVideoPlayer.swift` (`AVPlayer`) | `AmeVideoPlayer.kt` (Media3 `ExoPlayer`) |

## Required platform declarations

- iOS `Info.plist`: `NSSpeechRecognitionUsageDescription`,
  `NSMicrophoneUsageDescription`; Associated Domains
  `webcredentials:<rp_id>` for passkeys.
- Android `AndroidManifest.xml`: `android.permission.RECORD_AUDIO` for speech
  recognition; host `/.well-known/assetlinks.json` for passkeys.
- Optional Gradle dependencies: Play Core Review and Play Billing Library. Rust
  never hard-depends on Play Services.

## Transaction and entitlement rules

`PurchaseResult::Pending` covers deferred Play Billing purchases and pending
StoreKit transactions. `confirm_pending(transaction_id)` acknowledges/finishes
the store transaction only after server-side receipt/JWS verification in
production. `PurchaseManager` applies results to `EntitlementLedger`, keeping
the previous entitlement on cancellation and activating restored product IDs.
