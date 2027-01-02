//! Static contract checks for the Android Kotlin / JNI and iOS Swift / objc2
//! mobile adapters so symbol, threading, and payload drift is caught in CI.

use std::path::PathBuf;

fn read(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {rel}: {error}"))
}

/// Reads a module file plus the split parts under its directory (for example
/// `media_picker.rs` + `media_picker/part01.rs`) so assertions survive
/// splitting a large module into parts.
fn read_module(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    let mut text =
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {rel}: {error}"));
    let parts_dir = path.with_extension("");
    if parts_dir.is_dir() {
        let mut parts: Vec<PathBuf> = std::fs::read_dir(&parts_dir)
            .unwrap_or_else(|error| panic!("read {}: {error}", parts_dir.display()))
            .map(|entry| entry.expect("readable dir entry").path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("rs"))
            .collect();
        parts.sort();
        for part in parts {
            text.push('\n');
            text.push_str(
                &std::fs::read_to_string(&part)
                    .unwrap_or_else(|error| panic!("read {}: {error}", part.display())),
            );
        }
    }
    text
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
    let exports = read("src/platform/host/android_mobile_bridges.rs");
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
    let rust = read("src/platform/security/secure_store.rs");
    contains_all(
        &rust,
        &[
            "pub struct AndroidKeystoreSecureStore",
            "\"AES/GCM/NoPadding\"",
            "jni_str!(\"remove\")",
            "jni_sig!(\"(Ljava/lang/String;)Landroid/content/SharedPreferences$Editor;\")",
            "jni_str!(\"commit\")",
            "clear_and_describe_exception(env)",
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
    let ios = read("src/platform/host/mobile_ios.rs");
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
        &[
            "ObjcHandle::from_retained(engine)",
            "ObjcHandle::from_retained(request)",
            "ObjcHandle::from_retained(task)",
        ],
        "mobile_ios.rs speech cleanup",
    );
}

#[test]
fn android_media_picker_bounds_reads_limits_size_and_cleans_up() {
    let picker = read_module("src/platform/dialogs/media_picker.rs");
    contains_all(
        &picker,
        &[
            "android_picker_chunk_len(read, PICKER_COPY_BUFFER_BYTES)",
            "android_picker_transfer_exceeds_limit(",
            "MAX_ANDROID_PICKER_TRANSFER_BYTES",
            "std::fs::remove_file(&destination)",
            "clear_and_describe_exception(env)",
            "env.call_method(&stream, jni_str!(\"close\")",
        ],
        "media_picker.rs",
    );
    assert!(
        !picker.contains("&bytes[..read as usize]"),
        "read byte count must be bounds-checked before slicing"
    );
}

#[test]
fn kotlin_play_billing_restores_only_purchased_products_across_types() {
    let billing = read("kotlin/mobile/ame/AmePlayBilling.kt");
    contains_all(
        &billing,
        &[
            "Purchase.PurchaseState.PURCHASED",
            "BillingClient.ProductType.INAPP",
            "filter { it.purchaseState == Purchase.PurchaseState.PURCHASED }",
            "oneTimePurchaseOfferDetails",
        ],
        "AmePlayBilling.kt",
    );
    let types = billing
        .split("PRODUCT_TYPES = listOf(")
        .nth(1)
        .and_then(|block| block.split(')').next())
        .expect("PRODUCT_TYPES list");
    assert!(
        types.contains("BillingClient.ProductType.SUBS")
            && types.contains("BillingClient.ProductType.INAPP"),
        "AmePlayBilling.kt must query both SUBS and INAPP product types"
    );
}

#[test]
fn swift_storekit_restore_checks_revocation_and_confirm_uses_unfinished() {
    let storekit = read("swift/Adapters/AmeStoreKitBilling.swift");
    let restore = storekit
        .split("public func restorePurchases")
        .nth(1)
        .and_then(|rest| rest.split("public func confirmPending").next())
        .expect("restorePurchases body");
    assert!(
        restore.contains("transaction.revocationDate == nil"),
        "restorePurchases must skip revoked transactions"
    );
    let confirm = storekit
        .split("public func confirmPending")
        .nth(1)
        .expect("confirmPending body");
    contains_all(
        confirm,
        &[
            "guard let numericId = UInt64(transactionId) else",
            "for await result in Transaction.unfinished",
            "candidate.id == numericId",
        ],
        "AmeStoreKitBilling.confirmPending",
    );
    assert!(
        !confirm.contains("Transaction.latest(for:"),
        "Transaction.latest(for:) takes a productID, not a transaction id"
    );
}

#[test]
fn kotlin_keystore_get_reports_failures_and_rust_surfaces_them() {
    let kotlin = read("kotlin/android/AmeKeystoreStore.kt");
    let get = kotlin
        .split("fun get(key: String, _unused: String): String")
        .nth(1)
        .and_then(|rest| rest.split("private fun discard").next())
        .expect("get body");
    contains_all(
        get,
        &[
            "return try {",
            "catch (_: Throwable) {",
            "READ_FAILED",
            "discard(key)",
        ],
        "AmeKeystoreStore.get",
    );
    let rust = read("src/platform/security/secure_store.rs");
    contains_all(
        &rust,
        &[
            "\"secure_store payload is corrupted\"",
            "clear_and_describe_exception(env)",
            "discard(env, &prefs, &key_obj)",
        ],
        "secure_store.rs",
    );
}

#[test]
fn swift_live_activity_validates_before_removal_and_serializes_tasks() {
    let source = read("swift/Sources/AmeHost/LiveActivityAdapter.swift");
    contains_all(
        &source,
        &[
            "private var pendingTasks: [String: Task<Void, Never>] = [:]",
            "private let lock = NSLock()",
            "enqueueLocked(id: id)",
            "await previous?.value",
        ],
        "LiveActivityAdapter.swift",
    );
    let end = source
        .split("public func end(id: String")
        .nth(1)
        .and_then(|rest| rest.split("private func enqueueLocked").next())
        .expect("end body");
    let decode = end.find("decodeState").expect("end must decode finalStateJSON");
    let remove = end
        .find("activities.removeValue(forKey: id)")
        .expect("end must remove the activity");
    assert!(
        decode < remove,
        "end must validate finalStateJSON before removing the activity from the table"
    );
}

#[test]
fn swift_now_playing_bounds_seek_and_clears_stale_elapsed_time() {
    let source = read("swift/Mobile/AmeNowPlaying.swift");
    assert!(
        !source.contains("Int64(event.positionTime * 1000.0)"),
        "seek positions must not convert an unchecked Double to Int64"
    );
    contains_all(
        &source,
        &[
            "seconds.isFinite",
            "Double(Int64.max / 2)",
            "seekMilliseconds(fromSeconds: event.positionTime)",
        ],
        "AmeNowPlaying.swift",
    );
    let set_state = source
        .split("public func setState")
        .nth(1)
        .expect("setState body");
    let else_branch = set_state
        .split("} else {")
        .nth(1)
        .and_then(|rest| rest.split("info[MPNowPlayingInfoPropertyPlaybackRate]").next())
        .expect("setState nil-position branch");
    assert!(
        else_branch.contains("removeValue(forKey: MPNowPlayingInfoPropertyElapsedPlaybackTime)"),
        "setState must clear stale elapsed time when positionMs is nil"
    );
}

#[test]
fn swift_background_task_handler_survives_pre_assignment_expiration() {
    let source = read("swift/Mobile/AmeBackgroundTasks.swift");
    assert!(
        !source.contains("var newId = 0"),
        "the expiration handler must not depend on an id assigned after beginBackgroundTask returns"
    );
    let begin = source
        .split("public func begin(name: String)")
        .nth(1)
        .and_then(|rest| rest.split("public func end(id: Int)").next())
        .expect("begin body");
    let allocate = begin
        .find("let newId = self.nextId")
        .expect("lease id must be allocated before beginBackgroundTask");
    let request = begin
        .find("beginBackgroundTask(")
        .expect("begin must request a background task");
    assert!(
        allocate < request,
        "lease id must be allocated before calling beginBackgroundTask"
    );
    contains_all(
        begin,
        &[
            "expiredEarly",
            "UIApplication.shared.endBackgroundTask(identifier)",
            "self.leases.removeValue(forKey: newId)",
        ],
        "AmeBackgroundTasks.begin",
    );
}

#[test]
fn swift_passkeys_validates_relying_party_and_missing_attestation() {
    let source = read("swift/Adapters/AmePasskeys.swift");
    assert!(
        !source.contains("rawAttestationObject ?? Data()"),
        "missing attestation must fail instead of returning empty Data()"
    );
    contains_all(
        &source,
        &[
            "missing attestation object",
            "does not match relying party",
            "try validate(challenge)",
        ],
        "AmePasskeys.swift",
    );
    let init_block = source
        .split("public init(relyingParty: String)")
        .nth(1)
        .and_then(|rest| rest.split("private func validate").next())
        .expect("init body");
    contains_all(
        init_block,
        &["trimmingCharacters", "lowercased"],
        "AmePasskeys.init",
    );
    let validate = source
        .split("private func validate")
        .nth(1)
        .and_then(|rest| rest.split("public func register").next())
        .expect("validate body");
    contains_all(
        validate,
        &["challengeRpId", "relyingParty", "!relyingParty.isEmpty"],
        "AmePasskeys.validate",
    );
    let register = source
        .split("public func register")
        .nth(1)
        .and_then(|rest| rest.split("public func authenticate").next())
        .expect("register body");
    let authenticate = source
        .split("public func authenticate")
        .nth(1)
        .and_then(|rest| rest.split("private func perform").next())
        .expect("authenticate body");
    assert!(register.contains("try validate(challenge)"));
    assert!(authenticate.contains("try validate(challenge)"));
}

#[test]
fn kotlin_home_widget_reload_is_explicit_and_skips_empty_ids() {
    let source = read("kotlin/android/AmeHomeWidget.kt");
    let reload = source
        .split("fun reload()")
        .nth(1)
        .expect("reload body");
    contains_all(
        reload,
        &[
            "installedProviders",
            "appContext.packageName",
            "ids.isEmpty()",
            "component = provider",
            "putExtra(AppWidgetManager.EXTRA_APPWIDGET_IDS, ids)",
        ],
        "AmeHomeWidget.reload",
    );
    assert!(
        !reload.contains("Intent(AppWidgetManager.ACTION_APPWIDGET_UPDATE)\n"),
        "reload must not construct an unaddressed implicit appwidget broadcast"
    );
}

#[test]
fn kotlin_foldable_reads_density_per_observation_with_guard() {
    let source = read("kotlin/android/AmeFoldable.kt");
    assert!(
        !source.contains("private val density ="),
        "display density must not be cached at construction time"
    );
    let observe = source
        .split("fun observe(info: WindowLayoutInfo)")
        .nth(1)
        .and_then(|rest| rest.split("fun observeOrientation").next())
        .expect("observe body");
    contains_all(
        observe,
        &[
            "activity.resources.displayMetrics.density",
            "if (density > 0f) density else 1f",
        ],
        "AmeFoldable.observe",
    );
}

#[test]
fn kotlin_tts_lifecycle_discards_queue_and_ignores_late_init() {
    let source = read("kotlin/android/AmeTextToSpeech.kt");
    let stop = source
        .split("fun stop()")
        .nth(1)
        .and_then(|rest| rest.split("fun shutdown()").next())
        .expect("stop body");
    contains_all(stop, &["pending.clear()", "tts.stop()"], "AmeTextToSpeech.stop");
    let shutdown = source
        .split("fun shutdown()")
        .nth(1)
        .expect("shutdown body");
    contains_all(
        shutdown,
        &["shutDown = true", "pending.clear()", "tts.shutdown()"],
        "AmeTextToSpeech.shutdown",
    );
    let on_init = source
        .split("override fun onInit(status: Int)")
        .nth(1)
        .and_then(|rest| rest.split("private fun speakNow").next())
        .expect("onInit body");
    contains_all(
        on_init,
        &["if (shutDown) {", "pending.clear()", "if (shutDown || failed)"],
        "AmeTextToSpeech.onInit",
    );
    let enqueue = source
        .split("fun enqueue(")
        .nth(1)
        .and_then(|rest| rest.split("fun stop()").next())
        .expect("enqueue body");
    contains_all(
        enqueue,
        &["if (failed || shutDown) return TextToSpeech.ERROR"],
        "AmeTextToSpeech.enqueue",
    );
}
