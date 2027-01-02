//! Cross-checks the mobile starter sources so the Rust/Swift/Kotlin halves of
//! the host bridges cannot silently drift apart (#2562 / #2566 / #2567).

use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    let path = repo_root().join(rel);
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
fn ios_starter_exports_a_linked_entry_point_instead_of_private_main() {
    let lib = read("examples/ios_app/rust/src/lib.rs");
    contains_all(
        &lib,
        &[
            "#[unsafe(no_mangle)]",
            "pub extern \"C\" fn ame_ios_main()",
            "fn ame_ios_main",
        ],
        "iOS starter lib.rs",
    );
    assert!(
        !lib.contains("\nfn main()"),
        "the staticlib starter must not define a private fn main(); the Xcode target calls ame_ios_main"
    );
    // The exported entry is typed as C ABI in the crate, not just a Rust fn.
    let entry_at = lib
        .find("pub extern \"C\" fn ame_ios_main()")
        .expect("entry point present");
    let before = &lib[..entry_at];
    assert!(
        before[before.len().saturating_sub(120)..].contains("no_mangle"),
        "ame_ios_main must carry #[unsafe(no_mangle)]"
    );

    let readme = read("examples/ios_app/README.md");
    contains_all(
        &readme,
        &["ame_ios_main", "AmeHostBridge.swift"],
        "examples/ios_app/README.md",
    );
    let doc = read("docs/ios.md");
    contains_all(
        &doc,
        &[
            "ame_ios_main",
            "UIViewControllerBasedStatusBarAppearance",
            "AmeHostBridge.swift",
        ],
        "docs/ios.md",
    );
}

#[test]
fn ios_swift_bridge_and_rust_starter_agree_on_every_c_symbol() {
    let lib = read("examples/ios_app/rust/src/lib.rs");
    let swift = read("examples/ios_app/swift/AmeHostBridge.swift");

    let rust_exports = [
        "ame_ios_main",
        "ame_ios_set_scene_phase",
        "ame_ios_set_permission_status",
    ];
    // Background task leases and VoiceOver announcements moved to Rust objc2
    // (#3316); only the delegate-driven permission prompt stays in Swift.
    let rust_imports = ["ame_ios_request_permission"];
    for symbol in [
        "ame_ios_begin_background_task",
        "ame_ios_end_background_task",
        "ame_ios_accessibility_announce",
    ] {
        assert!(
            !lib.contains(&format!("fn {symbol}")),
            "Rust starter must not import the removed Swift symbol {symbol}"
        );
        assert!(
            !swift.contains(&format!("@_cdecl(\"{symbol}\")")),
            "Swift bridge must not export the removed symbol {symbol}"
        );
    }

    for symbol in rust_exports {
        contains_all(&lib, &[symbol], "Rust starter");
        let silgen = format!("@_silgen_name(\"{symbol}\")");
        assert!(
            swift.contains(&silgen),
            "Swift bridge does not import {symbol} ({silgen})"
        );
    }
    for symbol in rust_imports {
        contains_all(
            &lib,
            &[&format!("fn {symbol}")],
            "Rust starter extern block",
        );
        let cdecl = format!("@_cdecl(\"{symbol}\")");
        assert!(
            swift.contains(&cdecl),
            "Swift bridge does not export {symbol} ({cdecl})"
        );
    }
}

#[test]
fn android_kotlin_bridges_match_the_rust_jni_symbols() {
    let lib = read("examples/android_native_activity/rust/src/lib.rs");
    let host = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeHostBridge.kt",
    );
    let ime = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeImeOverlay.kt",
    );
    let main = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/MainActivity.kt",
    );
    let optional = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeOptionalStarters.kt",
    );

    // Kotlin external functions become JNI exports named after their class.
    for (class, source) in [
        ("AmeHostBridge", host.as_str()),
        ("AmeImeOverlay", ime.as_str()),
    ] {
        for line in source.lines() {
            let trimmed = line.trim();
            let Some(rest) = trimmed.strip_prefix("external fun ") else {
                continue;
            };
            let name = rest
                .split(['(', ' '])
                .next()
                .expect("external function name");
            let jni = format!("Java_dev_ameui_starter_{class}_{name}");
            assert!(
                lib.contains(&jni),
                "Rust starter is missing the JNI export {jni} for Kotlin {class}.{name}"
            );
        }
    }

    // Static host-bridge methods called from Rust must exist with @JvmStatic.
    for method in [
        "fun requestPermission(",
        "fun announce(",
        "fun beginBackgroundTask(",
        "fun endBackgroundTask(",
    ] {
        assert!(host.contains(method), "AmeHostBridge.kt missing {method}");
    }
    contains_all(
        &host,
        &["@JvmStatic", "nativePermissionResult"],
        "AmeHostBridge.kt",
    );
    contains_all(
        &ime,
        &[
            "class AmeImeOverlay",
            "object AmeImeBridge",
            "fun onRequestChanged(",
            "override fun setComposingText(",
            "override fun commitText(",
            "override fun finishComposingText(",
            "override fun deleteSurroundingText(",
        ],
        "AmeImeOverlay.kt",
    );
    contains_all(
        &lib,
        &[
            "dev/ameui/starter/AmeHostBridge",
            "dev/ameui/starter/AmeImeBridge",
            "register_host_android_ime_bridge",
            "register_host_permission_backend",
            "register_host_talkback_bridge",
            "register_host_background_task_backend",
        ],
        "Android starter lib.rs",
    );
    contains_all(
        &main,
        &[
            "class MainActivity : NativeActivity()",
            "AmeImeOverlay(this)",
            "AmeImeBridge.attach(view)",
            "AmeHostBridge.onRequestPermissionsResult(",
        ],
        "MainActivity.kt",
    );
    for starter in [
        "class AmeInAppPurchaseStarter",
        "class AmeBleStarter",
        "class AmeGeolocationStarter",
        "class AmeWebAuthnStarter",
    ] {
        assert!(
            optional.contains(starter),
            "AmeOptionalStarters.kt missing {starter}"
        );
    }

    let manifest = read("examples/android_native_activity/app/src/main/AndroidManifest.xml");
    contains_all(
        &manifest,
        &["dev.ameui.starter.MainActivity"],
        "AndroidManifest.xml",
    );
}

#[test]
fn android_host_bridge_leases_are_thread_safe() {
    let host = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeHostBridge.kt",
    );
    contains_all(
        &host,
        &[
            "ConcurrentHashMap<Int, Runnable>",
            "AtomicInteger(1)",
            "nextLease.getAndIncrement()",
        ],
        "AmeHostBridge.kt",
    );
    assert!(
        !host.contains("mutableMapOf<Int, Runnable>"),
        "background-task leases must not use an unsynchronized mutableMapOf"
    );
    assert!(
        !host.contains("nextLease++"),
        "background-task lease ids must be allocated atomically"
    );
}

#[test]
fn android_ime_bridge_posts_view_mutation_to_the_ui_thread() {
    let ime = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeImeOverlay.kt",
    );
    contains_all(
        &ime,
        &[
            "@Volatile",
            "Looper.myLooper() == Looper.getMainLooper()",
            "view.post(",
        ],
        "AmeImeOverlay.kt",
    );
}

#[test]
fn android_optional_starters_use_callbacks_and_modern_location_api() {
    let optional = read(
        "examples/android_native_activity/app/src/main/java/dev/ameui/starter/AmeOptionalStarters.kt",
    );
    contains_all(
        &optional,
        &[
            "ScanCallback",
            "BLUETOOTH_SCAN",
            "ScanFilter.Builder()",
            "isProviderEnabled(",
            "getCurrentLocation(",
        ],
        "AmeOptionalStarters.kt",
    );
    assert!(
        !optional.contains("startScan(null)"),
        "BluetoothLeScanner.startScan rejects a null ScanCallback"
    );
    assert!(
        !optional.contains("stopScan(null)"),
        "BluetoothLeScanner.stopScan rejects a null ScanCallback"
    );
}

#[test]
fn cargo_packaging_includes_the_mobile_starters() {
    let cargo = read("Cargo.toml");
    let include_section = cargo
        .split("include = [")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("Cargo.toml include list");
    for entry in [
        "\"examples/ios_app/*.md\"",
        "\"examples/ios_app/rust/Cargo.toml.template\"",
        "\"examples/ios_app/rust/src/**\"",
        "\"examples/ios_app/swift/**\"",
        "\"examples/android_native_activity/rust/src/**\"",
        "\"examples/android_native_activity/app/src/main/java/**\"",
    ] {
        assert!(
            include_section.contains(entry),
            "Cargo.toml include is missing {entry}"
        );
    }
}

#[test]
fn smoke_checklist_documents_the_mobile_runtime_checks() {
    let checklist = read("docs/mobile-smoke-tests.md").to_lowercase();
    contains_all(
        &checklist,
        &[
            "gboard",
            "setcomposingtext",
            "committext",
            "ime",
            "rotation",
            "safe-area",
            "file picker",
            "background",
            "ios",
            "simulator",
        ],
        "docs/mobile-smoke-tests.md",
    );
    let android_doc = read("docs/android.md");
    contains_all(
        &android_doc,
        &[
            "AmeImeOverlay.kt",
            "android_ime.rs",
            "mobile-smoke-tests.md",
        ],
        "docs/android.md",
    );
    assert!(Path::new(&repo_root().join("src/platform/host/android_ime.rs")).exists());
}
