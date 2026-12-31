//! Static contract checks for the Android Kotlin / JNI and iOS Swift / objc2
//! mobile adapters so symbol, threading, and payload drift is caught in CI.

use std::path::PathBuf;

fn read(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

fn contains_all(haystack: &str, needles: &[&str], label: &str) {
    let missing: Vec<&str> = needles
        .iter()
        .copied()
        .filter(|needle| !haystack.contains(needle))
        .collect();
    assert!(missing.is_empty(), "{label} is missing {missing:?}");
}

#[test]
fn kotlin_adapter_externals_have_jni_exports() {
    let exports = read("src/platform/android_mobile_bridges.rs");
    for (class, file) in [
        ("AmeBarcodeScanner", "kotlin/android/AmeBarcodeScanner.kt"),
        ("AmeFoldableObserver", "kotlin/android/AmeFoldable.kt"),
        ("AmeMediaSession", "kotlin/android/AmeMediaSession.kt"),
        ("AmePiP", "kotlin/android/AmePiP.kt"),
        ("AmePushNotifications", "kotlin/android/AmePushNotifications.kt"),
        ("AmeShareIntent", "kotlin/android/AmeShareIntent.kt"),
    ] {
        let source = read(file);
        for line in source.lines() {
            let trimmed = line.trim();
            let Some(rest) = trimmed.strip_prefix("external fun ") else {
                continue;
            };
            let name = rest.split(['(', ' ']).next().expect("external function name");
            let symbol = format!("Java_ui_ame_{class}_{name}");
            assert!(
                exports.contains(&symbol),
                "{file} declares {name} but {symbol} is not exported"
            );
        }
    }
}

#[test]
fn android_starter_ime_externals_are_static_companion_methods() {
    let ime = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeImeOverlay.kt",
    );
    let companion = ime.split("companion object").nth(1).expect("companion object");
    for name in ["nativePreedit", "nativeCommit", "nativeCancel", "nativeBackspace"] {
        let needle = format!("external fun {name}");
        let index = companion.find(&needle).unwrap_or_else(|| panic!("missing {name}"));
        let prefix = &companion[..index];
        assert!(
            prefix.trim_end().ends_with("@JvmStatic"),
            "companion external {name} must be @JvmStatic so JNI resolves Java_dev_ameui_starter_AmeImeOverlay_{name}"
        );
    }
    let host = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeHostBridge.kt",
    );
    let index = host.find("external fun nativePermissionResult").expect("nativePermissionResult");
    assert!(
        host[..index].trim_end().ends_with("@JvmStatic"),
        "AmeHostBridge.nativePermissionResult must be @JvmStatic"
    );
}

#[test]
fn android_keystore_contract_matches_bridge_signatures() {
    let kotlin = read("kotlin/android/AmeKeystoreStore.kt");
    contains_all(
        &kotlin,
        &[
            "fun delete(key: String): String",
            "@Synchronized",
            "private fun masterKey(): SecretKey",
            ".commit()",
        ],
        "AmeKeystoreStore.kt",
    );
    assert!(
        !kotlin.contains("catch (_: Throwable) {\n            \"\"\n        }"),
        "AmeKeystoreStore.get must not swallow decrypt failures as empty values"
    );
    let rust = read("src/platform/secure_store.rs");
    contains_all(
        &rust,
        &[
            "if method == \"delete\"",
            "\"(Ljava/lang/String;)Ljava/lang/String;\"",
            "env.exception_clear();",
        ],
        "secure_store.rs",
    );
}

#[test]
fn android_camera_bridge_closes_images_and_imports_bitmap() {
    let camera = read("kotlin/ui/ame/AmeCameraBridge.kt");
    contains_all(
        &camera,
        &[
            "import android.graphics.Bitmap",
            "finally {",
            "image.close()",
        ],
        "AmeCameraBridge.kt",
    );
}

#[test]
fn kotlin_passkeys_uses_structured_json_and_non_null_context() {
    let passkeys = read("kotlin/mobile/ame/AmePasskeys.kt");
    contains_all(
        &passkeys,
        &[
            "import org.json.JSONObject",
            "context = context",
            "credentialIdFromJson",
        ],
        "AmePasskeys.kt",
    );
    assert!(
        !passkeys.contains("context = null"),
        "CredentialManager requires a non-null Activity/Context"
    );
    assert!(
        !passkeys.contains(".data.toByteArray()"),
        "CustomCredential.data is a Bundle and has no toByteArray()"
    );
    assert!(
        !passkeys.contains("\\\"${challenge.rpId}\\\""),
        "rpId must not be interpolated into raw JSON"
    );
}

#[test]
fn kotlin_share_intent_does_not_push_missing_files() {
    let share = read("kotlin/android/AmeShareIntent.kt");
    contains_all(
        &share,
        &[
            "openInputStream(uri) ?: return",
            "Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU",
        ],
        "AmeShareIntent.kt",
    );
}

#[test]
fn kotlin_pip_exit_does_not_destroy_recents_task() {
    let pip = read("kotlin/android/AmePiP.kt");
    assert!(
        !pip.contains("finishAndRemoveTask"),
        "exiting PiP must not destroy the Activity/Recents entry"
    );
    contains_all(&pip, &["moveTaskToBack(true)"], "AmePiP.kt");
}

#[test]
fn kotlin_video_player_restores_volume_and_maps_track_groups() {
    let player = read("kotlin/mobile/ame/AmeVideoPlayer.kt");
    contains_all(
        &player,
        &[
            "private var muted: Boolean = false",
            "audioOverrides",
            "subtitleOverrides",
            "TrackSelectionOverride(group, index)",
        ],
        "AmeVideoPlayer.kt",
    );
}

#[test]
fn kotlin_play_billing_passes_offer_token_and_rejects_overlap() {
    let billing = read("kotlin/mobile/ame/AmePlayBilling.kt");
    contains_all(
        &billing,
        &[
            "setOfferToken(offerToken)",
            "if (pendingPurchase != null)",
            "BillingClient.ProductType.SUBS",
        ],
        "AmePlayBilling.kt",
    );
}

#[test]
fn swift_review_gate_is_mutable_and_sensors_are_locked() {
    let review = read("swift/Adapters/AmeInAppReview.swift");
    contains_all(&review, &["private var gate: AmeReviewPromptGate"], "AmeInAppReview.swift");
    let sensors = read("swift/Adapters/AmeDeviceSensors.swift");
    let pause = sensors.split("public func pause").nth(1).unwrap_or("");
    let pause_head = pause.split("public func resume").next().unwrap_or("");
    assert!(
        pause_head.find("lock.lock()") < pause_head.find("subscriptions.contains"),
        "AmeDeviceSensors.pause must lock before reading subscriptions"
    );
}

#[test]
fn swift_background_tasks_dispatch_to_main() {
    let tasks = read("swift/Mobile/AmeBackgroundTasks.swift");
    contains_all(
        &tasks,
        &[
            "Thread.isMainThread",
            "DispatchQueue.main.sync(execute: work)",
            "UIApplication.shared.beginBackgroundTask",
        ],
        "AmeBackgroundTasks.swift",
    );
}

#[test]
fn swift_push_permission_probe_is_synchronized() {
    let push = read("swift/Mobile/AmePushNotifications.swift");
    contains_all(
        &push,
        &["PermissionProbe", "NSLock()", "DispatchSemaphore"],
        "AmePushNotifications.swift",
    );
    assert!(
        !push.contains("while !finished && Date() < deadline"),
        "unsynchronized finished flag must not be polled"
    );
}

#[test]
fn swift_passkeys_guards_continuation_and_returns_verification_fields() {
    let passkeys = read("swift/Adapters/AmePasskeys.swift");
    contains_all(
        &passkeys,
        &[
            "clientDataJSON",
            "signature",
            "request already in progress",
            "rawClientDataJSON",
            "windows.first { $0.isKeyWindow } ?? windows.first",
        ],
        "AmePasskeys.swift",
    );
}

#[test]
fn swift_barcode_scanner_compiles_and_maps_upc_a_correctly() {
    let barcode = read("swift/Mobile/AmeBarcodeScanner.swift");
    assert!(
        !barcode.contains("let type = readable.type"),
        "AVMetadataObject.type is non-optional"
    );
    assert!(
        !barcode.contains("case .upcA: return .upce"),
        "UPC-A must not map to UPC-E"
    );
    contains_all(
        &barcode,
        &["case .upcA: return .ean13", "BarcodeFormatCode.from(metadataType: readable.type, value: value)"],
        "AmeBarcodeScanner.swift",
    );
}

#[test]
fn swift_pip_passes_a_real_playback_delegate() {
    let pip = read("swift/Mobile/AmePiPController.swift");
    assert!(
        !pip.contains("as? AVPictureInPictureSampleBufferPlaybackDelegate"),
        "playbackDelegate is non-optional"
    );
    contains_all(
        &pip,
        &[
            "playbackDelegate: AVPictureInPictureSampleBufferPlaybackDelegate",
            "playbackDelegate: playbackDelegate",
        ],
        "AmePiPController.swift",
    );
}

#[test]
fn swift_video_player_has_explicit_dispose_and_strict_track_ids() {
    let player = read("swift/Adapters/AmeVideoPlayer.swift");
    assert!(!player.contains("deinit {"), "avoid MainActor-isolated deinit access");
    contains_all(
        &player,
        &[
            "public func dispose()",
            "id.hasPrefix(prefix)",
            "case .readyToPlay:",
        ],
        "AmeVideoPlayer.swift",
    );
}

#[test]
fn objc2_sensors_use_the_matching_core_motion_selectors() {
    let ios = read("src/platform/mobile_ios.rs");
    contains_all(
        &ios,
        &[
            "struct CmRotationRate",
            "struct CmMagneticField",
            "msg_send![data, rotationRate]",
            "msg_send![data, magneticField]",
        ],
        "mobile_ios.rs",
    );
    let gyro = ios.split("SensorKind::Gyroscope => {").nth(1).unwrap_or("");
    let gyro_block = gyro.split("SensorKind::Magnetometer").next().unwrap_or("");
    assert!(
        !gyro_block.contains("cm_acceleration(data)"),
        "gyroscope data exposes rotationRate, not acceleration"
    );
    let mag = ios.split("SensorKind::Magnetometer => {").nth(1).unwrap_or("");
    let mag_block = mag.split("SensorKind::AmbientLight").next().unwrap_or("");
    assert!(
        !mag_block.contains("cm_acceleration(data)"),
        "magnetometer data exposes magneticField, not acceleration"
    );
    contains_all(
        &ios,
        &["release_object(engine)", "release_object(request)", "release_object(recognizer)"],
        "mobile_ios.rs speech cleanup",
    );
}
