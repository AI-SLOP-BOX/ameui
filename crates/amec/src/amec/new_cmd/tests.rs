use super::{format_file, strip_windows_verbatim_prefix};
use std::path::Path;

#[test]
fn project_metadata_validators_reject_injection() {
    use super::{valid_display_name, valid_package_id, valid_version_name};
    assert!(valid_display_name("My App — 2"));
    for bad in [
        "",
        "bad\"name",
        "bad\\name",
        "bad<name",
        "bad&name",
        "bad\nname",
    ] {
        assert!(
            !valid_display_name(bad),
            "display name should reject {bad:?}"
        );
    }
    assert!(valid_package_id("dev.ameui.demo"));
    for bad in [
        "",
        "single",
        ".lead",
        "trail.",
        "a..b",
        "1bad.pkg",
        "bad-pkg.id",
        "bad/path",
    ] {
        assert!(!valid_package_id(bad), "package should reject {bad:?}");
    }
    assert!(valid_version_name("1.2.3-beta+4"));
    for bad in ["", "1.0\"", "1.0\\", "1.0<", "1.0\n"] {
        assert!(!valid_version_name(bad), "version should reject {bad:?}");
    }
}

#[test]
fn new_project_rejects_capabilities_for_non_android_targets() {
    let err = super::new_project(vec![
        "demo".to_owned(),
        "--web".to_owned(),
        "--capability".to_owned(),
        "camera".to_owned(),
    ])
    .unwrap_err();
    assert!(
        err.contains("--capability is only supported for --android"),
        "{err}"
    );
}

#[test]
fn new_project_rejects_injected_metadata_options() {
    let base = ["demo", "--android"];
    for extra in [
        vec!["--display-name", "ok\" /><x"],
        vec!["--package", "com.x;evil"],
        vec!["--version-name", "1.0\" + x"],
    ] {
        let mut args: Vec<String> = base.iter().map(|s| (*s).to_owned()).collect();
        args.extend(extra.iter().map(|s| (*s).to_owned()));
        let err = super::new_project(args).unwrap_err();
        assert!(err.contains("invalid --"), "{err}");
    }
}

#[test]
fn strip_windows_verbatim_prefix_handles_drive_and_unc_paths() {
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\C:\src\ameui")).replace('\\', "/"),
        "C:/src/ameui"
    );
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new(r"\\?\UNC\server\share\ameui")).replace('\\', "/"),
        "//server/share/ameui"
    );
    assert_eq!(
        strip_windows_verbatim_prefix(Path::new("/tmp/ameui")),
        "/tmp/ameui"
    );
}

#[test]
fn format_file_rewrites_atomically_without_temp_files() {
    let dir = std::env::temp_dir().join(format!("amec_fmt_atomic_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("unformatted.ame");
    let raw = "app A{window{title:\"A\" size:300,200 min_size:200,120} view{Text(\"a\")}}";
    std::fs::write(&path, raw).unwrap();

    format_file(path.to_str().unwrap(), false).unwrap();

    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        ame_ui::lang::format_source(raw)
    );
    let entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![std::ffi::OsString::from("unformatted.ame")]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_android_project_scaffolds_kotlin_sources_and_hyphenated_app_identifier() {
    let dir = std::env::temp_dir().join(format!("amec_new_kotlin_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("my-app");
    super::new_project(vec![
        "my-app".to_owned(),
        "--android".to_owned(),
        "--output".to_owned(),
        project.to_string_lossy().into_owned(),
    ])
    .expect("android scaffold succeeds");
    for name in [
        "AmeHostBridge.kt",
        "AmeImeOverlay.kt",
        "AmeOptionalStarters.kt",
        "MainActivity.kt",
    ] {
        let path = project
            .join("app/src/main/java/dev/ameui/my_app")
            .join(name);
        assert!(
            path.is_file(),
            "missing scaffolded Kotlin source {}",
            path.display()
        );
    }
    for name in [
        "AmeAudioRoute.kt",
        "AmeBackgroundTasks.kt",
        "AmeHomeWidget.kt",
        "AmeKeystoreStore.kt",
        "AmeMediaSession.kt",
        "AmePiP.kt",
        "AmeShareIntent.kt",
        "AmeTextToSpeech.kt",
    ] {
        let path = project.join("app/src/main/java/ui/ame").join(name);
        assert!(
            path.is_file(),
            "missing scaffolded ui.ame adapter {}",
            path.display()
        );
    }
    assert!(
        project
            .join("app/src/main/java/ui/ame/mobile/AmeDeviceSensors.kt")
            .is_file()
    );
    assert!(
        !project
            .join("app/src/main/java/ui/ame/AmeFoldable.kt")
            .exists(),
        "third-party adapters must stay opt-in"
    );
    let readme = std::fs::read_to_string(project.join("README.md")).unwrap();
    assert!(readme.contains("Opt-in Kotlin adapters"), "{readme}");
    let main = std::fs::read_to_string(project.join("rust/src/main.ame")).unwrap();
    assert!(main.contains("app my_app {"), "{main}");
    ame_ui::lang::compile("scaffold_main.ame", &main).expect("scaffolded main.ame must parse");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_android_project_custom_package_moves_kotlin_and_jni_paths() {
    let dir = std::env::temp_dir().join(format!("amec_new_package_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("PkgDemo");
    super::new_project(vec![
        "PkgDemo".to_owned(),
        "--android".to_owned(),
        "--package".to_owned(),
        "com.example.demo".to_owned(),
        "--output".to_owned(),
        project.to_string_lossy().into_owned(),
    ])
    .expect("android scaffold succeeds");
    let main = project.join("app/src/main/java/com/example/demo/MainActivity.kt");
    assert!(main.is_file(), "missing custom-package Kotlin source");
    let main_text = std::fs::read_to_string(&main).unwrap();
    assert!(
        main_text.contains("package com.example.demo"),
        "{main_text}"
    );
    let lib = std::fs::read_to_string(project.join("rust/src/lib.rs")).unwrap();
    assert!(
        lib.contains("Java_com_example_demo_AmeHostBridge_"),
        "{lib}"
    );
    assert!(lib.contains("com/example/demo/AmeHostBridge"), "{lib}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_android_readme_matches_generated_manifest_layout() {
    let dir = std::env::temp_dir().join(format!("amec_new_readme_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("ReadmeDemo");
    super::new_project(vec![
        "ReadmeDemo".to_owned(),
        "--android".to_owned(),
        "--output".to_owned(),
        project.to_string_lossy().into_owned(),
    ])
    .expect("android scaffold succeeds");
    let readme = std::fs::read_to_string(project.join("README.md")).unwrap();
    assert!(
        readme.contains("The Rust manifest is `rust/Cargo.toml`"),
        "{readme}"
    );
    assert!(
        !readme.contains("Cargo.toml.template"),
        "generated README must not refer to the repo-only template: {readme}"
    );
    assert!(
        !readme.contains("../../docs/mobile-smoke-tests.md"),
        "generated README must not contain a link outside the project: {readme}"
    );
    assert!(
        readme.contains("docs/mobile-smoke-tests.md` in the Ame UI checkout"),
        "{readme}"
    );
    assert!(project.join("rust/Cargo.toml").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn new_web_project_uses_valid_identifier_for_hyphenated_name() {
    let dir = std::env::temp_dir().join(format!("amec_new_web_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("my-web-app");
    super::new_project(vec![
        "my-web-app".to_owned(),
        "--web".to_owned(),
        "--output".to_owned(),
        project.to_string_lossy().into_owned(),
    ])
    .expect("web scaffold succeeds");
    let main = std::fs::read_to_string(project.join("web/main.ame")).unwrap();
    assert!(main.contains("app my_web_app {"), "{main}");
    ame_ui::lang::compile("web_main.ame", &main).expect("scaffolded web main.ame must parse");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolve_ame_ui_path_selects_the_ame_ui_crate_not_amec() {
    let resolved = super::resolve_ame_ui_path().expect("workspace checkout has ame-ui");
    let manifest = std::fs::read_to_string(resolved.join("Cargo.toml")).unwrap();
    assert!(
        manifest
            .lines()
            .any(|line| line.trim() == "name = \"ame-ui\""),
        "resolved {} is not the ame-ui crate",
        resolved.display()
    );
}

#[test]
fn bundled_scaffold_templates_match_examples() {
    fn collect(dir: &Path, root: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, root, out);
            } else {
                out.push(path.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let examples_root = manifest_dir.join("../../examples");
    if !examples_root.is_dir() {
        return;
    }
    for tree in ["android_native_activity", "ios_app", "web_starter"] {
        let bundled = manifest_dir.join("templates").join(tree);
        let examples = examples_root.join(tree);
        let (mut bundled_files, mut example_files) = (Vec::new(), Vec::new());
        collect(&bundled, &bundled, &mut bundled_files);
        collect(&examples, &examples, &mut example_files);
        bundled_files.sort();
        example_files.sort();
        assert_eq!(bundled_files, example_files, "{tree} template file list");
        for rel in bundled_files {
            assert_eq!(
                std::fs::read(bundled.join(&rel)).unwrap(),
                std::fs::read(examples.join(&rel)).unwrap(),
                "{tree}/{} drifted from examples",
                rel.display()
            );
        }
    }
}

#[test]
fn ame_ui_dependency_line_falls_back_to_published_version() {
    let published = super::ame_ui_dependency_line(None, "0.1.0").unwrap();
    assert_eq!(published, "ame-ui = \"0.1.0\"");

    let dir = std::env::temp_dir().join("amec-dependency-path-test");
    let local = super::ame_ui_dependency_line(Some(&dir), "0.1.0").unwrap();
    assert!(local.starts_with("ame-ui = { path = \""), "{local}");
    assert!(local.ends_with("\" }"), "{local}");
}

#[test]
fn new_ios_default_bundle_id_preserves_hyphens() {
    let dir = std::env::temp_dir().join(format!("amec_new_ios_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let project = dir.join("my-ios-app");
    super::new_project(vec![
        "my-ios-app".to_owned(),
        "--ios".to_owned(),
        "--output".to_owned(),
        project.to_string_lossy().into_owned(),
    ])
    .expect("ios scaffold succeeds");
    let plist = std::fs::read_to_string(project.join("ios/Info.plist")).unwrap();
    assert!(
        plist.contains("<string>dev.ameui.my-ios-app</string>"),
        "{plist}"
    );
    let cargo = std::fs::read_to_string(project.join("rust/Cargo.toml")).unwrap();
    assert!(
        cargo.contains("ame-ui = { path = \"") || cargo.contains("ame-ui = \"0."),
        "{cargo}"
    );
    let host = project.join("ios/AmeHostBridge.swift");
    assert!(host.is_file(), "missing scaffolded Swift host bridge");
    let host_text = std::fs::read_to_string(&host).unwrap();
    assert!(
        host_text.contains("@_cdecl(\"ame_ios_request_permission\")"),
        "{host_text}"
    );
    let readme = std::fs::read_to_string(project.join("README.md")).unwrap();
    assert!(readme.contains("AmeHostBridge.swift"), "{readme}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn format_file_rejects_symlink_destination_without_following_it() {
    let dir = std::env::temp_dir().join(format!("amec_fmt_symlink_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let real = dir.join("real.ame");
    let link = dir.join("link.ame");
    let raw = "app A{window{title:\"A\" size:300,200 min_size:200,120} view{Text(\"a\")}}";
    std::fs::write(&real, raw).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();

    let err = format_file(link.to_str().unwrap(), false).unwrap_err();

    assert!(err.contains("link.ame"));
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(std::fs::read_to_string(&real).unwrap(), raw);
    let _ = std::fs::remove_dir_all(&dir);
}
