use super::*;

#[test]
fn parses_bundle_platforms_and_rejects_unknown() {
    assert_eq!(
        BundlePlatform::parse("macOS").unwrap(),
        BundlePlatform::Macos
    );
    assert_eq!(
        BundlePlatform::parse("win").unwrap(),
        BundlePlatform::Windows
    );
    assert_eq!(
        BundlePlatform::parse("linux").unwrap(),
        BundlePlatform::Linux
    );
    assert_eq!(
        BundlePlatform::parse("android").unwrap(),
        BundlePlatform::Android
    );
    assert_eq!(BundlePlatform::parse("ios").unwrap(), BundlePlatform::Ios);
    assert_eq!(
        BundlePlatform::parse("desktop").unwrap(),
        BundlePlatform::Desktop
    );
    assert!(BundlePlatform::parse("solaris").is_err());
}

#[test]
fn packaged_manifests_escape_xml_json_and_gradle_metadata() {
    let dir = std::env::temp_dir().join(format!("amec_bundle_plan_escape_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let app = "A\"<&'";
    let id = "x\"<&";
    let version = "1.0\"<&";
    let mac = std::env::temp_dir().join(format!("amec_bp_mac_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&mac);
    std::fs::create_dir_all(&mac).unwrap();
    write_platform_manifests(&mac, BundlePlatform::Macos, app, id, version, false).unwrap();
    let plist = std::fs::read_to_string(mac.join(format!(
        "{}.app/Contents/Info.plist",
        sanitize_identifier(app)
    )))
    .unwrap();
    assert!(!plist.contains("A\"<"));
    assert!(plist.contains("A&quot;&lt;&amp;&apos;"), "{plist}");
    assert!(plist.contains("x&quot;&lt;&amp;"), "{plist}");

    write_platform_manifests(&dir, BundlePlatform::Linux, app, id, version, false).unwrap();
    let flatpak =
        std::fs::read_to_string(dir.join(format!("{}.flatpak.json", sanitize_identifier(app))))
            .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&flatpak).expect("valid JSON");
    assert_eq!(parsed["app-id"], id);
    let desktop =
        std::fs::read_to_string(dir.join(format!("{}.desktop", sanitize_identifier(app)))).unwrap();
    assert!(desktop.contains("Name=A\"<&'"), "{desktop}");

    write_platform_manifests(&dir, BundlePlatform::Android, app, id, version, false).unwrap();
    let gradle = std::fs::read_to_string(dir.join("build.gradle.kts")).unwrap();
    assert!(gradle.contains("namespace = \"x\\\"<&\""), "{gradle}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&mac);
}

#[test]
fn windows_upgrade_code_is_unique_and_kotlin_escapes_dollar() {
    let dir = std::env::temp_dir().join(format!("amec_bundle_plan_windows_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_platform_manifests(
        &dir,
        BundlePlatform::Windows,
        "App",
        "com.example.one",
        "1.0",
        false,
    )
    .unwrap();
    let one = std::fs::read_to_string(dir.join("App.wxs")).unwrap();
    write_platform_manifests(
        &dir,
        BundlePlatform::Windows,
        "App",
        "com.example.two",
        "1.0",
        false,
    )
    .unwrap();
    let two = std::fs::read_to_string(dir.join("App.wxs")).unwrap();
    assert!(!one.contains("00000000-0000-0000-0000-000000000000"));
    assert_ne!(one, two);
    let upgrade_one = one
        .split("UpgradeCode=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap();
    assert_eq!(upgrade_one, upgrade_code("com.example.one"));
    assert_eq!(upgrade_one, upgrade_code("com.example.one"));
    assert_eq!(upgrade_one.len(), 36);
    assert_eq!(&upgrade_one[14..15], "5");

    write_platform_manifests(
        &dir,
        BundlePlatform::Android,
        "App",
        "com.example.$id",
        "1.0",
        false,
    )
    .unwrap();
    let gradle = std::fs::read_to_string(dir.join("build.gradle.kts")).unwrap();
    assert!(gradle.contains("\"com.example.\\$id\""), "{gradle}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn msix_pack_uses_separate_staging_directory() {
    let win = build_packaging_plan(BundlePlatform::Windows, "My App", "1.0.0", "out", None);
    let msix = win.steps.iter().find(|s| s.name == "build-msix").unwrap();
    assert_eq!(msix.command[3], "out/msix-stage");
    assert_ne!(msix.command[3], "out");
}

#[test]
fn packaging_plans_cover_each_platform_toolchain() {
    let mac = build_packaging_plan(
        BundlePlatform::Macos,
        "My App",
        "1.0.0",
        "out",
        Some("Developer ID"),
    );
    assert!(mac.artifacts.iter().any(|a| a.ends_with(".dmg")));
    assert!(mac.steps.iter().any(|s| s.name == "codesign-app"));
    assert!(mac.steps.iter().any(|s| s.name == "notarize"));
    assert!(
        mac.steps
            .iter()
            .flat_map(|s| &s.command)
            .any(|c| c == "notarytool")
    );
    assert!(
        mac.steps
            .iter()
            .flat_map(|s| &s.command)
            .any(|c| c == "Developer ID")
    );

    let win = build_packaging_plan(BundlePlatform::Windows, "My App", "1.0.0", "out", None);
    assert!(win.artifacts.iter().any(|a| a.ends_with(".msi")));
    assert!(win.artifacts.iter().any(|a| a.ends_with(".msix")));
    assert!(win.steps.iter().any(|s| s.name == "sign"));
    assert!(
        win.steps
            .iter()
            .flat_map(|s| &s.command)
            .any(|c| c == "signtool")
    );

    let linux = build_packaging_plan(BundlePlatform::Linux, "My App", "1.0.0", "out", None);
    assert!(linux.artifacts.iter().any(|a| a.ends_with(".AppImage")));
    assert!(linux.artifacts.iter().any(|a| a.ends_with(".deb")));
    assert!(linux.artifacts.iter().any(|a| a.ends_with(".flatpak.json")));

    let android = build_packaging_plan(BundlePlatform::Android, "My App", "1.0.0", "out", None);
    assert!(android.artifacts.iter().any(|a| a.ends_with(".apk")));
    assert!(android.artifacts.iter().any(|a| a.ends_with(".aab")));
    assert!(
        android
            .steps
            .iter()
            .flat_map(|s| &s.command)
            .any(|c| c == "apksigner")
    );

    let ios = build_packaging_plan(BundlePlatform::Ios, "My App", "1.0.0", "out", None);
    assert!(ios.artifacts.iter().any(|a| a.ends_with(".ipa")));
    assert!(
        ios.steps
            .iter()
            .flat_map(|s| &s.command)
            .any(|c| c == "xcodebuild")
    );
    assert!(ios.steps.iter().any(|s| s.name == "codesign-verify"));
}

#[test]
fn msix_version_is_normalized_to_four_numeric_parts() {
    assert_eq!(normalize_msix_version("1.0").unwrap(), "1.0.0.0");
    assert_eq!(normalize_msix_version("1.2.3").unwrap(), "1.2.3.0");
    assert_eq!(normalize_msix_version("1.2.3.4").unwrap(), "1.2.3.4");
    assert_eq!(normalize_msix_version("1.0.0-alpha.1").unwrap(), "1.0.0.0");
    assert_eq!(normalize_msix_version("2.5.7+build.9").unwrap(), "2.5.7.0");
    assert!(normalize_msix_version("").is_err());
    assert!(normalize_msix_version("1.2.3.4.5").is_err());
    assert!(normalize_msix_version("1.2.70000").is_err());
    assert!(normalize_msix_version("1.x").is_err());
}

#[test]
fn macos_entitlements_only_enable_jit_when_requested() {
    let dir = std::env::temp_dir().join(format!("amec_bundle_plan_ent_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_platform_manifests(
        &dir,
        BundlePlatform::Macos,
        "App",
        "com.example.app",
        "1.0.0",
        false,
    )
    .unwrap();
    let default = std::fs::read_to_string(dir.join("App.entitlements")).unwrap();
    assert!(!default.contains("allow-jit"), "{default}");
    assert!(default.contains("<dict/>"), "{default}");

    write_platform_manifests(
        &dir,
        BundlePlatform::Macos,
        "App",
        "com.example.app",
        "1.0.0",
        true,
    )
    .unwrap();
    let opted_in = std::fs::read_to_string(dir.join("App.entitlements")).unwrap();
    assert!(
        opted_in.contains("com.apple.security.cs.allow-jit"),
        "{opted_in}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
